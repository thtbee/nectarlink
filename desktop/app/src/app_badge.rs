// SPDX-License-Identifier: GPL-3.0-or-later
//! The count of what's waiting on the phones, texts not read here and missed
//! calls not looked at, on the app's icons: the Dock icon and the menu bar item
//! on macOS, the taskbar button and the tray icon on Windows, the launcher
//! entry and the tray icon on Linux. The count is [`badges`](crate::badges)'
//! total for every phone; Settings can turn it off.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

/// What the icons show beyond this is "99+".
#[cfg(any(target_os = "macos", test))]
const MOST: u32 = 99;

static COUNT: AtomicU32 = AtomicU32::new(0);
static ENABLED: AtomicBool = AtomicBool::new(true);
/// What the icons were last given (`None` before the first time). Held while
/// they're given the next, so a stale count can't land after a newer one.
static SHOWN: Mutex<Option<u32>> = Mutex::new(None);

/// What the icons show for `count` waiting, with the setting `enabled`.
fn shown(count: u32, enabled: bool) -> u32 {
    if enabled { count } else { 0 }
}

/// The badge's text: nothing for none, "99+" past 99.
#[cfg(any(target_os = "macos", test))]
pub fn label(count: u32) -> String {
    match count {
        0 => String::new(),
        1..=MOST => count.to_string(),
        _ => format!("{MOST}+"),
    }
}

/// How many are waiting now (from any thread).
pub fn set_count(count: u32) {
    COUNT.store(count, Ordering::Relaxed);
    apply(false);
}

/// Settings › Notifications: whether the icons show the count.
pub fn set_enabled(on: bool) {
    ENABLED.store(on, Ordering::Relaxed);
    apply(false);
}

/// Gives the icons the count again: a window or the tray they hang on was made
/// after the last time, and starts without it.
#[allow(dead_code)]
pub fn reapply() {
    apply(true);
}

fn apply(force: bool) {
    let mut last = SHOWN.lock().unwrap_or_else(|e| e.into_inner());
    // Read under the lock: whoever applies last gives the newest state.
    let now = shown(COUNT.load(Ordering::Relaxed), ENABLED.load(Ordering::Relaxed));
    if *last != Some(now) || force {
        *last = Some(now);
        crate::platform::badge::set(now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_waiting_shows_no_badge() {
        assert_eq!(label(0), "");
    }

    #[test]
    fn the_count_shows_up_to_99_then_99_plus() {
        assert_eq!(label(1), "1");
        assert_eq!(label(99), "99");
        assert_eq!(label(100), "99+");
        assert_eq!(label(u32::MAX), "99+");
    }

    #[test]
    fn turned_off_nothing_shows() {
        assert_eq!(shown(7, true), 7);
        assert_eq!(shown(7, false), 0);
    }
}
