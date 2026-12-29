// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Keys and mouse buttons that phones hold down on this PC (`input.hold`,
//! `docs/protocol/remote.md` §3.5): who holds what, and when it's let go.
//!
//! Each phone says everything it has down with every change and again every
//! 100 ms. A key is down on the PC while any phone holds it, and pressed and
//! let go once. A phone's keys are let go when it says so, after
//! [`RELEASE_AFTER`] of silence, when it leaves or may not control the PC any
//! more, when NectarLink quits, and when input doesn't reach the user's desktop
//! (Windows' lock screen or an administrator prompt).
//!
//! A release that may not have arrived is owed: the key stays on the list and
//! is let go again as soon as input reaches the desktop. What does the pressing
//! is behind [`Hands`], so all of this is the same, and tested, on every system.
//! [`guard`] is for the app dying meanwhile.

use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use nectarlink_core::{DeviceId, MouseButton, held_keys, remote_keys};

pub mod guard;

/// No word from a phone for this long: everything it holds is let go.
pub const RELEASE_AFTER: Duration = Duration::from_millis(1000);
/// After such a silence, words that come closer together than this waited on the way:
/// what they say may be over already. A phone says it every 100 ms.
const CAUGHT_UP_AFTER: Duration = Duration::from_millis(50);
/// How often to look, while anything is down, whether it still may be.
pub const LOOK_EVERY: Duration = Duration::from_millis(100);

/// What presses keys and buttons on this PC.
pub trait Hands {
    /// A key as it was pressed. It's let go as the same one, whatever the
    /// keyboard's language is by then.
    type Pressed;

    /// Whether input reaches the user's desktop now.
    fn reaches(&mut self) -> bool;
    /// Presses `key`. `None` when this PC has no such key.
    fn press(&mut self, key: &'static str) -> Option<Self::Pressed>;
    /// Presses it once more, as a keyboard does while a key stays down.
    fn repeat(&mut self, pressed: &Self::Pressed);
    /// Lets go of it. `false` when that may not have arrived.
    fn release(&mut self, pressed: &Self::Pressed) -> bool;
    /// `phone` had the buttons `before` down and has `now` (bits of
    /// [`button_bit`]). `false` when a release may not have arrived.
    fn buttons(&mut self, phone: DeviceId, before: u8, now: u8) -> bool;
    /// How long a key is down before it repeats, and how often then. `None`
    /// where the system repeats a key that's down by itself.
    fn repeats(&mut self) -> Option<(Duration, Duration)>;
}

/// The bit of `button`, as elsewhere in the app.
pub fn button_bit(button: MouseButton) -> u8 {
    match button {
        MouseButton::Left => 1,
        MouseButton::Right => 2,
        MouseButton::Middle => 4,
    }
}

/// One phone's `hold`.
#[derive(Clone)]
pub struct Hold {
    /// Its session's number, higher for a later one, and its own within that.
    pub session: u64,
    pub n: u32,
    pub keys: Vec<&'static str>,
    /// Bits of [`button_bit`].
    pub buttons: u8,
}

/// Never prints the keys: they're what was typed (protocol v0 §11).
impl std::fmt::Debug for Hold {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Hold({} keys, buttons {:#b})", self.keys.len(), self.buttons)
    }
}

/// Why a phone may not hold anything any more.
#[derive(Clone, Copy, Debug)]
pub enum Leave {
    /// It may not control this PC now.
    NotAllowed,
    /// Its connection ended. `now` is the session it has since then, if it's back
    /// already: word of the old one's end can come late.
    Gone { now: Option<u64> },
}

struct Phone {
    /// Of the last `hold` that counted.
    last: (u64, u32),
    /// Sessions up to this one are over.
    over: u64,
    keys: Vec<&'static str>,
    buttons: u8,
    seen: Instant,
    /// What this PC let go of by itself, or couldn't press: it stays up until
    /// the phone has let go of it too.
    up_keys: Vec<&'static str>,
    up_buttons: u8,
    /// The buttons that were pressed for it.
    pressed_buttons: u8,
    /// It went quiet with something down, in this session.
    quiet: Option<Quiet>,
}

struct Quiet {
    session: u64,
    /// Its first word since.
    back: Option<Instant>,
}

impl Phone {
    /// Whether what it says at `came` may be from before it went quiet.
    fn catches_up(&mut self, session: u64, came: Instant) -> bool {
        let Some(quiet) = self.quiet.as_mut().filter(|quiet| quiet.session == session) else {
            self.quiet = None;
            return false;
        };
        let back = *quiet.back.get_or_insert(came);
        if came.saturating_duration_since(back) < CAUGHT_UP_AFTER {
            return true;
        }
        self.quiet = None;
        false
    }

    fn holds(&self) -> bool {
        !self.keys.is_empty() || self.buttons != 0
    }

    fn let_go(&mut self) {
        self.keys.clear();
        self.buttons = 0;
        self.up_keys.clear();
        self.up_buttons = 0;
    }

    fn wanted_buttons(&self) -> u8 {
        self.buttons & !self.up_buttons
    }
}

struct Down<P> {
    key: &'static str,
    pressed: P,
    /// It has to be let go of, whoever holds it now.
    owed: bool,
}

/// Everything phones hold on this PC.
pub struct Held<H: Hands> {
    hands: H,
    phones: HashMap<DeviceId, Phone>,
    /// The keys that are down, in the order they were pressed.
    down: Vec<Down<H::Pressed>>,
    /// The key that repeats, and when next.
    repeat: Option<(&'static str, Instant)>,
    /// NectarLink quits: nothing is pressed any more.
    ended: bool,
}

impl<H: Hands> std::fmt::Debug for Held<H> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Held")
            .field("phones", &self.phones.len())
            .field("down", &self.down.len())
            .field("ended", &self.ended)
            .finish_non_exhaustive()
    }
}

impl<H: Hands> Held<H> {
    pub fn new(hands: H) -> Self {
        Self { hands, phones: HashMap::new(), down: Vec::new(), repeat: None, ended: false }
    }

    pub fn hands(&mut self) -> &mut H {
        &mut self.hands
    }

    /// `phone` said at `came` what it holds; it's `now`.
    pub fn set(&mut self, phone: DeviceId, hold: Hold, came: Instant, now: Instant) {
        let this = self.phones.entry(phone).or_insert_with(|| Phone {
            last: (0, 0),
            over: 0,
            keys: Vec::new(),
            buttons: 0,
            seen: came,
            up_keys: Vec::new(),
            up_buttons: 0,
            pressed_buttons: 0,
            quiet: None,
        });
        let number = (hold.session, hold.n);
        // An old one can't press anything again.
        if number <= this.last || hold.session <= this.over {
            return;
        }
        this.last = number;
        this.seen = came;
        // It waited here (a desktop asking the user, say): too late to count.
        let late = now.saturating_duration_since(came) >= RELEASE_AFTER;
        // Or the link stood still, and all it held up comes at once: pressing now would
        // click where the pointer is by now, for a finger that's long gone.
        if this.catches_up(hold.session, came) || late {
            this.let_go();
        } else {
            this.up_keys.retain(|key| hold.keys.contains(key));
            this.up_buttons &= hold.buttons;
            this.keys = hold.keys;
            this.buttons = hold.buttons;
        }
        self.settle(now);
    }

    /// `phone` may not hold anything any more. Nothing from a connection that ended
    /// counts after that.
    pub fn leave(&mut self, phone: DeviceId, why: Leave, now: Instant) {
        if let Some(this) = self.phones.get_mut(&phone) {
            let last = this.last.0;
            let over = match why {
                Leave::NotAllowed => this.over,
                Leave::Gone { now: None } => last,
                Leave::Gone { now: Some(session) } => session.saturating_sub(1),
            };
            this.over = this.over.max(over);
            // Not what it holds through the new one.
            if !matches!(why, Leave::Gone { .. }) || last <= this.over {
                this.let_go();
            }
        }
        self.settle(now);
    }

    /// To be called when [`Held::next_look`] is over. Gives the phones that went quiet
    /// with something down.
    pub fn look(&mut self, now: Instant) -> Vec<DeviceId> {
        let mut quiet = Vec::new();
        for (id, phone) in &mut self.phones {
            if phone.holds() && now.saturating_duration_since(phone.seen) >= RELEASE_AFTER {
                phone.let_go();
                phone.quiet = Some(Quiet { session: phone.last.0, back: None });
                quiet.push(*id);
            }
        }
        self.settle(now);
        if let Some((key, at)) = self.repeat
            && now >= at
            && let Some(down) = self.down.iter().find(|down| down.key == key)
        {
            self.hands.repeat(&down.pressed);
            let every = self.hands.repeats().map_or(LOOK_EVERY, |(_, every)| every);
            // From now: what a stall missed isn't caught up on.
            self.repeat = Some((key, now + every));
        }
        quiet
    }

    /// Lets go of everything, for good. `false` when something may still be down.
    pub fn end(&mut self, now: Instant) -> bool {
        self.ended = true;
        for phone in self.phones.values_mut() {
            phone.let_go();
        }
        self.settle(now);
        self.is_idle()
    }

    /// How long until [`Held::look`] is due. `None` while nothing is down.
    pub fn next_look(&self, now: Instant) -> Option<Duration> {
        if self.is_idle() {
            return None;
        }
        let repeat = self.repeat.map_or(LOOK_EVERY, |(_, at)| at.saturating_duration_since(now));
        Some(repeat.min(LOOK_EVERY))
    }

    fn is_idle(&self) -> bool {
        self.down.is_empty() && self.phones.values().all(|p| !p.holds() && p.pressed_buttons == 0)
    }

    /// Lets go of what nobody holds any more and presses what's new.
    fn settle(&mut self, now: Instant) {
        if !self.hands.reaches() {
            // A password box, perhaps. What's down is let go once the desktop is back,
            // and isn't pressed again by a phone that just kept holding.
            for phone in self.phones.values_mut() {
                phone.up_keys = phone.keys.clone();
                phone.up_buttons = phone.buttons;
            }
            for down in &mut self.down {
                down.owed = true;
            }
            self.repeat = None;
            return;
        }
        let mut wanted: Vec<&'static str> = Vec::new();
        if !self.ended {
            for phone in self.phones.values() {
                for key in &phone.keys {
                    if !phone.up_keys.contains(key) && !wanted.contains(key) {
                        wanted.push(key);
                    }
                }
            }
        }
        // Ctrl goes down before the C it's for, and comes up after it.
        wanted.sort_by_key(|key| !held_keys::is_modifier(key));
        for mut down in std::mem::take(&mut self.down).into_iter().rev() {
            if wanted.contains(&down.key) && !down.owed {
                self.down.insert(0, down);
                continue;
            }
            if self.repeat.is_some_and(|(key, _)| key == down.key) {
                self.repeat = None;
            }
            if !self.hands.release(&down.pressed) {
                down.owed = true;
                self.down.insert(0, down);
            }
        }
        for key in wanted {
            if self.down.iter().any(|down| down.key == key) {
                continue;
            }
            let Some(pressed) = self.hands.press(key) else {
                for phone in self.phones.values_mut().filter(|phone| phone.keys.contains(&key)) {
                    phone.up_keys.push(key);
                }
                continue;
            };
            self.down.push(Down { key, pressed, owed: false });
            // As on a keyboard, the key pressed last repeats.
            self.repeat = match self.hands.repeats() {
                Some((delay, _)) if repeats(key) => Some((key, now + delay)),
                _ => None,
            };
        }
        for (id, phone) in &mut self.phones {
            let before = phone.pressed_buttons;
            let wanted = if self.ended { 0 } else { phone.wanted_buttons() };
            if before != wanted {
                let done = self.hands.buttons(*id, before, wanted);
                phone.pressed_buttons = if done { wanted } else { before | wanted };
            }
        }
    }
}

/// However the thread that has it ends, nothing stays down.
impl<H: Hands> Drop for Held<H> {
    fn drop(&mut self) {
        self.end(Instant::now());
    }
}

/// Whether `key` repeats while it's down. Not the ones that would switch
/// something on and off, or take one picture after the other.
fn repeats(key: &str) -> bool {
    !held_keys::is_modifier(key)
        && ![
            remote_keys::PRINT_SCREEN,
            remote_keys::VOLUME_MUTE,
            remote_keys::MEDIA_PLAY_PAUSE,
            remote_keys::MEDIA_NEXT,
            remote_keys::MEDIA_PREVIOUS,
        ]
        .contains(&key)
}

/// A key as Windows takes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WindowsKey {
    /// Its virtual key: the left one for Ctrl, Alt and Shift.
    pub vk: u16,
    pub scan: u16,
    pub extended: bool,
}

impl WindowsKey {
    /// Whether an event for the virtual key `vk` is for this key. Ctrl, Alt and
    /// Shift without a side are the left ones.
    pub fn is_vk(&self, vk: u16) -> bool {
        self.vk
            == match vk {
                0x10 => 0xA0,
                0x11 => 0xA2,
                0x12 => 0xA4,
                vk => vk,
            }
    }

    /// Whether an event for the place `scan` on the keyboard is for this key.
    pub fn is_at(&self, scan: u16, extended: bool) -> bool {
        (self.scan, self.extended) == (scan & 0xFF, extended)
    }

    /// All of it in one number.
    pub fn code(&self) -> u32 {
        u32::from(self.vk & 0xFF) | u32::from(self.scan & 0xFF) << 8 | u32::from(self.extended) << 16
    }

    pub fn of_code(code: u32) -> Option<Self> {
        let [vk, scan, extended, rest] = code.to_le_bytes();
        (vk != 0 && extended <= 1 && rest == 0).then_some(Self {
            vk: u16::from(vk),
            scan: u16::from(scan),
            extended: extended == 1,
        })
    }

    /// The virtual key that has `sign` on a US keyboard.
    pub fn us_sign(sign: char) -> Option<u16> {
        Some(match sign {
            ';' => 0xBA,
            '=' => 0xBB,
            ',' => 0xBC,
            '-' => 0xBD,
            '.' => 0xBE,
            '/' => 0xBF,
            '`' => 0xC0,
            '[' => 0xDB,
            '\\' => 0xDC,
            ']' => 0xDD,
            '\'' => 0xDE,
            _ => return None,
        })
    }
}

/// The Linux key code of a letter, a digit or a sign on a US keyboard.
pub fn us_key(ch: char) -> Option<u16> {
    [("1234567890-=", 2), ("qwertyuiop[]", 16), ("asdfghjkl;'`", 30), ("\\zxcvbnm,./", 43)]
        .into_iter()
        .find_map(|(row, first)| row.find(ch).map(|at| first + at as u16))
}

/// Windows' keyboard settings as times: `delay` 0 to 3 is a quarter of a second
/// to a whole one, `speed` 0 to 31 is 2.5 to 30 times a second.
pub fn windows_repeats(delay: u32, speed: u32) -> (Duration, Duration) {
    let per_second = 2.5 + f64::from(speed.min(31)) * 27.5 / 31.0;
    (Duration::from_millis(250 * u64::from(delay.min(3) + 1)), Duration::from_secs_f64(1.0 / per_second))
}

/// macOS' keyboard settings as times, in its unit of 15 ms. `None` for what isn't
/// set. Its slowest setting is off, which is a very long delay.
pub fn mac_repeats(delay: Option<i64>, every: Option<i64>) -> (Duration, Duration) {
    let units = |set: Option<i64>, usual: i64| {
        Duration::from_millis(15 * set.filter(|n| *n > 0).unwrap_or(usual).min(1_000_000) as u64)
    };
    (units(delay, 25), units(every, 6))
}

#[cfg(test)]
mod tests;
