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

const KNOWN_BUTTONS_MASK: u8 = 1 | 2 | 4;

fn release_button_mask(mask: u8, mut release_button: impl FnMut(MouseButton)) {
    for (bit, btn) in [(1, MouseButton::Left), (2, MouseButton::Right), (4, MouseButton::Middle)] {
        if mask & bit != 0 {
            release_button(btn);
        }
    }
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
        |btn| platform::input::mouse_button(btn, ButtonAction::Up),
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
    let (width, height) = screen_size().ok_or("this PC can't place its cursor")?;
    if width <= 0 || height <= 0 {
        return Err("no screen".into());
    }
    let x = match edge {
        PointerEdge::Left => 0.0,
        PointerEdge::Right => (width - 1) as f32,
    };
    let y = y.clamp(0.0, 1.0) * (height - 1) as f32;
    let mut guard = here();
    // Anything still held for a PC that left without saying goes first,
    // under the same lock so another peer can't race between release and enter.
    if let Some(prev) = guard.take() {
        release_button_mask(prev.buttons, release_button);
    }
    *guard = Some(Here { from: *from, width, height, x, y, buttons: 0 });
    drop(guard);
    let (fx, fy) = fraction(x, y, width, height);
    move_to(fx, fy);
    Ok(PointerScreen { width: width as u32, height: height as u32, scale: 1.0 })
}

/// The other PC's mouse moved, pressed or let go of a button, or scrolled.
pub fn moved(from: &DeviceId, moved: PointerMove) {
    moved_with(
        from,
        moved,
        platform::input::move_to_main,
        platform::input::mouse_button,
        platform::input::scroll,
    );
}

fn moved_with(
    from: &DeviceId,
    moved: PointerMove,
    move_to: impl FnOnce(f32, f32),
    mut button: impl FnMut(MouseButton, ButtonAction),
    scroll: impl FnOnce(f32, f32),
) {
    let mut guard = here();
    let Some(state) = guard.as_mut().filter(|s| s.from == *from) else { return };
    let mut place = None;
    if moved.dx != 0 || moved.dy != 0 {
        state.x = (state.x + moved.dx as f32).clamp(0.0, (state.width - 1) as f32);
        state.y = (state.y + moved.dy as f32).clamp(0.0, (state.height - 1) as f32);
        place = Some(fraction(state.x, state.y, state.width, state.height));
    }
    let next_buttons = moved.buttons & KNOWN_BUTTONS_MASK;
    let changed = state.buttons ^ next_buttons;
    state.buttons = next_buttons;
    if changed != 0 {
        // Hold `HERE` across button injection so a concurrent `leave` cannot
        // release buttons before a `Down` lands and leave it stuck held.
        // Moved first, so a press lands where the cursor is now.
        if let Some((fx, fy)) = place {
            move_to(fx, fy);
        }
        for (bit, btn) in [(1, MouseButton::Left), (2, MouseButton::Right), (4, MouseButton::Middle)] {
            if changed & bit != 0 {
                let action = if next_buttons & bit != 0 { ButtonAction::Down } else { ButtonAction::Up };
                button(btn, action);
            }
        }
        drop(guard);
    } else {
        drop(guard);
        if let Some((fx, fy)) = place {
            move_to(fx, fy);
        }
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

/// Clears recorded held-button bits after a global OS button reset (e.g.
/// Windows secure-desktop recovery or PC mirror stop).
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub fn clear_held_buttons() {
    if let Some(state) = here().as_mut() {
        state.buttons = 0;
    }
}

/// The other PC's mouse went back: nothing stays held.
pub fn leave(from: &DeviceId) {
    leave_with(from, |btn| platform::input::mouse_button(btn, ButtonAction::Up));
}

fn leave_with(from: &DeviceId, release_button: impl FnMut(MouseButton)) {
    let mut guard = here();
    if !guard.is_some_and(|s| s.from == *from) {
        return;
    }
    if let Some(prev) = guard.take() {
        release_button_mask(prev.buttons, release_button);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    static TEST_LOCK: Mutex<()> = Mutex::new(());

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
        *here() = None;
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
        *here() = None;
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
        *here() = None;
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
        );
        assert_eq!(presses, vec![(MouseButton::Left, ButtonAction::Down)]);

        // Unrelated peer leaving must not evict peer A or release peer A's held button.
        let mut released = Vec::new();
        leave_with(&peer_b, |btn| released.push(btn));
        assert!(released.is_empty());
        assert!(at(&peer_a).is_some());

        // Peer B entering atomically releases only peer A's held button and takes over.
        enter_with(
            &peer_b,
            PointerEdge::Right,
            0.25,
            || true,
            || {},
            || Some((1000, 500)),
            |btn| released.push(btn),
            |_, _| {},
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
        );

        // Peer A's late leave must not evict peer B.
        leave_with(&peer_a, |btn| released.push(btn));
        assert_eq!(released, vec![MouseButton::Left]);
        assert!(at(&peer_b).is_some());

        leave_with(&peer_b, |btn| released.push(btn));
        assert_eq!(released, vec![MouseButton::Left], "peer B held no known buttons");
        assert!(at(&peer_b).is_none());
    }

    #[test]
    fn moved_and_leave_serialize_button_press_before_release() {
        use std::sync::{Arc, mpsc};

        let _lock = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        *here() = None;
        let peer = DeviceId([0xE3; 32]);
        enter_with(&peer, PointerEdge::Left, 0.5, || true, || {}, || Some((1000, 500)), |_| {}, |_, _| {})
            .unwrap();

        let log = Arc::new(Mutex::new(Vec::<&'static str>::new()));
        let (in_down_tx, in_down_rx) = mpsc::channel();
        let (leaver_ready_tx, leaver_ready_rx) = mpsc::channel();

        let log_move = log.clone();
        let mover = std::thread::spawn(move || {
            moved_with(
                &peer,
                PointerMove { dx: 0, dy: 0, buttons: 1, wheel: 0 },
                |_, _| {},
                |_, _| {
                    let _ = in_down_tx.send(());
                    // Wait until leaver is spawned and about to call leave_with,
                    // then pause briefly so an unlocked leave would overtake us.
                    let _ = leaver_ready_rx.recv();
                    std::thread::sleep(std::time::Duration::from_millis(20));
                    log_move.lock().unwrap().push("down");
                },
                |_, _| {},
            );
        });

        in_down_rx.recv().unwrap();
        let log_leave = log.clone();
        let leaver = std::thread::spawn(move || {
            let _ = leaver_ready_tx.send(());
            leave_with(&peer, |_| {
                log_leave.lock().unwrap().push("release");
            });
        });

        mover.join().unwrap();
        leaver.join().unwrap();
        assert_eq!(*log.lock().unwrap(), vec!["down", "release"]);
        assert_eq!(at(&peer), None);
    }
}
