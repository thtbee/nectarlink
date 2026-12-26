// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! This PC's speakers go quiet while its sound plays on a phone (#1082), so
//! it isn't heard twice, and come back as they were afterwards: when the
//! sound stops, when the phone goes away, and when NectarLink quits.
//! `speakers` does the muting, and puts back what a crash left muted.
//!
//! On Windows the sound going to the phone mutes them (`pc_audio_stream`), the
//! same for Stream PC audio to phone, Play on phone and Sound on phone, and
//! only while it captures the sound in a way the mute can't silence. On
//! Linux, Play on phone and Sound on phone mute them (`pc_mirror`), as before.
//! macOS has neither yet.
//!
//! They're muted only if they weren't already, and unmuted only if this muted
//! them and they're still muted: someone who unmutes them meanwhile keeps the
//! sound, and someone who had muted them keeps the quiet.

use std::sync::atomic::{AtomicBool, Ordering};

use crate::speakers;

/// The setting, Mute this PC while a phone plays its sound: on by default.
static WANTED: AtomicBool = AtomicBool::new(true);

/// Whether this PC should go quiet while a phone plays its sound.
pub fn wanted() -> bool {
    WANTED.load(Ordering::Relaxed)
}

/// The setting changed. Turned off, the speakers come back right away.
pub fn set_wanted(on: bool) {
    WANTED.store(on, Ordering::Relaxed);
    if !on {
        release();
    }
}

/// The phone plays this PC's sound now: mutes the speakers, if the setting
/// says so and they aren't muted already.
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub fn hold() {
    if wanted() {
        speakers::quiet();
    }
}

/// The phone doesn't play it anymore: unmutes the speakers if `hold` muted them.
pub fn release() {
    speakers::give_back();
}
