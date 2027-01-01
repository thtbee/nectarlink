// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Keeps this computer's screen on while a window needs it: another PC's
//! monitor in full screen (docs/protocol/mirror.md §9.2). The system takes it
//! back by itself when the app ends, however it does.

use std::{
    collections::HashSet,
    hash::Hash,
    sync::{Mutex, OnceLock, mpsc::Sender},
};

use crate::mirror::Window;

/// Who wants the screen on.
#[derive(Debug)]
struct Holders<T>(HashSet<T>);

impl<T: Eq + Hash> Holders<T> {
    fn new() -> Self {
        Holders(HashSet::new())
    }

    /// Takes what `holder` wants; what the system is to do now, if that changed.
    fn set(&mut self, holder: T, on: bool) -> Option<bool> {
        let before = !self.0.is_empty();
        if on {
            self.0.insert(holder);
        } else {
            self.0.remove(&holder);
        }
        let now = !self.0.is_empty();
        (before != now).then_some(now)
    }
}

/// Keeps the screen on for `window`, or lets it go dark as set up on this
/// computer. Cheap to say again.
pub fn hold(window: Window, on: bool) {
    static HOLDERS: Mutex<Option<Holders<Window>>> = Mutex::new(None);
    // Told under the lock, so two changes at once reach the system in order.
    let mut holders = HOLDERS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(on) = holders.get_or_insert_with(Holders::new).set(window, on) {
        tracing::info!(on, "keeping this computer's screen on for a monitor");
        tell(on);
    }
}

/// On a thread of its own, for the whole run: Windows keeps the wish with the
/// thread that had it, and a Linux desktop may take its time to answer.
fn tell(on: bool) {
    static SYSTEM: OnceLock<Option<Sender<bool>>> = OnceLock::new();
    let system = SYSTEM.get_or_init(|| {
        let (ask, asked) = std::sync::mpsc::channel::<bool>();
        std::thread::Builder::new()
            .name("screen-on".into())
            .spawn(move || {
                let mut keep = crate::platform::screen_keeper("Another PC's monitor");
                for on in asked {
                    keep(on);
                }
            })
            .inspect_err(|e| tracing::warn!(error = %e, "the screen may go dark while it's a monitor"))
            .ok()
            .map(|_| ask)
    });
    if let Some(system) = system {
        let _ = system.send(on);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_screen_stays_on_until_the_last_window_lets_go() {
        let mut holders = Holders::new();
        assert_eq!(holders.set(1, false), None, "nothing to let go of");
        assert_eq!(holders.set(1, true), Some(true));
        assert_eq!(holders.set(1, true), None, "said again");
        assert_eq!(holders.set(2, true), None);
        assert_eq!(holders.set(1, false), None, "the other still needs it");
        assert_eq!(holders.set(2, false), Some(false));
        assert_eq!(holders.set(2, true), Some(true));
    }
}
