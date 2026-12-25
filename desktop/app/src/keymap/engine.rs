// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Turns keys into fingers on the phone (#739), one profile at a time.
//!
//! Keys and buttons come in by physical name ([`super::keys`]), with the
//! time in milliseconds from any fixed start; fingers go out as touches for
//! `mirror.input`, with pointers 1 to 9 (0 stays the mouse's own finger).
//! Nothing here reads a clock or sends anything, so it's tested as it is.
//!
//! - A tap holds a finger on its spot while its key is down.
//! - A joystick puts a finger on its centre with the first of its keys, and
//!   slides it towards where the held keys point, a radius away, in four
//!   steps over [`STICK_MS`]; diagonals reach as far as straight lines. With
//!   its keys let go it slides back to the centre and lifts.
//! - [`Engine::lift_all`] lifts every finger: the window losing the
//!   keyboard, mapping turning off, the picture going. No finger stays down.
//!
//! [`Engine::tick`] is only needed while [`Engine::moving`]; idle, nothing
//! runs.

use std::collections::HashSet;

use nectarlink_core::TouchAction;

use super::profile::{Item, Profile};

/// A joystick's slide to where its keys point.
pub const STICK_MS: u64 = 40;
const STICK_STEPS: u64 = 4;
/// The first finger keys use; 0 is the mouse's.
const FIRST_FINGER: u8 = 1;

/// A finger's down, move or up, at a fraction of the screen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Touch {
    pub pointer: u8,
    pub action: TouchAction,
    pub x: f32,
    pub y: f32,
}

struct Tap {
    key: String,
    at: (f32, f32),
    finger: Option<u8>,
}

struct Stick {
    /// Up, left, down, right.
    keys: [String; 4],
    held: [bool; 4],
    centre: (f32, f32),
    /// How far the finger goes, as fractions of the width and the height.
    reach: (f32, f32),
    finger: Option<u8>,
    at: (f32, f32),
    from: (f32, f32),
    to: (f32, f32),
    since: u64,
    moving: bool,
}

impl Stick {
    /// Where the held keys point, a radius from the centre (the centre
    /// when they point nowhere).
    fn aim(&self) -> (f32, f32) {
        let axis = |minus: bool, plus: bool| f32::from(u8::from(plus)) - f32::from(u8::from(minus));
        let (dx, dy) = (axis(self.held[1], self.held[3]), axis(self.held[0], self.held[2]));
        let scale = if dx != 0.0 && dy != 0.0 { std::f32::consts::FRAC_1_SQRT_2 } else { 1.0 };
        (
            (self.centre.0 + dx * scale * self.reach.0).clamp(0.0, 1.0),
            (self.centre.1 + dy * scale * self.reach.1).clamp(0.0, 1.0),
        )
    }

    fn any_held(&self) -> bool {
        self.held.iter().any(|h| *h)
    }
}

pub struct Engine {
    taps: Vec<Tap>,
    sticks: Vec<Stick>,
    /// The keys down now, so a key's repeats do nothing.
    held: HashSet<String>,
}

impl Engine {
    /// The profile's taps and joysticks, on a screen `aspect` times as wide
    /// as it's tall (a joystick's radius is a fraction of the width, so it
    /// reaches as far up and down as sideways).
    pub fn new(profile: &Profile, aspect: f32) -> Self {
        let aspect = if aspect.is_finite() && aspect > 0.0 { aspect } else { 1.0 };
        let mut taps = Vec::new();
        let mut sticks = Vec::new();
        for item in &profile.items {
            match item {
                Item::Tap { key, x, y } if !key.is_empty() => {
                    taps.push(Tap { key: key.clone(), at: (*x, *y), finger: None });
                }
                Item::Tap { .. } => {}
                Item::Joystick { x, y, r, keys } => sticks.push(Stick {
                    keys: [keys.up.clone(), keys.left.clone(), keys.down.clone(), keys.right.clone()],
                    held: [false; 4],
                    centre: (*x, *y),
                    reach: (*r, *r * aspect),
                    finger: None,
                    at: (*x, *y),
                    from: (*x, *y),
                    to: (*x, *y),
                    since: 0,
                    moving: false,
                }),
            }
        }
        Engine { taps, sticks, held: HashSet::new() }
    }

    /// Whether `key` drives a finger (so the window keeps it from the phone).
    pub fn maps(&self, key: &str) -> bool {
        !key.is_empty()
            && (self.taps.iter().any(|t| t.key == key)
                || self.sticks.iter().any(|s| s.keys.iter().any(|k| k == key)))
    }

    /// Whether a joystick is sliding, so [`Engine::tick`] has work.
    pub fn moving(&self) -> bool {
        self.sticks.iter().any(|s| s.moving)
    }

    /// Fingers down now (for the tests).
    #[cfg(test)]
    pub fn fingers_down(&self) -> usize {
        self.taps.iter().filter(|t| t.finger.is_some()).count()
            + self.sticks.iter().filter(|s| s.finger.is_some()).count()
    }

    pub fn key_down(&mut self, key: &str, now: u64) -> Vec<Touch> {
        if !self.maps(key) || !self.held.insert(key.to_owned()) {
            return Vec::new();
        }
        let mut out = Vec::new();
        for i in 0..self.taps.len() {
            if self.taps[i].key != key || self.taps[i].finger.is_some() {
                continue;
            }
            let Some(finger) = self.free_finger() else { break };
            let tap = &mut self.taps[i];
            tap.finger = Some(finger);
            out.push(touch(finger, TouchAction::Down, tap.at));
        }
        for i in 0..self.sticks.len() {
            let Some(dir) = self.sticks[i].keys.iter().position(|k| k == key) else { continue };
            if self.sticks[i].finger.is_none() {
                let Some(finger) = self.free_finger() else { continue };
                let stick = &mut self.sticks[i];
                stick.finger = Some(finger);
                stick.at = stick.centre;
                out.push(touch(finger, TouchAction::Down, stick.centre));
            }
            let stick = &mut self.sticks[i];
            stick.held[dir] = true;
            out.extend(slide(stick, now));
        }
        out
    }

    pub fn key_up(&mut self, key: &str, now: u64) -> Vec<Touch> {
        if !self.held.remove(key) {
            return Vec::new();
        }
        let mut out = Vec::new();
        for tap in &mut self.taps {
            if tap.key == key
                && let Some(finger) = tap.finger.take()
            {
                out.push(touch(finger, TouchAction::Up, tap.at));
            }
        }
        for stick in &mut self.sticks {
            let Some(dir) = stick.keys.iter().position(|k| k == key) else { continue };
            stick.held[dir] = false;
            if stick.finger.is_some() {
                out.extend(slide(stick, now));
            }
        }
        out
    }

    /// The joysticks' next steps, at `now`.
    pub fn tick(&mut self, now: u64) -> Vec<Touch> {
        let mut out = Vec::new();
        for stick in &mut self.sticks {
            if !stick.moving {
                continue;
            }
            let Some(finger) = stick.finger else {
                stick.moving = false;
                continue;
            };
            let step = (now.saturating_sub(stick.since) * STICK_STEPS / STICK_MS).min(STICK_STEPS);
            if step == 0 {
                continue;
            }
            let at = if step == STICK_STEPS {
                stick.to
            } else {
                let t = step as f32 / STICK_STEPS as f32;
                (lerp(stick.from.0, stick.to.0, t), lerp(stick.from.1, stick.to.1, t))
            };
            if at != stick.at {
                stick.at = at;
                out.push(touch(finger, TouchAction::Move, at));
            }
            if step == STICK_STEPS {
                stick.moving = false;
                if !stick.any_held() {
                    stick.finger = None;
                    out.push(touch(finger, TouchAction::Up, stick.at));
                }
            }
        }
        out
    }

    /// Lifts every finger, where it is, and forgets the keys held.
    pub fn lift_all(&mut self) -> Vec<Touch> {
        self.held.clear();
        let mut out = Vec::new();
        for tap in &mut self.taps {
            if let Some(finger) = tap.finger.take() {
                out.push(touch(finger, TouchAction::Up, tap.at));
            }
        }
        for stick in &mut self.sticks {
            stick.held = [false; 4];
            stick.moving = false;
            if let Some(finger) = stick.finger.take() {
                out.push(touch(finger, TouchAction::Up, stick.at));
            }
            stick.at = stick.centre;
        }
        out
    }

    fn free_finger(&self) -> Option<u8> {
        let used: Vec<u8> = self
            .taps
            .iter()
            .filter_map(|t| t.finger)
            .chain(self.sticks.iter().filter_map(|s| s.finger))
            .collect();
        (FIRST_FINGER..=nectarlink_core::MIRROR_MAX_POINTER).find(|f| !used.contains(f))
    }
}

/// Starts a joystick's slide from where its finger is to where its keys
/// point now. A finger already there with no key held lifts at once.
fn slide(stick: &mut Stick, now: u64) -> Option<Touch> {
    let to = stick.aim();
    stick.from = stick.at;
    stick.to = to;
    stick.since = now;
    stick.moving = to != stick.at;
    if !stick.moving && !stick.any_held() {
        let finger = stick.finger.take()?;
        return Some(touch(finger, TouchAction::Up, stick.at));
    }
    None
}

fn touch(pointer: u8, action: TouchAction, (x, y): (f32, f32)) -> Touch {
    Touch { pointer, action, x, y }
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keymap::profile::{Orientation, StickKeys};

    fn profile(items: Vec<Item>) -> Profile {
        Profile { items, ..Profile::new("Game", None, Orientation::Landscape) }
    }

    fn tap(key: &str, x: f32, y: f32) -> Item {
        Item::Tap { key: key.into(), x, y }
    }

    fn stick() -> Item {
        Item::Joystick { x: 0.2, y: 0.7, r: 0.1, keys: StickKeys::default() }
    }

    fn close(a: (f32, f32), b: (f32, f32)) -> bool {
        (a.0 - b.0).abs() < 1e-5 && (a.1 - b.1).abs() < 1e-5
    }

    /// Ticks every 10 ms from `from` until the joysticks stop.
    fn settle(engine: &mut Engine, from: u64) -> Vec<Touch> {
        let mut out = Vec::new();
        let mut now = from;
        while engine.moving() {
            now += 10;
            out.extend(engine.tick(now));
            assert!(now < from + 1000, "a joystick that never stops");
        }
        out
    }

    #[test]
    fn a_tap_holds_its_finger_while_the_key_is_down() {
        let mut e = Engine::new(&profile(vec![tap("KeyE", 0.8, 0.6)]), 2.0);
        assert!(e.maps("KeyE"));
        assert!(!e.maps("KeyQ"));
        assert_eq!(e.key_down("KeyE", 0), vec![touch(1, TouchAction::Down, (0.8, 0.6))]);
        // The key's repeats while it's held change nothing.
        assert!(e.key_down("KeyE", 30).is_empty());
        assert!(e.key_down("KeyE", 60).is_empty());
        assert!(!e.moving());
        assert_eq!(e.key_up("KeyE", 500), vec![touch(1, TouchAction::Up, (0.8, 0.6))]);
        assert!(e.key_up("KeyE", 510).is_empty());
        // Keys the profile doesn't use are left alone.
        assert!(e.key_down("KeyQ", 600).is_empty());
        assert!(e.key_up("KeyQ", 610).is_empty());
        assert_eq!(e.fingers_down(), 0);
    }

    #[test]
    fn a_tap_without_a_key_does_nothing() {
        let mut e = Engine::new(&profile(vec![tap("", 0.5, 0.5)]), 1.0);
        assert!(!e.maps(""));
        assert!(e.key_down("", 0).is_empty());
    }

    #[test]
    fn a_joystick_slides_to_where_its_key_points_and_back() {
        let mut e = Engine::new(&profile(vec![stick()]), 2.0);
        // Down at the centre at once, then four steps right over 40 ms.
        assert_eq!(e.key_down("KeyD", 100), vec![touch(1, TouchAction::Down, (0.2, 0.7))]);
        assert!(e.moving());
        assert!(e.tick(105).is_empty(), "not a step yet");
        let steps = settle(&mut e, 100);
        assert_eq!(steps.len(), 4);
        assert!(steps.iter().all(|t| t.action == TouchAction::Move && t.pointer == 1));
        assert!(close((steps[0].x, steps[0].y), (0.225, 0.7)));
        assert!(close((steps[3].x, steps[3].y), (0.3, 0.7)));
        assert!(!e.moving());

        // Held, it stays there with nothing to do.
        assert!(e.tick(5000).is_empty());

        // Let go: back to the centre, then up.
        assert!(e.key_up("KeyD", 6000).is_empty());
        let back = settle(&mut e, 6000);
        assert_eq!(back.len(), 5);
        assert!(close((back[3].x, back[3].y), (0.2, 0.7)));
        assert_eq!(back[4], touch(1, TouchAction::Up, (0.2, 0.7)));
        assert_eq!(e.fingers_down(), 0);
        assert!(!e.moving());
    }

    #[test]
    fn a_diagonal_reaches_as_far_as_a_straight_line() {
        // On a screen twice as wide as it's tall, up reaches 0.2 of the height.
        let mut e = Engine::new(&profile(vec![stick()]), 2.0);
        e.key_down("KeyW", 0);
        let up = settle(&mut e, 0);
        assert!(close((up[3].x, up[3].y), (0.2, 0.5)));

        e.key_down("KeyD", 1000);
        let diagonal = settle(&mut e, 1000);
        let end = diagonal.last().unwrap();
        let (dx, dy) = (end.x - 0.2, (end.y - 0.7) / 2.0);
        assert!(((dx * dx + dy * dy).sqrt() - 0.1).abs() < 1e-5, "{dx}, {dy}");
        assert!(dx > 0.0 && dy < 0.0);

        // Opposite keys cancel out: back at the centre, still down.
        e.key_down("KeyA", 2000);
        e.key_up("KeyW", 2000);
        let centre = settle(&mut e, 2000);
        let end = centre.last().unwrap();
        assert_eq!(end.action, TouchAction::Move);
        assert!(close((end.x, end.y), (0.2, 0.7)));
        assert_eq!(e.fingers_down(), 1);
    }

    #[test]
    fn a_joystick_turning_mid_slide_turns_from_where_it_is() {
        let mut e = Engine::new(&profile(vec![stick()]), 1.0);
        e.key_down("KeyD", 0);
        let first = e.tick(20);
        assert!(close((first[0].x, first[0].y), (0.25, 0.7)));
        e.key_up("KeyD", 20);
        e.key_down("KeyS", 20);
        let turned = settle(&mut e, 20);
        assert!(close((turned[0].x, turned[0].y), (0.2375, 0.725)));
        let end = turned.last().unwrap();
        assert!(close((end.x, end.y), (0.2, 0.8)));
    }

    #[test]
    fn several_keys_are_several_fingers() {
        let mut e = Engine::new(&profile(vec![stick(), tap("KeyE", 0.8, 0.6), tap("Space", 0.9, 0.8)]), 2.0);
        let walk = e.key_down("KeyW", 0);
        let skill = e.key_down("KeyE", 5);
        let jump = e.key_down("Space", 6);
        assert_eq!(walk[0].pointer, 1);
        assert_eq!(skill, vec![touch(2, TouchAction::Down, (0.8, 0.6))]);
        assert_eq!(jump, vec![touch(3, TouchAction::Down, (0.9, 0.8))]);
        assert_eq!(e.fingers_down(), 3);
        assert!(settle(&mut e, 6).iter().all(|t| t.pointer == 1));

        // A finger let go is free for the next key.
        assert_eq!(e.key_up("KeyE", 100)[0].pointer, 2);
        assert_eq!(e.key_down("KeyE", 110)[0].pointer, 2);
    }

    #[test]
    fn nine_fingers_at_most() {
        let keys = ["KeyQ", "KeyW", "KeyE", "KeyR", "KeyT", "KeyY", "KeyU", "KeyI", "KeyO", "KeyP"];
        let items = keys.iter().map(|k| tap(k, 0.5, 0.5)).collect();
        let mut e = Engine::new(&profile(items), 1.0);
        for (i, key) in keys.iter().enumerate() {
            let out = e.key_down(key, i as u64);
            if i < 9 {
                assert_eq!(out[0].pointer as usize, i + 1);
            } else {
                assert!(out.is_empty(), "a tenth key gets no finger");
            }
        }
        assert_eq!(e.fingers_down(), 9);
        // Its release lifts nothing it didn't put down.
        assert!(e.key_up("KeyP", 20).is_empty());
    }

    #[test]
    fn losing_the_keyboard_lifts_every_finger() {
        let mut e = Engine::new(&profile(vec![stick(), tap("KeyE", 0.8, 0.6)]), 2.0);
        e.key_down("KeyD", 0);
        e.key_down("KeyE", 0);
        e.tick(20);
        let lifted = e.lift_all();
        assert_eq!(lifted.len(), 2);
        assert!(lifted.iter().all(|t| t.action == TouchAction::Up));
        assert!(lifted.contains(&touch(2, TouchAction::Up, (0.8, 0.6))));
        assert!(!e.moving());
        assert_eq!(e.fingers_down(), 0);
        assert!(e.lift_all().is_empty());
        // The keys still held on the keyboard then come up to nothing...
        assert!(e.key_up("KeyD", 50).is_empty());
        assert!(e.key_up("KeyE", 50).is_empty());
        // ...and a fresh press works as ever.
        assert_eq!(e.key_down("KeyE", 60), vec![touch(1, TouchAction::Down, (0.8, 0.6))]);
    }

    #[test]
    fn a_joystick_at_the_edge_stays_on_the_screen() {
        let edge = Item::Joystick { x: 0.02, y: 0.98, r: 0.1, keys: StickKeys::default() };
        let mut e = Engine::new(&profile(vec![edge]), 1.0);
        e.key_down("KeyA", 0);
        e.key_down("KeyS", 0);
        let end = *settle(&mut e, 0).last().unwrap();
        assert!((0.0..=1.0).contains(&end.x) && (0.0..=1.0).contains(&end.y));
    }
}
