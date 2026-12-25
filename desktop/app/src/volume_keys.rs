// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The phone's volume buttons as this PC's own volume keys (#643).
//!
//! Windows shows its volume pop-up for a volume key, not for a level an app
//! sets. So on Windows a press of the phone's volume buttons becomes presses
//! of the PC's volume keys, and Windows changes the volume and shows the
//! pop-up. The phone's volume slider still sets the level, and so do Linux and
//! macOS. When Windows takes no notice of the keys (the lock screen, or an
//! admin window in front), the level is set after all.

use std::time::{Duration, Instant};

/// How much one press of a volume key moves Windows' volume, in percent.
const STEP: u8 = 2;

/// Presses this soon after the last one carry on from where it was going,
/// not from where Windows has got to.
const BURST: Duration = Duration::from_millis(800);

/// How long Windows gets to act on the keys before the volume is checked.
#[cfg(windows)]
const SETTLE: Duration = Duration::from_millis(400);

/// One of the PC's volume keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VolumeKey {
    Up,
    Down,
    Mute,
}

/// The volume keys that take the PC from `level` and `muted` to what the
/// phone's buttons asked for: `volume` (`0..=100`) and/or `want_muted`.
/// Nothing for a volume outside `0..=100`, which isn't a button's.
pub fn presses(level: u8, muted: bool, volume: Option<u8>, want_muted: Option<bool>) -> Vec<VolumeKey> {
    if volume.is_some_and(|v| v > 100) {
        return Vec::new();
    }
    let mut keys = Vec::new();
    if let Some(want) = volume {
        let key = match want.cmp(&level) {
            std::cmp::Ordering::Greater => Some(VolumeKey::Up),
            std::cmp::Ordering::Less => Some(VolumeKey::Down),
            // Already at the end: one press shows the pop-up there.
            std::cmp::Ordering::Equal if level == 100 => Some(VolumeKey::Up),
            std::cmp::Ordering::Equal if level == 0 => Some(VolumeKey::Down),
            std::cmp::Ordering::Equal => None,
        };
        if let Some(key) = key {
            let count = (want.abs_diff(level) / STEP).max(1);
            keys.extend(std::iter::repeat_n(key, usize::from(count)));
        }
    }
    if let Some(want) = want_muted
        && want != muted
        // Turning it up unmutes it, as the keyboard's own key does.
        && !(!want && keys.first() == Some(&VolumeKey::Up))
    {
        keys.push(VolumeKey::Mute);
    }
    keys
}

/// A run of presses from the phone, close together.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Burst {
    /// The volume and mute when it began.
    began: (u8, bool),
    /// Where the last press was taking the volume.
    going_to: u8,
    /// When the last press came.
    at: Instant,
    /// Counts the presses, so only the last one checks the outcome.
    press: u64,
}

impl Burst {
    /// The burst after a press at `now`, Windows being at `level`, and the
    /// level the press counts its keys from: where the burst was going, or
    /// `level` for a new one. Windows takes a moment for each key, and
    /// counting from a level it hasn't reached yet would overshoot.
    fn next(this: Option<Burst>, now: Instant, level: u8, muted: bool, volume: Option<u8>) -> (Burst, u8) {
        match this.filter(|b| now.saturating_duration_since(b.at) < BURST) {
            Some(b) => (
                Burst { going_to: volume.unwrap_or(b.going_to), at: now, press: b.press + 1, ..b },
                b.going_to,
            ),
            None => {
                (Burst { began: (level, muted), going_to: volume.unwrap_or(level), at: now, press: 0 }, level)
            }
        }
    }
}

#[cfg(windows)]
static BURST_NOW: std::sync::Mutex<Option<Burst>> = std::sync::Mutex::new(None);

/// Ends the current run of presses, when the level was set some other way
/// (the phone's slider): the next press counts from where Windows is, and a
/// pending check for an earlier press does nothing.
#[cfg(windows)]
pub fn forget_burst() {
    *BURST_NOW.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// What to fix once Windows has had its moment, if it took no notice of the
/// keys: the level, when it hasn't moved since the burst began, and the mute.
fn fixes(
    began: (u8, bool),
    after: (u8, bool),
    volume: Option<u8>,
    want_muted: Option<bool>,
) -> (Option<u8>, Option<bool>) {
    let level = volume.filter(|&v| v <= 100 && v != began.0 && after.0 == began.0);
    let mute = want_muted.filter(|&m| m != after.1);
    (level, mute)
}

/// Presses the PC's volume keys for the phone's volume buttons. False when
/// it didn't, and the level should be set instead.
#[cfg(windows)]
pub fn press(volume: Option<u8>, want_muted: Option<bool>) -> bool {
    use crate::platform;
    if volume.is_some_and(|v| v > 100) {
        return false;
    }
    let Some((level, muted)) = platform::audio::speaker_state() else { return false };
    let (burst, from) = {
        let mut guard = BURST_NOW.lock().unwrap_or_else(|e| e.into_inner());
        let (burst, from) = Burst::next(*guard, Instant::now(), level, muted, volume);
        *guard = Some(burst);
        (burst, from)
    };
    let keys = presses(from, muted, volume, want_muted);
    if keys.is_empty() {
        return false;
    }
    if !platform::input::press_volume_keys(&keys) {
        return false;
    }
    crate::core_host::spawn(async move {
        tokio::time::sleep(SETTLE).await;
        let checked = tokio::task::spawn_blocking(move || settle(burst, volume, want_muted)).await;
        if checked.is_ok() {
            crate::deck::broadcast_live_state();
        }
    });
    true
}

/// After the keys: when the last press of a burst finds Windows took no
/// notice of them, sets what the phone asked for directly.
#[cfg(windows)]
fn settle(burst: Burst, volume: Option<u8>, want_muted: Option<bool>) {
    use crate::platform;
    let latest = *BURST_NOW.lock().unwrap_or_else(|e| e.into_inner());
    // A later press checks for itself; a burst that ended (the slider set the
    // level) has nothing left to check.
    if latest.is_none_or(|b| b.press != burst.press || b.began != burst.began) {
        return;
    }
    let Some(after) = platform::audio::speaker_state() else { return };
    let (level, mute) = fixes(burst.began, after, volume.map(|_| burst.going_to), want_muted);
    if let Some(level) = level {
        tracing::debug!("Windows took no notice of the volume keys; setting the level");
        let _ = platform::audio::set_speaker_volume(level);
    }
    if let Some(m) = mute {
        let _ = platform::audio::set_speaker_mute(m);
    }
    if level.is_some() || mute.is_some() {
        // Set directly: later presses start a burst of their own from there,
        // so their check compares with this level, not the one before it.
        let mut guard = BURST_NOW.lock().unwrap_or_else(|e| e.into_inner());
        if guard.is_some_and(|b| b.press == burst.press && b.began == burst.began) {
            *guard = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use VolumeKey::{Down, Mute, Up};

    #[test]
    fn a_step_of_the_phone_is_two_presses_of_the_pc() {
        // The phone moves 4% a press, Windows' keys 2%.
        assert_eq!(presses(40, false, Some(44), None), vec![Up, Up]);
        assert_eq!(presses(40, false, Some(36), None), vec![Down, Down]);
        // Less than a key's step still presses once, so the pop-up shows.
        assert_eq!(presses(41, false, Some(42), None), vec![Up]);
        assert_eq!(presses(41, false, Some(40), None), vec![Down]);
        // At the ends, one press shows the pop-up where it is.
        assert_eq!(presses(100, false, Some(100), None), vec![Up]);
        assert_eq!(presses(0, false, Some(0), None), vec![Down]);
        assert_eq!(presses(50, false, Some(50), None), Vec::<VolumeKey>::new());
    }

    #[test]
    fn mute_is_the_mute_key_and_turning_up_unmutes() {
        assert_eq!(presses(30, false, None, Some(true)), vec![Mute]);
        assert_eq!(presses(30, true, None, Some(false)), vec![Mute]);
        assert_eq!(presses(30, true, None, Some(true)), Vec::<VolumeKey>::new());
        // Volume up while muted: the key unmutes on its own.
        assert_eq!(presses(30, true, Some(34), Some(false)), vec![Up, Up]);
        assert_eq!(presses(30, false, Some(34), Some(false)), vec![Up, Up]);
    }

    #[test]
    fn the_phone_speaker_switch_is_never_keys() {
        assert!(presses(30, false, Some(200), None).is_empty());
        assert!(presses(30, false, Some(201), None).is_empty());
    }

    #[test]
    fn a_burst_counts_on_from_where_it_was_going() {
        let t = Instant::now();
        let (first, from) = Burst::next(None, t, 40, false, Some(44));
        assert_eq!(first, Burst { began: (40, false), going_to: 44, at: t, press: 0 });
        assert_eq!(from, 40);
        // Windows is still at 42 when the next press comes: it counts from 44.
        let (next, from) = Burst::next(Some(first), t + Duration::from_millis(120), 42, false, Some(48));
        assert_eq!(from, 44);
        assert_eq!(presses(from, false, Some(48), None), vec![Up, Up]);
        assert_eq!((next.began, next.going_to, next.press), ((40, false), 48, 1));
        // Mute keeps where it was going.
        let (muting, from) = Burst::next(Some(next), t + Duration::from_millis(200), 46, false, None);
        assert_eq!((muting.going_to, from), (48, 48));
        // A pause ends it.
        let (later, from) = Burst::next(Some(muting), t + Duration::from_secs(2), 48, false, Some(52));
        assert_eq!((later.began, later.press, from), ((48, false), 0, 48));
    }

    #[test]
    fn the_level_is_set_only_when_the_keys_did_nothing() {
        // Windows moved: nothing to fix.
        assert_eq!(fixes((40, false), (44, false), Some(44), None), (None, None));
        assert_eq!(fixes((40, false), (42, false), Some(44), None), (None, None));
        // It didn't (the lock screen, an admin window in front): set it.
        assert_eq!(fixes((40, false), (40, false), Some(44), None), (Some(44), None));
        // At the end there was nothing to move.
        assert_eq!(fixes((100, false), (100, false), Some(100), None), (None, None));
        // The mute ends as the phone asked, whichever way the keys went.
        assert_eq!(fixes((40, true), (44, true), Some(44), Some(false)), (None, Some(false)));
        assert_eq!(fixes((40, false), (40, true), None, Some(true)), (None, None));
        assert_eq!(fixes((40, false), (40, false), None, Some(true)), (None, Some(true)));
    }
}
