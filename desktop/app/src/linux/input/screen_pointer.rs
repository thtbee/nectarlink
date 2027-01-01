// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Fingers, the wheel and another PC's mouse on one shared screen, whichever
//! way the pointer gets there: the portal's grant for that screen, or a
//! pointer of the app's own on that monitor ([`super::output_pointer`]).

use nectarlink_core::MirrorMouse;

use super::*;

/// A pointer that lands on one screen only.
pub(super) trait ScreenPointer {
    /// Whether the pointer also follows a finger that holds nothing down.
    const HOVERS: bool;
    /// Puts it on the screen, each side from 0 to 1. False when it couldn't.
    fn put(&self, x: f32, y: f32) -> bool;
    /// Presses a button (`BTN_LEFT` and the like) or lets go of it.
    fn press(&self, button: u16, down: bool) -> bool;
    /// Turns the wheel by whole notches: positive is right, and down.
    fn wheel(&self, nx: i32, ny: i32) -> bool;
}

impl InputState {
    /// A finger or a scroll on the screen. Nothing is pressed where the pointer isn't.
    pub(super) fn follow_finger<P: ScreenPointer>(&mut self, on: &P, input: MirrorInput) {
        match input {
            // One pointer, as everywhere on this PC (`mirror.touch.multi` isn't offered).
            MirrorInput::Touch { action, x, y, pointer: 0 } => match action {
                TouchAction::Down if !self.held_left && on.put(x, y) => {
                    // A failed answer can still mean that it's down.
                    self.held_left = true;
                    on.press(BTN_LEFT, true);
                }
                TouchAction::Move if self.held_left || P::HOVERS => {
                    on.put(x, y);
                }
                TouchAction::Up if self.held_left => {
                    on.put(x, y);
                    self.held_left = !on.press(BTN_LEFT, false);
                }
                _ => {}
            },
            MirrorInput::Scroll { x, y, dx, dy, .. } => {
                let (nx, ny) = self.accumulate_scroll(dx, dy);
                if (nx != 0 || ny != 0) && on.put(x, y) {
                    on.wheel(nx, ny);
                }
            }
            _ => {}
        }
    }

    /// Another PC's mouse: the pointer goes there, then the buttons that changed, then the wheel.
    pub(super) fn follow_mouse(&mut self, on: &impl ScreenPointer, mouse: MirrorMouse) {
        let placed = on.put(mouse.x, mouse.y);
        for (held, bit, button) in [
            (&mut self.held_left, MirrorMouse::LEFT, BTN_LEFT),
            (&mut self.held_right, MirrorMouse::RIGHT, BTN_RIGHT),
            (&mut self.held_middle, MirrorMouse::MIDDLE, BTN_MIDDLE),
        ] {
            let down = mouse.buttons & bit != 0;
            if down && !*held && placed {
                // A failed answer can still mean that it's down.
                *held = true;
                on.press(button, true);
            } else if !down && *held {
                *held = !on.press(button, false);
            }
        }
        let (nx, ny) = self.accumulate_scroll(mouse.dx, mouse.dy);
        if (nx != 0 || ny != 0) && placed {
            on.wheel(nx, ny);
        }
    }

    /// Lets go of whatever is down. Whether all of it is up.
    pub(super) fn let_go(&self, on: &impl ScreenPointer) -> bool {
        let mut up = true;
        for (held, button) in
            [(self.held_left, BTN_LEFT), (self.held_right, BTN_RIGHT), (self.held_middle, BTN_MIDDLE)]
        {
            up &= !held || on.press(button, false);
        }
        up
    }
}
