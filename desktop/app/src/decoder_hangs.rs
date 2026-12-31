// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Looks after the decoder threads of every mirroring and the webcam (#1822):
//! one list for the whole app, since they share the graphics drivers they can
//! hang in. A thread of its own looks, so a hang is noticed on a still screen
//! and after the window closed too. It runs only while there are decoders.

use std::{
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
    },
    time::Instant,
};

use nectarlink_desktop_logic::decoder_watch::{Hangs, LOOK_EVERY, Watch};

struct All {
    hangs: Hangs,
    looking: bool,
}

static ALL: Mutex<All> = Mutex::new(All { hangs: Hangs::new(), looking: false });
/// The app quits: nothing is put in place of a decoder any more.
static STOPPED: AtomicBool = AtomicBool::new(false);

fn all() -> MutexGuard<'static, All> {
    ALL.lock().unwrap_or_else(|e| e.into_inner())
}

/// Looks after a decoder thread for as long as it holds `watch`.
pub fn look_after(watch: &Arc<Watch>) {
    let mut all = all();
    all.hangs.add(watch);
    if !all.looking {
        all.looking = nectarlink_core::threads::spawn("decoder-watch", look).is_some();
    }
}

/// Whether decoders may use the graphics cards: not while they keep hanging there.
pub fn cards_decode() -> bool {
    all().hangs.cards_decode(Instant::now())
}

/// Before the app quits.
pub fn stop() {
    STOPPED.store(true, Ordering::Release);
}

fn look() {
    loop {
        std::thread::sleep(LOOK_EVERY);
        let hanging = {
            let mut all = all();
            if all.hangs.is_idle() || STOPPED.load(Ordering::Acquire) {
                all.looking = false;
                return;
            }
            all.hangs.look(Instant::now())
        };
        // Without the lock: who's told starts another decoder.
        for watch in hanging {
            tracing::warn!(on_card = watch.on_card(), cards_decode = cards_decode(), "a video decoder hangs");
            watch.tell();
        }
    }
}
