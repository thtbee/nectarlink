// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! This PC's speakers go quiet while its sound plays on a phone (#1082), so
//! it isn't heard twice, and come back as they were afterwards: when the
//! sound stops, when the phone goes away, and when NectarLink quits.
//! `speakers` does the muting, and puts back what a crash left muted.
//!
//! The sound going to the phone mutes them (`pc_audio_stream`), the same for
//! Stream PC audio to phone, Play on phone and Sound on phone, and only while
//! it captures the sound in a way the mute can't silence. On Linux that goes by
//! the sound server (`platform::phone_output`): PulseAudio plays into an output
//! of NectarLink's own instead. macOS has nothing yet.
//!
//! What NectarLink plays here itself (a phone's sound, a call, a video in
//! Photos on Windows) has to be heard: the speakers are on while there's any,
//! and for a moment after.
//!
//! They're muted only if they weren't already, and unmuted only if this muted
//! them and they're still muted: someone who unmutes them meanwhile keeps the
//! sound, and someone who had muted them keeps the quiet.

use std::{
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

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

/// How long the speakers stay on after the last sound of a phone's: a pause
/// between two sentences or songs doesn't turn them off.
const HEARD_FOR: Duration = Duration::from_secs(5);

/// When NectarLink last played a phone's sound here that wasn't silence.
static HEARD: Mutex<Option<Instant>> = Mutex::new(None);

/// A piece of a phone's sound (16-bit samples) is about to play on this PC.
/// Silence doesn't count: a mirrored phone that plays nothing still sends it.
pub fn playing_here(pcm: &[u8]) {
    if has_sound(pcm) {
        *HEARD.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
    }
}

fn has_sound(pcm: &[u8]) -> bool {
    // A few steps around zero are noise from scaling, not sound.
    pcm.as_chunks::<2>().0.iter().any(|&sample| i16::from_le_bytes(sample).unsigned_abs() > 2)
}

/// Whether this PC's speakers have to be heard, for a phone's sound.
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub fn heard_here() -> bool {
    HEARD.lock().unwrap_or_else(|e| e.into_inner()).is_some_and(|at| at.elapsed() < HEARD_FOR)
}

/// The phone plays this PC's sound now: mutes the speakers, if the setting
/// says so and they aren't muted already. Asked for again, it tries once more
/// what failed.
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn silence_keeps_no_speakers_on() {
        let pcm = |samples: &[i16]| samples.iter().flat_map(|s| s.to_le_bytes()).collect::<Vec<u8>>();
        assert!(!has_sound(&[]));
        assert!(!has_sound(&pcm(&[0, 0, 1, -2])));
        assert!(has_sound(&pcm(&[0, 0, 40, 0])));
        assert!(has_sound(&pcm(&[i16::MIN])));
    }
}
