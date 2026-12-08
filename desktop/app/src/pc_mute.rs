// SPDX-License-Identifier: GPL-3.0-or-later
//! This PC's speakers go quiet while its sound plays on a phone (#1082), so
//! it isn't heard twice, and come back as they were afterwards: when the
//! sound stops, when the phone goes away, and when NectarLink quits. While
//! they're muted, a note in the data folder says so; a crash leaves it there,
//! and the next start unmutes them.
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

use std::{
    path::PathBuf,
    sync::{
        Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
    },
};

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
        keeper().hold(&Live, &NoteFile);
    }
}

/// The phone doesn't play it anymore: unmutes the speakers if `hold` muted them.
pub fn release() {
    keeper().release(&Live, &NoteFile);
}

/// NectarLink is quitting: the speakers come back, and nothing mutes them again.
pub fn close() {
    keeper().close(&Live, &NoteFile);
}

/// At start: unmutes the speakers a crash left muted.
pub fn recover() {
    keeper().recover(&Live, &NoteFile);
}

static KEEPER: Mutex<Keeper> = Mutex::new(Keeper::new());

fn keeper() -> MutexGuard<'static, Keeper> {
    KEEPER.lock().unwrap_or_else(|e| e.into_inner())
}

/// This PC's speakers: the default output.
trait Speakers {
    /// Whether they're muted; `None` when there are none to ask.
    fn muted(&self) -> Option<bool>;
    /// Mutes or unmutes them; true if that worked.
    fn set_muted(&self, muted: bool) -> bool;
}

/// The note that says the speakers are muted by this, kept on disk so a
/// crash can't lose it.
trait Note {
    fn written(&self) -> bool;
    /// True if it's on disk now.
    fn write(&self) -> bool;
    fn remove(&self);
}

/// The bookkeeping: whether a phone plays the sound, and whether this muted
/// the speakers for it.
struct Keeper {
    holding: bool,
    muted_by_us: bool,
    closed: bool,
}

impl Keeper {
    const fn new() -> Keeper {
        Keeper { holding: false, muted_by_us: false, closed: false }
    }

    fn hold(&mut self, speakers: &impl Speakers, note: &impl Note) {
        if self.holding || self.closed {
            return;
        }
        self.holding = true;
        // Muted already (by the user), or no speakers: nothing to do or undo.
        if speakers.muted() != Some(false) {
            return;
        }
        // Without the note a crash would leave them muted: better heard twice.
        if !note.write() {
            tracing::info!("can't note the mute, so this PC's speakers stay on");
            return;
        }
        if speakers.set_muted(true) {
            self.muted_by_us = true;
            tracing::info!("this PC's speakers muted while a phone plays its sound");
        } else {
            note.remove();
        }
    }

    fn release(&mut self, speakers: &impl Speakers, note: &impl Note) {
        self.holding = false;
        if std::mem::take(&mut self.muted_by_us) {
            tracing::info!("this PC's speakers back as they were");
            unmute(speakers, note);
        }
    }

    fn close(&mut self, speakers: &impl Speakers, note: &impl Note) {
        self.release(speakers, note);
        self.closed = true;
    }

    fn recover(&mut self, speakers: &impl Speakers, note: &impl Note) {
        if self.muted_by_us || !note.written() {
            return;
        }
        tracing::info!("unmuting this PC's speakers, muted for a phone before NectarLink stopped");
        unmute(speakers, note);
    }
}

/// Unmutes speakers this muted, unless someone unmuted them already, and
/// removes the note. With no speakers to ask, or one that won't unmute, the
/// note stays for the next start to try again.
fn unmute(speakers: &impl Speakers, note: &impl Note) {
    match speakers.muted() {
        Some(true) => {
            if speakers.set_muted(false) {
                note.remove();
            }
        }
        Some(false) => note.remove(),
        None => {}
    }
}

/// The real speakers.
struct Live;

impl Speakers for Live {
    fn muted(&self) -> Option<bool> {
        crate::platform::audio::speaker_state().map(|(_, muted)| muted)
    }

    fn set_muted(&self, muted: bool) -> bool {
        match crate::platform::audio::set_speaker_mute(muted) {
            Ok(()) => true,
            Err(e) => {
                tracing::debug!(error = %e, muted, "can't set this PC's speakers");
                false
            }
        }
    }
}

/// The note in the data folder.
struct NoteFile;

impl NoteFile {
    fn path() -> Option<PathBuf> {
        crate::core_host::try_host().map(|host| host.data_dir.join("speakers-muted-for-phone"))
    }
}

impl Note for NoteFile {
    fn written(&self) -> bool {
        Self::path().is_some_and(|path| path.exists())
    }

    fn write(&self) -> bool {
        Self::path().is_some_and(|path| std::fs::write(path, b"").is_ok())
    }

    fn remove(&self) {
        if let Some(path) = Self::path() {
            let _ = std::fs::remove_file(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    /// Stand-in speakers: muted or not (`None`: none there), and whether
    /// setting them works.
    struct Fake {
        muted: Cell<Option<bool>>,
        works: Cell<bool>,
    }

    impl Fake {
        fn new(muted: bool) -> Fake {
            Fake { muted: Cell::new(Some(muted)), works: Cell::new(true) }
        }
    }

    impl Speakers for Fake {
        fn muted(&self) -> Option<bool> {
            self.muted.get()
        }

        fn set_muted(&self, muted: bool) -> bool {
            if self.works.get() && self.muted.get().is_some() {
                self.muted.set(Some(muted));
                true
            } else {
                false
            }
        }
    }

    struct Paper {
        written: Cell<bool>,
        writable: Cell<bool>,
    }

    impl Paper {
        fn new() -> Paper {
            Paper { written: Cell::new(false), writable: Cell::new(true) }
        }
    }

    impl Note for Paper {
        fn written(&self) -> bool {
            self.written.get()
        }

        fn write(&self) -> bool {
            if self.writable.get() {
                self.written.set(true);
            }
            self.written.get()
        }

        fn remove(&self) {
            self.written.set(false);
        }
    }

    #[test]
    fn muted_while_a_phone_plays_and_back_afterwards() {
        let (speakers, note, mut keeper) = (Fake::new(false), Paper::new(), Keeper::new());
        keeper.hold(&speakers, &note);
        assert_eq!(speakers.muted(), Some(true));
        assert!(note.written(), "noted before muting, for a crash");
        keeper.release(&speakers, &note);
        assert_eq!(speakers.muted(), Some(false));
        assert!(!note.written());
    }

    #[test]
    fn speakers_the_user_muted_stay_muted() {
        let (speakers, note, mut keeper) = (Fake::new(true), Paper::new(), Keeper::new());
        keeper.hold(&speakers, &note);
        assert!(!note.written(), "nothing to undo");
        keeper.release(&speakers, &note);
        assert_eq!(speakers.muted(), Some(true), "never unmuted by this");
    }

    #[test]
    fn speakers_the_user_unmuted_meanwhile_stay_on() {
        let (speakers, note, mut keeper) = (Fake::new(false), Paper::new(), Keeper::new());
        keeper.hold(&speakers, &note);
        speakers.muted.set(Some(false));
        keeper.release(&speakers, &note);
        assert_eq!(speakers.muted(), Some(false));
        assert!(!note.written());
        // Muted by the user after that: not this one's to undo.
        speakers.muted.set(Some(true));
        keeper.release(&speakers, &note);
        assert_eq!(speakers.muted(), Some(true));
    }

    #[test]
    fn holding_again_changes_nothing_and_releasing_twice_is_harmless() {
        let (speakers, note, mut keeper) = (Fake::new(false), Paper::new(), Keeper::new());
        keeper.hold(&speakers, &note);
        // The user unmutes while it still plays; a new capture must not mute again.
        speakers.muted.set(Some(false));
        keeper.hold(&speakers, &note);
        assert_eq!(speakers.muted(), Some(false));
        keeper.release(&speakers, &note);
        keeper.release(&speakers, &note);
        assert_eq!(speakers.muted(), Some(false));
        // The next time a phone plays, it mutes again.
        keeper.hold(&speakers, &note);
        assert_eq!(speakers.muted(), Some(true));
    }

    #[test]
    fn without_the_note_the_speakers_stay_on() {
        let (speakers, note, mut keeper) = (Fake::new(false), Paper::new(), Keeper::new());
        note.writable.set(false);
        keeper.hold(&speakers, &note);
        assert_eq!(speakers.muted(), Some(false));
        keeper.release(&speakers, &note);
        assert_eq!(speakers.muted(), Some(false));
    }

    #[test]
    fn a_mute_that_fails_leaves_no_note() {
        let (speakers, note, mut keeper) = (Fake::new(false), Paper::new(), Keeper::new());
        speakers.works.set(false);
        keeper.hold(&speakers, &note);
        assert_eq!(speakers.muted(), Some(false));
        assert!(!note.written());
        // Nothing was muted, so nothing is unmuted.
        speakers.works.set(true);
        speakers.muted.set(Some(true));
        keeper.release(&speakers, &note);
        assert_eq!(speakers.muted(), Some(true));
    }

    #[test]
    fn no_speakers_no_mute() {
        let (speakers, note, mut keeper) = (Fake::new(false), Paper::new(), Keeper::new());
        speakers.muted.set(None);
        keeper.hold(&speakers, &note);
        assert!(!note.written());
    }

    #[test]
    fn an_unmute_that_fails_keeps_the_note_for_the_next_start() {
        let (speakers, note, mut keeper) = (Fake::new(false), Paper::new(), Keeper::new());
        keeper.hold(&speakers, &note);
        speakers.works.set(false);
        keeper.release(&speakers, &note);
        assert!(note.written());
        // The speakers went away meanwhile: the note stays too.
        let mut next_start = Keeper::new();
        speakers.muted.set(None);
        next_start.recover(&speakers, &note);
        assert!(note.written());
        // Back, and they work: unmuted.
        speakers.muted.set(Some(true));
        speakers.works.set(true);
        next_start.recover(&speakers, &note);
        assert_eq!(speakers.muted(), Some(false));
        assert!(!note.written());
    }

    #[test]
    fn a_crash_while_muted_is_put_right_at_the_next_start() {
        let (speakers, note) = (Fake::new(false), Paper::new());
        Keeper::new().hold(&speakers, &note);
        // The keeper is gone without a release, as in a crash.
        let mut next_start = Keeper::new();
        next_start.recover(&speakers, &note);
        assert_eq!(speakers.muted(), Some(false));
        assert!(!note.written());
    }

    #[test]
    fn the_next_start_leaves_speakers_alone_without_a_note() {
        let (speakers, note, mut keeper) = (Fake::new(true), Paper::new(), Keeper::new());
        keeper.recover(&speakers, &note);
        assert_eq!(speakers.muted(), Some(true), "muted by the user");
        // Noted, but the user unmuted them before the start: only the note goes.
        note.written.set(true);
        speakers.muted.set(Some(false));
        keeper.recover(&speakers, &note);
        assert_eq!(speakers.muted(), Some(false));
        assert!(!note.written());
    }

    #[test]
    fn recovering_never_undoes_a_mute_that_is_still_wanted() {
        let (speakers, note, mut keeper) = (Fake::new(false), Paper::new(), Keeper::new());
        keeper.hold(&speakers, &note);
        keeper.recover(&speakers, &note);
        assert_eq!(speakers.muted(), Some(true));
        assert!(note.written());
    }

    #[test]
    fn quitting_puts_them_back_and_nothing_mutes_after() {
        let (speakers, note, mut keeper) = (Fake::new(false), Paper::new(), Keeper::new());
        keeper.hold(&speakers, &note);
        keeper.close(&speakers, &note);
        assert_eq!(speakers.muted(), Some(false));
        assert!(!note.written());
        keeper.hold(&speakers, &note);
        assert_eq!(speakers.muted(), Some(false), "a capture still ending doesn't mute again");
    }
}
