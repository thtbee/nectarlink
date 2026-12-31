// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Another PC's mouse on this one (D432): it comes in at the edge facing that
//! PC, moves this PC's cursor across its screens (#1450), clicks and scrolls,
//! and goes back when it's pushed against that edge again (the other PC
//! decides, from where this one says the cursor is). `pointer_desk` has the
//! arithmetic of the screens.
//!
//! The cursor is placed where it should be rather than nudged, so this PC's
//! pointer speed and acceleration don't change the distances the other PC
//! counts. Its keys come as remote input (`remote.input`), by where they are
//! on the keyboard where this PC takes them so (#1450).

use std::{
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};

use nectarlink_core::{
    ButtonAction, DeviceId, MouseButton, PointerAt, PointerEdge, PointerMove, PointerScreen,
};

use crate::{
    platform,
    pointer_desk::{Desk, Point},
    pointer_flow::{LagLog, Late, MouseOwner, ms_since},
};

/// Whose mouse is where: this PC's own at home or away, or another PC's here.
pub static OWNER: MouseOwner = MouseOwner::new();

/// How often the screens are looked at again while the mouse is here: one can
/// be plugged in, removed or moved.
const LOOK_EVERY: Duration = Duration::from_millis(500);

/// The other PC's mouse while it's here.
#[derive(Debug, Clone, PartialEq)]
struct Here {
    from: DeviceId,
    /// The edge facing that PC.
    edge: PointerEdge,
    desk: Desk,
    looked_at: Instant,
    /// The screens are being looked at now, on another thread.
    looking: bool,
    /// The one screen that PC was told of as its mouse came in.
    told: PointerScreen,
    /// Where it was last told the pointer is.
    last_told: Option<PointerAt>,
    at: Point,
    /// When it last moved.
    moved_at: Instant,
    /// The cursor may not be at `at`: it's put there before anything is pressed.
    adrift: bool,
    /// Bits: 1 left, 2 right, 4 middle.
    buttons: u8,
}

static HERE: Mutex<Option<Here>> = Mutex::new(None);

/// How long this PC takes to do what the other PC's mouse did (#1450).
static TOOK: LazyLock<Mutex<LagLog>> = LazyLock::new(Mutex::default);

fn took() -> std::sync::MutexGuard<'static, LagLog> {
    TOOK.lock().unwrap_or_else(|e| e.into_inner())
}

fn slow_here(late: Late) {
    tracing::info!(
        worst_ms = late.worst_ms,
        times = late.times,
        "another PC's mouse was moved slowly on this PC"
    );
}

fn here() -> std::sync::MutexGuard<'static, Option<Here>> {
    HERE.lock().unwrap_or_else(|e| e.into_inner())
}

/// This PC's screens now.
fn desk() -> Option<Desk> {
    Desk::new(platform::input::pointer_screens())
}

/// Lights a Mac's display that sleeps: the moves alone don't. Can take a
/// moment, so not on the way of one.
fn light_screens() {
    #[cfg(target_os = "macos")]
    platform::input::user_is_here();
}

/// Whether input reaches this PC now: not while Windows shows its secure
/// desktop (a UAC prompt, Ctrl+Alt+Del, the lock screen).
fn input_ready() -> bool {
    #[cfg(windows)]
    {
        platform::input::desktop_ready()
    }
    #[cfg(not(windows))]
    {
        true
    }
}

/// Lets go of `button`, or has it let go once the secure desktop is gone: a
/// release now would be lost, and the button would stay down.
fn let_go(button: MouseButton) {
    #[cfg(windows)]
    if !input_ready() {
        let_go_when_ready();
        return;
    }
    platform::input::release_button(button);
}

/// Waits for the secure desktop to go. `desktop_ready` lets go of what was
/// held before it as soon as it sees that.
#[cfg(windows)]
fn let_go_when_ready() {
    use std::sync::atomic::{AtomicBool, Ordering};
    static WAITING: AtomicBool = AtomicBool::new(false);
    if WAITING.swap(true, Ordering::AcqRel) {
        return;
    }
    nectarlink_core::threads::spawn("pointer-let-go", || {
        loop {
            std::thread::sleep(LOOK_EVERY);
            // Cleared first: a release that comes in from here on waits anew.
            WAITING.store(false, Ordering::Release);
            if platform::input::desktop_ready() || WAITING.swap(true, Ordering::AcqRel) {
                return;
            }
        }
    });
}

/// How long this PC's own mouse may take to come home for the other's.
const HOME_WITHIN: Duration = Duration::from_millis(500);

/// Whether the mouse of `from` may come in. This PC's own comes home for it when it's on
/// that very PC: whichever mouse is in the hand moves the one pointer (Discussion #432).
/// Waits for that a moment, so not on a thread a connection runs on.
pub(crate) fn let_in(from: DeviceId) -> bool {
    if OWNER.let_in(from) {
        return true;
    }
    if !crate::pointer_out::is_on(from) || !crate::pointer_out::asked_back() {
        return false;
    }
    let since = Instant::now();
    while since.elapsed() < HOME_WITHIN {
        std::thread::sleep(Duration::from_millis(5));
        if OWNER.let_in(from) {
            return true;
        }
    }
    false
}

/// The other PC's mouse comes in at `edge`, `along` (0 to 1) of the way along it.
pub fn enter(from: &DeviceId, edge: PointerEdge, along: f32) -> Result<PointerScreen, String> {
    if !let_in(*from) {
        return Err(nectarlink_core::POINTER_BUSY.into());
    }
    crate::remote::forget_caps(*from);
    let entered = enter_with(
        from,
        edge,
        along,
        || {
            let ready = crate::remote::input_permission_ready();
            if ready {
                crate::core_host::spawn(async {
                    let _ = tokio::task::spawn_blocking(light_screens).await;
                });
            }
            ready
        },
        crate::remote::notify_accessibility_needed_once,
        desk,
        let_go,
        platform::input::put_pointer_at,
    );
    if entered.is_err() {
        OWNER.let_out(*from);
    }
    entered
}

#[allow(clippy::too_many_arguments)]
fn enter_with(
    from: &DeviceId,
    edge: PointerEdge,
    along: f32,
    has_permission: impl FnOnce() -> bool,
    on_missing_permission: impl FnOnce(),
    desk: impl FnOnce() -> Option<Desk>,
    release_button: impl FnMut(MouseButton),
    move_to: impl FnOnce(i32, i32),
) -> Result<PointerScreen, String> {
    if !has_permission() {
        on_missing_permission();
        return Err(nectarlink_core::ACCESSIBILITY_REQUIRED.into());
    }
    // Read screen geometry before taking any lock (avoids Qt lock-order inversion on Linux).
    let desk = desk().ok_or("this PC can't place its cursor")?;
    let told = desk.told();
    let at = desk.entry(edge, along);
    let (px, py) = desk.pixel(at);
    let prev_to_release = {
        let mut guard = here();
        let prev = guard.take().map(|s| crate::remote::take_pointer_buttons_to_release(s.from)).unwrap_or(0);
        *guard = Some(Here {
            from: *from,
            edge,
            desk,
            looked_at: Instant::now(),
            looking: false,
            told,
            last_told: None,
            at,
            moved_at: Instant::now(),
            adrift: true,
            buttons: 0,
        });
        prev
    };
    // Perform OS/portal release and cursor placement outside all locks.
    crate::remote::release_button_mask(prev_to_release, release_button);
    move_to(px, py);
    Ok(told)
}

/// The other PC's mouse moved, pressed or let go of a button, or scrolled.
pub fn moved(from: &DeviceId, moved: PointerMove) {
    if !here().as_ref().is_some_and(|s| s.from == *from) {
        return;
    }
    let came = Instant::now();
    if look_due(from, came) {
        // Never here: the moves behind this one would wait for it.
        let from = *from;
        crate::core_host::spawn(async move {
            let look = move || {
                looked(&from, came, desk());
                light_screens();
            };
            let _ = tokio::task::spawn_blocking(look).await;
        });
    }
    if !input_ready() {
        // The pointer still goes where it's moved, so its mouse can leave.
        follow(from, moved);
        nectarlink_core::input_drops::dropped(from, crate::remote::DROP_KIND, "secure_desktop");
        return;
    }
    #[cfg(windows)]
    platform::hidden_admin::input_comes();
    crate::remote::note_pointer_peer(*from);
    if was_still(from, came)
        && let Some(cursor) = cursor()
    {
        go_on_from(from, cursor);
    }
    let inject = || {
        moved_with(
            from,
            moved,
            platform::input::put_pointer_at,
            crate::remote::mouse_button,
            platform::input::scroll,
            let_go,
        );
    };
    #[cfg(not(target_os = "linux"))]
    inject();
    #[cfg(target_os = "linux")]
    {
        platform::input::with_its_buttons(inject);
        if platform::input::pointer_refused() {
            // The other PC hears that its mouse is gone when it asks where it is.
            leave(from);
            return;
        }
    }
    let late = took().note(ms_since(came), Instant::now());
    if let Some(late) = late {
        slow_here(late);
    }
}

/// Where the cursor is now, where the system says so at once.
fn cursor() -> Option<(i32, i32)> {
    #[cfg(any(windows, target_os = "macos"))]
    {
        platform::input::pointer_at()
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        None
    }
}

/// How long the other PC's mouse stands still before the cursor is looked at again. The
/// last move is surely done by then.
const STILL: Duration = Duration::from_millis(150);

/// Whether a move that comes at `now` is the first after a pause.
fn was_still(from: &DeviceId, now: Instant) -> bool {
    let mut guard = here();
    let Some(state) = guard.as_mut().filter(|s| s.from == *from) else { return false };
    now.saturating_duration_since(std::mem::replace(&mut state.moved_at, now)) >= STILL
}

/// This PC's own mouse may have moved the cursor meanwhile: the other's goes on from there
/// rather than jump back to where it left it (Discussion #432).
fn go_on_from(from: &DeviceId, (x, y): (i32, i32)) {
    let mut guard = here();
    // Moved behind the secure desktop, the cursor is the one that's behind. A button that's
    // held is still where it was pressed.
    let Some(state) = guard.as_mut().filter(|s| s.from == *from && !s.adrift && s.buttons == 0) else {
        return;
    };
    let put = state.desk.pixel(state.at);
    // Placing it can round by a pixel.
    if (x - put.0).abs() > 1 || (y - put.1).abs() > 1 {
        state.at = state.desk.nearest(Point { x: x.into(), y: y.into() });
    }
}

/// Whether it's time to read the screens again: then the caller has it done,
/// and [`looked`] told with the same `now`. One look at a time.
fn look_due(from: &DeviceId, now: Instant) -> bool {
    let mut guard = here();
    let Some(state) = guard.as_mut().filter(|s| s.from == *from) else { return false };
    if state.looking || now.saturating_duration_since(state.looked_at) < LOOK_EVERY {
        return false;
    }
    state.looked_at = now;
    state.looking = true;
    true
}

/// The screens as the look that was due at `due` found them. When they
/// changed, the pointer stays where it is, or goes to the nearest screen with
/// the next move.
fn looked(from: &DeviceId, due: Instant, desk: Option<Desk>) {
    let mut guard = here();
    // One from before the mouse left and came back is out of date.
    let Some(state) = guard.as_mut().filter(|s| s.from == *from && s.looked_at == due) else { return };
    state.looking = false;
    // Without any screen (they can all be off for a moment) the ones it had stay.
    if let Some(desk) = desk.filter(|desk| *desk != state.desk) {
        state.at = desk.nearest(state.at);
        state.desk = desk;
        state.adrift = true;
        tracing::debug!("the screens changed while another PC's mouse is here");
    }
}

/// Moves the pointer without the cursor, while input doesn't reach this PC.
/// Buttons wait: one still held once it does is pressed then.
fn follow(from: &DeviceId, moved: PointerMove) {
    if let Some(state) = here().as_mut().filter(|s| s.from == *from) {
        state.at = state.desk.moved(state.at, moved.dx, moved.dy);
        state.adrift = true;
    }
}

fn moved_with(
    from: &DeviceId,
    moved: PointerMove,
    move_to: impl FnOnce(i32, i32),
    mut button: impl FnMut(MouseButton, ButtonAction),
    scroll: impl FnOnce(f32, f32),
    release_button: impl FnMut(MouseButton),
) {
    let (place, presses, down_mask) = {
        let mut guard = here();
        let Some(state) = guard.as_mut().filter(|s| s.from == *from) else { return };
        let mut place = None;
        if moved.dx != 0 || moved.dy != 0 || state.adrift {
            state.at = state.desk.moved(state.at, moved.dx, moved.dy);
            state.adrift = false;
            place = Some(state.desk.pixel(state.at));
        }
        let next_buttons = moved.buttons & crate::remote::KNOWN_BUTTONS_MASK;
        let changed = state.buttons ^ next_buttons;
        state.buttons = next_buttons;
        if changed != 0 {
            crate::remote::record_pointer_buttons(*from, next_buttons);
        }
        let mut presses = [None; 3];
        let mut count = 0usize;
        for (bit, btn) in [(1, MouseButton::Left), (2, MouseButton::Right), (4, MouseButton::Middle)] {
            if changed & bit != 0 {
                let action = if next_buttons & bit != 0 { ButtonAction::Down } else { ButtonAction::Up };
                presses[count] = Some((btn, action));
                count += 1;
            }
        }
        (place, presses, changed & next_buttons)
    };
    // Perform OS/portal I/O outside `HERE` and `HELD_BUTTONS`.
    // Moved first, so a press lands where the cursor is now.
    if let Some((x, y)) = place {
        move_to(x, y);
    }
    for (btn, action) in presses.into_iter().flatten() {
        button(btn, action);
    }
    if down_mask != 0 {
        // If `leave` or a takeover `enter` cleared ownership while `button(Down)`
        // was in flight and no other peer holds those buttons, release them now.
        let stale = crate::remote::stale_down_buttons(down_mask);
        crate::remote::release_button_mask(stale, release_button);
    }
    if moved.wheel != 0 {
        // A notch forward on the wheel scrolls up, which `scroll` takes as negative.
        scroll(0.0, -f32::from(moved.wheel));
    }
}

/// Where the other PC's mouse is, in pixels of the screen it was told of.
pub fn at(from: &DeviceId) -> Option<PointerAt> {
    let mut guard = here();
    let state = guard.as_mut().filter(|s| s.from == *from)?;
    let at = state.desk.report(state.at, state.edge, state.told, state.last_told);
    state.last_told = Some(at);
    Some(at)
}

/// Whether another PC's mouse is on this one now.
pub fn is_here() -> bool {
    here().is_some()
}

/// Clears recorded held-button bits after Windows secure-desktop recovery.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn clear_held_buttons() {
    if let Some(state) = here().as_mut() {
        state.buttons = 0;
    }
}

/// The other PC's mouse went back: nothing stays held.
pub fn leave(from: &DeviceId) {
    leave_with(from, let_go);
    OWNER.let_out(*from);
    crate::remote::forget_pointer_peer(*from);
    crate::remote::forget_caps_soon(*from);
    let late = took().finish();
    if let Some(late) = late {
        slow_here(late);
    }
}

fn leave_with(from: &DeviceId, release_button: impl FnMut(MouseButton)) {
    let to_release = {
        let mut guard = here();
        if !guard.as_ref().is_some_and(|s| s.from == *from) {
            return;
        }
        guard.take();
        crate::remote::take_pointer_buttons_to_release(*from)
    };
    // Release outside `HERE` and `HELD_BUTTONS`.
    crate::remote::release_button_mask(to_release, release_button);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pointer_desk::Screen;

    static TEST_LOCK: Mutex<()> = Mutex::new(());

    fn reset_test_state() {
        *here() = None;
        crate::remote::clear_held_ownership();
    }

    fn screen(left: i32, top: i32, width: i32, height: i32) -> Screen {
        Screen::new(left, top, width, height, 1.0)
    }

    /// A PC with one screen of this size.
    fn one(width: i32, height: i32) -> Option<Desk> {
        Desk::new(vec![screen(0, 0, width, height)])
    }

    fn step(dx: i32, dy: i32, buttons: u8) -> PointerMove {
        PointerMove { dx, dy, buttons, wheel: 0 }
    }

    #[test]
    fn enter_refuses_and_notifies_without_accessibility_permission() {
        let _lock = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        reset_test_state();
        let peer = DeviceId([0xAB; 32]);
        let mut notified = false;
        let mut moved = false;
        let err = enter_with(
            &peer,
            PointerEdge::Left,
            0.5,
            || false,
            || notified = true,
            || one(1920, 1080),
            |_| {},
            |_, _| moved = true,
        )
        .unwrap_err();
        assert_eq!(err, nectarlink_core::ACCESSIBILITY_REQUIRED);
        assert!(notified, "should trigger missing-accessibility notice");
        assert!(!moved, "must not move cursor when refused");
        assert_eq!(at(&peer), None, "must not claim active pointer state");
    }

    #[test]
    fn enter_places_cursor_when_permission_is_granted() {
        let _lock = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        reset_test_state();
        let peer = DeviceId([0xCD; 32]);
        let mut notified = false;
        let mut landed = None;
        let screen = enter_with(
            &peer,
            PointerEdge::Right,
            0.5,
            || true,
            || notified = true,
            || one(1440, 900),
            |_| {},
            |x, y| landed = Some((x, y)),
        )
        .unwrap();
        assert!(!notified);
        assert_eq!(screen, PointerScreen { width: 1440, height: 900, scale: 1.0 });
        assert_eq!(landed, Some((1439, 450)));
        assert!(at(&peer).is_some());
        leave_with(&peer, |_| {});
        assert_eq!(at(&peer), None);
    }

    #[test]
    fn a_mouse_from_below_comes_in_at_the_bottom() {
        let _lock = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        reset_test_state();
        let peer = DeviceId([0xCE; 32]);
        let mut landed = None;
        enter_with(
            &peer,
            PointerEdge::Bottom,
            0.5,
            || true,
            || {},
            || one(1441, 900),
            |_| {},
            |x, y| landed = Some((x, y)),
        )
        .unwrap();
        assert_eq!(landed, Some((720, 899)));
        assert_eq!(at(&peer), Some(PointerAt { x: 720.0, y: 899.0 }));
        follow(&peer, step(0, -300, 0));
        assert_eq!(at(&peer), Some(PointerAt { x: 720.0, y: 599.0 }));
        leave_with(&peer, |_| {});
    }

    #[test]
    fn leave_only_evicts_matching_peer_and_releases_held_buttons() {
        let _lock = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        reset_test_state();
        let peer_a = DeviceId([0xA1; 32]);
        let peer_b = DeviceId([0xB2; 32]);

        enter_with(&peer_a, PointerEdge::Left, 0.5, || true, || {}, || one(1000, 500), |_| {}, |_, _| {})
            .unwrap();
        let mut presses = Vec::new();
        moved_with(
            &peer_a,
            PointerMove { dx: 10, dy: 0, buttons: 1 | 0x08, wheel: 0 },
            |_, _| {},
            |b, a| presses.push((b, a)),
            |_, _| {},
            |_| {},
        );
        assert_eq!(presses, vec![(MouseButton::Left, ButtonAction::Down)]);

        // Unrelated peer leaving must not evict peer A or release peer A's held button.
        let mut released = Vec::new();
        leave_with(&peer_b, |btn| released.push(btn));
        assert!(released.is_empty());
        assert!(at(&peer_a).is_some());

        // Peer B entering atomically releases only peer A's held button and
        // takes over, with no lock held while it releases or moves the cursor.
        enter_with(
            &peer_b,
            PointerEdge::Right,
            0.25,
            || true,
            || {},
            || one(1000, 500),
            |btn| {
                assert!(HERE.try_lock().is_ok(), "HERE must not be held across release_button I/O");
                assert!(
                    crate::remote::held_buttons_unlocked(),
                    "HELD_BUTTONS must not be held across release_button I/O"
                );
                released.push(btn);
            },
            |_, _| {
                assert!(HERE.try_lock().is_ok(), "HERE must not be held across move_to I/O");
                assert!(
                    crate::remote::held_buttons_unlocked(),
                    "HELD_BUTTONS must not be held across move_to I/O"
                );
            },
        )
        .unwrap();
        assert_eq!(released, vec![MouseButton::Left]);
        assert!(at(&peer_a).is_none());
        assert!(at(&peer_b).is_some());

        // High/unknown bits alone must not record a held button or trigger release.
        moved_with(
            &peer_b,
            PointerMove { dx: 0, dy: 0, buttons: 0x08, wheel: 0 },
            |_, _| {},
            |_, _| panic!("unknown button bits must not be injected"),
            |_, _| {},
            |_| {},
        );

        // Peer A's late leave must not evict peer B.
        leave_with(&peer_a, |btn| released.push(btn));
        assert_eq!(released, vec![MouseButton::Left]);
        assert!(at(&peer_b).is_some());

        leave_with(&peer_b, |btn| released.push(btn));
        assert_eq!(released, vec![MouseButton::Left], "peer B held no known buttons");
        assert!(at(&peer_b).is_none());

        // Leaving with a button held releases it with no lock held.
        enter_with(&peer_a, PointerEdge::Left, 0.5, || true, || {}, || one(1000, 500), |_| {}, |_, _| {})
            .unwrap();
        moved_with(
            &peer_a,
            PointerMove { dx: 0, dy: 0, buttons: 2, wheel: 0 },
            |_, _| {},
            |_, _| {},
            |_, _| {},
            |_| {},
        );
        leave_with(&peer_a, |btn| {
            assert!(HERE.try_lock().is_ok(), "HERE must not be held across release_button I/O");
            assert!(
                crate::remote::held_buttons_unlocked(),
                "HELD_BUTTONS must not be held across release_button I/O"
            );
            released.push(btn);
        });
        assert_eq!(released, vec![MouseButton::Left, MouseButton::Right]);
    }

    #[test]
    fn moved_drops_locks_during_io_and_releases_button_if_left_mid_press() {
        let _lock = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        reset_test_state();
        let peer = DeviceId([0xE3; 32]);
        enter_with(&peer, PointerEdge::Left, 0.5, || true, || {}, || one(1000, 500), |_| {}, |_, _| {})
            .unwrap();

        let mut leave_released = Vec::new();
        let mut post_io_released = Vec::new();
        moved_with(
            &peer,
            PointerMove { dx: 5, dy: 0, buttons: 1, wheel: 0 },
            |_, _| {
                assert!(HERE.try_lock().is_ok(), "HERE must not be held across move_to I/O");
            },
            |_, _| {
                assert!(HERE.try_lock().is_ok(), "HERE must not be held across mouse_button I/O");
                // Concurrent leave while mouse_button(Down) is in flight completes
                // immediately without blocking on portal/OS I/O.
                leave_with(&peer, |btn| leave_released.push(btn));
            },
            |_, _| {},
            |btn| post_io_released.push(btn),
        );
        assert_eq!(leave_released, vec![MouseButton::Left]);
        assert_eq!(post_io_released, vec![MouseButton::Left]);
        assert_eq!(at(&peer), None);
    }

    #[test]
    fn a_drag_goes_from_one_screen_to_the_next() {
        let _lock = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        reset_test_state();
        let peer = DeviceId([0x14; 32]);
        let two = || Desk::new(vec![screen(0, 0, 1920, 1080), screen(-1280, 0, 1280, 1080)]);
        let mut landed = Vec::new();
        let told = enter_with(
            &peer,
            PointerEdge::Left,
            0.0,
            || true,
            || {},
            two,
            |_| {},
            |x, y| landed.push((x, y)),
        )
        .unwrap();
        assert_eq!(told, PointerScreen { width: 3200, height: 1080, scale: 1.0 });
        let mut presses = Vec::new();
        let mut go = |moved| {
            moved_with(
                &peer,
                moved,
                |x, y| landed.push((x, y)),
                |b, a| presses.push((b, a)),
                |_, _| {},
                |_| panic!("nothing is let go on the way"),
            );
        };
        go(step(1200, 5, 0));
        go(step(0, 0, 1));
        go(step(100, 0, 1));
        go(step(0, 0, 0));
        assert_eq!(landed, vec![(-1280, 0), (-80, 5), (20, 5)]);
        assert_eq!(
            presses,
            vec![(MouseButton::Left, ButtonAction::Down), (MouseButton::Left, ButtonAction::Up)]
        );
        // The edge between them isn't the way back.
        assert_eq!(at(&peer), Some(PointerAt { x: 1300.0, y: 5.0 }));
        leave_with(&peer, |_| {});
    }

    #[test]
    fn a_screen_taken_away_under_the_mouse_moves_it_to_the_nearest() {
        let _lock = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        reset_test_state();
        let peer = DeviceId([0x15; 32]);
        let two = || Desk::new(vec![screen(0, 0, 1000, 500), screen(1000, 0, 1000, 500)]);
        enter_with(&peer, PointerEdge::Right, 0.0, || true, || {}, two, |_| {}, |_, _| {}).unwrap();
        let start = Instant::now();
        assert!(!look_due(&peer, start), "not looked at again so soon");
        // Every screen off for a moment changes nothing.
        let first = start + LOOK_EVERY * 2;
        assert!(look_due(&peer, first));
        looked(&peer, first, None);
        assert_eq!(at(&peer).unwrap().x, 1999.0);
        let second = start + LOOK_EVERY * 4;
        assert!(look_due(&peer, second));
        looked(&peer, second, one(1000, 500));
        // The cursor is put there before the button goes down.
        let done = std::cell::RefCell::new(Vec::new());
        moved_with(
            &peer,
            step(0, 0, 1),
            |x, y| done.borrow_mut().push(format!("{x},{y}")),
            |_, action| done.borrow_mut().push(format!("{action:?}")),
            |_, _| {},
            |_| {},
        );
        assert_eq!(*done.borrow(), ["999,0", "Down"]);
        assert_eq!(at(&peer).unwrap().x, 1999.0, "still the edge of the screen the other PC knows");
        leave_with(&peer, |_| {});
    }

    #[test]
    fn moves_go_on_while_the_screens_are_looked_at() {
        let _lock = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        reset_test_state();
        let peer = DeviceId([0x17; 32]);
        let come_in = || {
            enter_with(&peer, PointerEdge::Left, 0.0, || true, || {}, || one(1000, 500), |_| {}, |_, _| {})
                .unwrap();
        };
        come_in();
        let due = Instant::now() + LOOK_EVERY * 2;
        assert!(look_due(&peer, due));
        assert!(!look_due(&peer, due + LOOK_EVERY * 2), "one look at a time");
        let mut landed = None;
        moved_with(&peer, step(300, 20, 0), |x, y| landed = Some((x, y)), |_, _| {}, |_, _| {}, |_| {});
        assert_eq!(landed, Some((300, 20)), "a slow look holds no move up");
        // It left and came back meanwhile: that look says nothing about now.
        leave_with(&peer, |_| {});
        come_in();
        looked(&peer, due, one(200, 100));
        follow(&peer, step(600, 0, 0));
        assert_eq!(at(&peer).unwrap().x, 600.0);
        assert!(is_here());
        leave_with(&peer, |_| {});
        assert!(!is_here());
    }

    /// Someone picks up this PC's own mouse, and then the other's again: one pointer.
    #[test]
    fn the_other_mouse_goes_on_from_where_this_ones_left_the_cursor() {
        let _lock = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        reset_test_state();
        let peer = DeviceId([0x18; 32]);
        enter_with(&peer, PointerEdge::Left, 0.0, || true, || {}, || one(1000, 500), |_| {}, |_, _| {})
            .unwrap();
        let go = |moved| {
            let mut landed = None;
            moved_with(&peer, moved, |x, y| landed = Some((x, y)), |_, _| {}, |_, _| {}, |_| {});
            landed
        };
        // Until it's placed the first time, the cursor says nothing.
        go_on_from(&peer, (700, 400));
        assert_eq!(go(step(100, 100, 0)), Some((100, 100)));
        go_on_from(&peer, (101, 99));
        assert_eq!(go(step(10, 0, 0)), Some((110, 100)), "where it was put, give or take a pixel");
        go_on_from(&peer, (700, 400));
        assert_eq!(go(step(10, 0, 0)), Some((710, 400)));
        // Not in the middle of a drag.
        go(step(0, 0, 1));
        go_on_from(&peer, (300, 300));
        assert_eq!(go(step(10, 0, 1)), Some((720, 400)));
        // It's looked at only after a pause.
        let now = Instant::now() + STILL * 2;
        assert!(was_still(&peer, now));
        assert!(!was_still(&peer, now + STILL / 2));
        assert!(!was_still(&DeviceId([0x19; 32]), now + STILL * 9));
        leave_with(&peer, |_| {});
    }

    #[test]
    fn behind_the_secure_desktop_the_pointer_moves_and_buttons_wait() {
        let _lock = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        reset_test_state();
        let peer = DeviceId([0x16; 32]);
        enter_with(&peer, PointerEdge::Left, 0.0, || true, || {}, || one(1000, 500), |_| {}, |_, _| {})
            .unwrap();
        follow(&peer, step(300, 20, 1));
        assert_eq!(at(&peer), Some(PointerAt { x: 300.0, y: 20.0 }));
        let mut landed = None;
        let mut presses = Vec::new();
        moved_with(
            &peer,
            step(0, 0, 1),
            |x, y| landed = Some((x, y)),
            |b, a| presses.push((b, a)),
            |_, _| {},
            |_| {},
        );
        assert_eq!(landed, Some((300, 20)));
        assert_eq!(presses, vec![(MouseButton::Left, ButtonAction::Down)]);
        leave_with(&peer, |_| {});
    }
}
