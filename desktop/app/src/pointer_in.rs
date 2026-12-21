// SPDX-License-Identifier: GPL-3.0-or-later
//! Another PC's mouse on this one (D432): it comes in at the edge facing that
//! PC, moves this PC's cursor across the main screen, clicks and scrolls, and
//! goes back when it's pushed against that edge again (the other PC decides,
//! from where this one says the cursor is).
//!
//! The cursor is placed where it should be rather than nudged, so this PC's
//! pointer speed and acceleration don't change the distances the other PC
//! counts. Its keys come as remote input (`remote.input`), like a phone's
//! keyboard.

use std::sync::Mutex;

use nectarlink_core::{
    ButtonAction, DeviceId, MouseButton, PointerAt, PointerEdge, PointerMove, PointerScreen,
};

use crate::platform;

/// The other PC's mouse while it's here.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Here {
    from: DeviceId,
    width: i32,
    height: i32,
    x: f32,
    y: f32,
    /// Bits: 1 left, 2 right, 4 middle.
    buttons: u8,
}

static HERE: Mutex<Option<Here>> = Mutex::new(None);

fn here() -> std::sync::MutexGuard<'static, Option<Here>> {
    HERE.lock().unwrap_or_else(|e| e.into_inner())
}

/// Where `(x, y)` lands on a `width` by `height` screen, as `move_absolute` takes it.
fn fraction(x: f32, y: f32, width: i32, height: i32) -> (f32, f32) {
    let span = |n: i32| ((n - 1).max(1)) as f32;
    ((x / span(width)).clamp(0.0, 1.0), (y / span(height)).clamp(0.0, 1.0))
}

/// The other PC's mouse comes in at `edge`, `y` of the way down.
pub fn enter(from: &DeviceId, edge: PointerEdge, y: f32) -> Result<PointerScreen, String> {
    enter_with(
        from,
        edge,
        y,
        crate::remote::input_permission_ready,
        crate::remote::notify_accessibility_needed_once,
        platform::input::main_screen_size,
        platform::input::release_button,
        platform::input::move_to_main,
    )
}

#[allow(clippy::too_many_arguments)]
fn enter_with(
    from: &DeviceId,
    edge: PointerEdge,
    y: f32,
    has_permission: impl FnOnce() -> bool,
    on_missing_permission: impl FnOnce(),
    screen_size: impl FnOnce() -> Option<(i32, i32)>,
    release_button: impl FnMut(MouseButton),
    move_to: impl FnOnce(f32, f32),
) -> Result<PointerScreen, String> {
    if !has_permission() {
        on_missing_permission();
        return Err(nectarlink_core::ACCESSIBILITY_REQUIRED.into());
    }
    // Read screen geometry before taking any lock (avoids Qt lock-order inversion on Linux).
    let (width, height) = screen_size().ok_or("this PC can't place its cursor")?;
    if width <= 0 || height <= 0 {
        return Err("no screen".into());
    }
    let x = match edge {
        PointerEdge::Left => 0.0,
        PointerEdge::Right => (width - 1) as f32,
    };
    let y = y.clamp(0.0, 1.0) * (height - 1) as f32;
    let prev_to_release = {
        let mut guard = here();
        let prev = guard.take().map(|s| crate::remote::take_pointer_buttons_to_release(s.from)).unwrap_or(0);
        *guard = Some(Here { from: *from, width, height, x, y, buttons: 0 });
        prev
    };
    // Perform OS/portal release and cursor placement outside all locks.
    crate::remote::release_button_mask(prev_to_release, release_button);
    let (fx, fy) = fraction(x, y, width, height);
    move_to(fx, fy);
    Ok(PointerScreen { width: width as u32, height: height as u32, scale: 1.0 })
}

/// The other PC's mouse moved, pressed or let go of a button, or scrolled.
pub fn moved(from: &DeviceId, moved: PointerMove) {
    if at(from).is_some() {
        crate::remote::note_pointer_peer(*from);
    }
    moved_with(
        from,
        moved,
        platform::input::move_to_main,
        platform::input::mouse_button,
        platform::input::scroll,
        platform::input::release_button,
    );
}

fn moved_with(
    from: &DeviceId,
    moved: PointerMove,
    move_to: impl FnOnce(f32, f32),
    mut button: impl FnMut(MouseButton, ButtonAction),
    scroll: impl FnOnce(f32, f32),
    release_button: impl FnMut(MouseButton),
) {
    let (place, presses, down_mask) = {
        let mut guard = here();
        let Some(state) = guard.as_mut().filter(|s| s.from == *from) else { return };
        let mut place = None;
        if moved.dx != 0 || moved.dy != 0 {
            state.x = (state.x + moved.dx as f32).clamp(0.0, (state.width - 1) as f32);
            state.y = (state.y + moved.dy as f32).clamp(0.0, (state.height - 1) as f32);
            place = Some(fraction(state.x, state.y, state.width, state.height));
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
    if let Some((fx, fy)) = place {
        move_to(fx, fy);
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

/// Where the other PC's mouse is, in pixels of the screen it was given.
pub fn at(from: &DeviceId) -> Option<PointerAt> {
    here().filter(|s| s.from == *from).map(|s| PointerAt { x: s.x, y: s.y })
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
    leave_with(from, platform::input::release_button);
    crate::remote::forget_pointer_peer(*from);
}

fn leave_with(from: &DeviceId, release_button: impl FnMut(MouseButton)) {
    let to_release = {
        let mut guard = here();
        if !guard.is_some_and(|s| s.from == *from) {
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

    static TEST_LOCK: Mutex<()> = Mutex::new(());

    fn reset_test_state() {
        *here() = None;
        crate::remote::clear_held_ownership();
    }

    #[test]
    fn positions_land_on_the_screen() {
        assert_eq!(fraction(0.0, 0.0, 1920, 1080), (0.0, 0.0));
        assert_eq!(fraction(1919.0, 1079.0, 1920, 1080), (1.0, 1.0));
        assert_eq!(fraction(5000.0, -3.0, 1920, 1080), (1.0, 0.0));
        let (x, _) = fraction(959.5, 0.0, 1920, 1080);
        assert!((x - 0.5).abs() < 0.001);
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
            || Some((1920, 1080)),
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
            || Some((1440, 900)),
            |_| {},
            |fx, fy| landed = Some((fx, fy)),
        )
        .unwrap();
        assert!(!notified);
        assert_eq!(screen, PointerScreen { width: 1440, height: 900, scale: 1.0 });
        let (fx, fy) = landed.expect("cursor should move");
        assert!((fx - 1.0).abs() < 0.001);
        assert!((fy - 0.5).abs() < 0.001);
        assert!(at(&peer).is_some());
        leave_with(&peer, |_| {});
        assert_eq!(at(&peer), None);
    }

    #[test]
    fn leave_only_evicts_matching_peer_and_releases_held_buttons() {
        let _lock = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        reset_test_state();
        let peer_a = DeviceId([0xA1; 32]);
        let peer_b = DeviceId([0xB2; 32]);

        enter_with(&peer_a, PointerEdge::Left, 0.5, || true, || {}, || Some((1000, 500)), |_| {}, |_, _| {})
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
            || Some((1000, 500)),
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
        enter_with(&peer_a, PointerEdge::Left, 0.5, || true, || {}, || Some((1000, 500)), |_| {}, |_, _| {})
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
        enter_with(&peer, PointerEdge::Left, 0.5, || true, || {}, || Some((1000, 500)), |_| {}, |_, _| {})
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
}
