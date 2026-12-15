// SPDX-License-Identifier: GPL-3.0-or-later
//! Lower the volume during calls (#1090): while a phone call rings or goes
//! on, this PC's speakers go down to a quarter of where they were, and back
//! to exactly that when the call ends, when the call's sound moves to this PC
//! (it has to be heard), and when NectarLink quits. While they're down, a
//! note in the data folder says where they were; a crash leaves it there,
//! and the next start puts them back, as `pc_mute` does for its mute.
//!
//! They're lowered only if they're on and above zero, and put back only if
//! they're still where this left them: someone who turns them up or down
//! meanwhile keeps their own level.

use std::{
    path::PathBuf,
    sync::{Mutex, MutexGuard},
};

/// How far the speakers go down: to this share of their level, in percent.
const LOWERED_TO_PERCENT: u16 = 25;

/// A call started: lowers the speakers, unless they're lowered already.
pub fn lower() {
    keeper().lower(&Live, &NoteFile);
}

/// The call ended, or its sound moved here: the speakers go back to where
/// they were, if `lower` turned them down.
pub fn restore() {
    keeper().restore(&Live, &NoteFile);
}

/// Whether the speakers are down for a call now.
pub fn lowered() -> bool {
    keeper().held.is_some()
}

/// NectarLink is quitting: the speakers go back, and nothing lowers them again.
pub fn close() {
    keeper().close(&Live, &NoteFile);
}

/// At start: puts back speakers a crash left lowered.
pub fn recover() {
    keeper().recover(&Live, &NoteFile);
}

static KEEPER: Mutex<Keeper> = Mutex::new(Keeper::new());

fn keeper() -> MutexGuard<'static, Keeper> {
    KEEPER.lock().unwrap_or_else(|e| e.into_inner())
}

/// This PC's speakers: the default output.
trait Speakers {
    /// Their `(volume 0..=100, muted)`; `None` when there are none to ask.
    fn state(&self) -> Option<(u8, bool)>;
    /// Sets their volume; true if that worked.
    fn set_volume(&self, level: u8) -> bool;
}

/// The note that says the speakers are down for a call and where they were,
/// kept on disk so a crash can't lose it.
trait Note {
    fn read(&self) -> Option<Held>;
    /// True if it's on disk now.
    fn write(&self, held: Held) -> bool;
    fn remove(&self);
}

/// Where the speakers were, and where this put them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Held {
    was: u8,
    set: u8,
}

impl Held {
    fn to_text(self) -> String {
        format!("{} {}", self.was, self.set)
    }

    fn parse(text: &str) -> Option<Held> {
        let mut parts = text.split_whitespace().map(|p| p.parse::<u8>().ok().filter(|v| *v <= 100));
        let held = Held { was: parts.next()??, set: parts.next()?? };
        parts.next().is_none().then_some(held)
    }
}

/// The level the speakers go down to from `level`, if that's lower at all.
fn lowered_from(level: u8) -> Option<u8> {
    let to = ((u16::from(level) * LOWERED_TO_PERCENT + 50) / 100) as u8;
    (to < level).then_some(to)
}

/// Whether the speakers are still where this left them: a level read back can
/// be one off from the one set, after rounding on the way.
fn still_at(level: u8, set: u8) -> bool {
    level.abs_diff(set) <= 1
}

/// The bookkeeping: whether the speakers are down for a call.
struct Keeper {
    held: Option<Held>,
    closed: bool,
}

impl Keeper {
    const fn new() -> Keeper {
        Keeper { held: None, closed: false }
    }

    fn lower(&mut self, speakers: &impl Speakers, note: &impl Note) {
        if self.held.is_some() || self.closed {
            return;
        }
        // Muted, silent or no speakers: nothing to lower, or undo.
        let Some((was, false)) = speakers.state() else { return };
        let Some(set) = lowered_from(was) else { return };
        let held = Held { was, set };
        // Without the note a crash would leave them down: better left as they are.
        if !note.write(held) {
            tracing::info!("can't note the volume, so this PC's speakers stay as they are for the call");
            return;
        }
        if speakers.set_volume(set) {
            self.held = Some(held);
            tracing::info!(was, set, "this PC's speakers lowered for a call");
        } else {
            note.remove();
        }
    }

    fn restore(&mut self, speakers: &impl Speakers, note: &impl Note) {
        if let Some(held) = self.held.take() {
            tracing::info!("this PC's speakers back as they were before the call");
            put_back(speakers, note, held);
        }
    }

    fn close(&mut self, speakers: &impl Speakers, note: &impl Note) {
        self.restore(speakers, note);
        self.closed = true;
    }

    fn recover(&mut self, speakers: &impl Speakers, note: &impl Note) {
        if self.held.is_some() {
            return;
        }
        if let Some(held) = note.read() {
            tracing::info!("putting back this PC's speakers, lowered for a call before NectarLink stopped");
            put_back(speakers, note, held);
        }
    }
}

/// Puts the speakers back to `held.was`, unless someone moved them since, and
/// removes the note. With no speakers to ask, or ones that won't change, the
/// note stays for the next start to try again.
fn put_back(speakers: &impl Speakers, note: &impl Note, held: Held) {
    match speakers.state() {
        Some((level, _)) if still_at(level, held.set) => {
            if speakers.set_volume(held.was) {
                note.remove();
            }
        }
        Some(_) => note.remove(),
        None => {}
    }
}

/// The real speakers.
struct Live;

impl Speakers for Live {
    fn state(&self) -> Option<(u8, bool)> {
        crate::platform::audio::speaker_state()
    }

    fn set_volume(&self, level: u8) -> bool {
        match crate::platform::audio::set_speaker_volume(level) {
            Ok(()) => true,
            Err(e) => {
                tracing::debug!(error = %e, level, "can't set this PC's volume");
                false
            }
        }
    }
}

/// The note in the data folder.
struct NoteFile;

impl NoteFile {
    fn path() -> Option<PathBuf> {
        crate::core_host::try_host().map(|host| host.data_dir.join("speakers-lowered-for-call"))
    }
}

impl Note for NoteFile {
    fn read(&self) -> Option<Held> {
        let path = Self::path()?;
        let text = std::fs::read_to_string(&path).ok()?;
        let held = Held::parse(&text);
        if held.is_none() {
            // Not ours to make sense of: it can't put anything back.
            let _ = std::fs::remove_file(path);
        }
        held
    }

    fn write(&self, held: Held) -> bool {
        Self::path().is_some_and(|path| std::fs::write(path, held.to_text()).is_ok())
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

    /// Stand-in speakers: their level and mute (`None`: none there), and
    /// whether setting them works.
    struct Fake {
        state: Cell<Option<(u8, bool)>>,
        works: Cell<bool>,
    }

    impl Fake {
        fn at(level: u8) -> Fake {
            Fake { state: Cell::new(Some((level, false))), works: Cell::new(true) }
        }

        fn level(&self) -> Option<u8> {
            self.state.get().map(|(level, _)| level)
        }
    }

    impl Speakers for Fake {
        fn state(&self) -> Option<(u8, bool)> {
            self.state.get()
        }

        fn set_volume(&self, level: u8) -> bool {
            match self.state.get() {
                Some((_, muted)) if self.works.get() => {
                    self.state.set(Some((level, muted)));
                    true
                }
                _ => false,
            }
        }
    }

    struct Paper {
        held: Cell<Option<Held>>,
        writable: Cell<bool>,
    }

    impl Paper {
        fn new() -> Paper {
            Paper { held: Cell::new(None), writable: Cell::new(true) }
        }
    }

    impl Note for Paper {
        fn read(&self) -> Option<Held> {
            self.held.get()
        }

        fn write(&self, held: Held) -> bool {
            if self.writable.get() {
                self.held.set(Some(held));
            }
            self.writable.get()
        }

        fn remove(&self) {
            self.held.set(None);
        }
    }

    #[test]
    fn lowered_for_a_call_and_back_exactly_afterwards() {
        let (speakers, note, mut keeper) = (Fake::at(60), Paper::new(), Keeper::new());
        keeper.lower(&speakers, &note);
        assert_eq!(speakers.level(), Some(15));
        assert_eq!(note.read(), Some(Held { was: 60, set: 15 }), "noted before lowering, for a crash");
        assert!(keeper.held.is_some());
        keeper.restore(&speakers, &note);
        assert_eq!(speakers.level(), Some(60));
        assert_eq!(note.read(), None);
        assert!(keeper.held.is_none());
    }

    #[test]
    fn a_quarter_of_the_level_and_never_up() {
        assert_eq!(lowered_from(100), Some(25));
        assert_eq!(lowered_from(37), Some(9));
        assert_eq!(lowered_from(4), Some(1));
        assert_eq!(lowered_from(1), Some(0));
        assert_eq!(lowered_from(0), None, "silent already");
    }

    #[test]
    fn muted_or_silent_speakers_are_left_alone() {
        let (speakers, note, mut keeper) = (Fake::at(50), Paper::new(), Keeper::new());
        speakers.state.set(Some((50, true)));
        keeper.lower(&speakers, &note);
        assert_eq!(speakers.level(), Some(50));
        assert_eq!(note.read(), None);
        let silent = Fake::at(0);
        keeper.lower(&silent, &note);
        assert_eq!(note.read(), None);
        assert!(keeper.held.is_none());
    }

    #[test]
    fn a_level_the_user_changed_meanwhile_is_kept() {
        let (speakers, note, mut keeper) = (Fake::at(80), Paper::new(), Keeper::new());
        keeper.lower(&speakers, &note);
        speakers.state.set(Some((45, false)));
        keeper.restore(&speakers, &note);
        assert_eq!(speakers.level(), Some(45));
        assert_eq!(note.read(), None);
    }

    #[test]
    fn a_level_read_back_one_off_still_counts_as_ours() {
        let (speakers, note, mut keeper) = (Fake::at(50), Paper::new(), Keeper::new());
        keeper.lower(&speakers, &note);
        assert_eq!(speakers.level(), Some(13));
        speakers.state.set(Some((12, false)));
        keeper.restore(&speakers, &note);
        assert_eq!(speakers.level(), Some(50));
    }

    #[test]
    fn lowering_again_changes_nothing_and_restoring_twice_is_harmless() {
        let (speakers, note, mut keeper) = (Fake::at(40), Paper::new(), Keeper::new());
        keeper.lower(&speakers, &note);
        keeper.lower(&speakers, &note);
        assert_eq!(speakers.level(), Some(10), "not a quarter of a quarter");
        keeper.restore(&speakers, &note);
        keeper.restore(&speakers, &note);
        assert_eq!(speakers.level(), Some(40));
        // The next call lowers them again.
        keeper.lower(&speakers, &note);
        assert_eq!(speakers.level(), Some(10));
    }

    #[test]
    fn without_the_note_the_speakers_stay_as_they_are() {
        let (speakers, note, mut keeper) = (Fake::at(70), Paper::new(), Keeper::new());
        note.writable.set(false);
        keeper.lower(&speakers, &note);
        assert_eq!(speakers.level(), Some(70));
        assert!(keeper.held.is_none());
    }

    #[test]
    fn a_change_that_fails_leaves_no_note() {
        let (speakers, note, mut keeper) = (Fake::at(70), Paper::new(), Keeper::new());
        speakers.works.set(false);
        keeper.lower(&speakers, &note);
        assert_eq!(speakers.level(), Some(70));
        assert_eq!(note.read(), None);
        assert!(keeper.held.is_none());
    }

    #[test]
    fn a_crash_while_lowered_is_put_right_at_the_next_start() {
        let (speakers, note) = (Fake::at(90), Paper::new());
        Keeper::new().lower(&speakers, &note);
        assert_eq!(speakers.level(), Some(23));
        // The keeper is gone without a restore, as in a crash.
        let mut next_start = Keeper::new();
        next_start.recover(&speakers, &note);
        assert_eq!(speakers.level(), Some(90));
        assert_eq!(note.read(), None);
    }

    #[test]
    fn a_failed_put_back_keeps_the_note_for_the_next_start() {
        let (speakers, note, mut keeper) = (Fake::at(60), Paper::new(), Keeper::new());
        keeper.lower(&speakers, &note);
        speakers.works.set(false);
        keeper.restore(&speakers, &note);
        assert!(note.read().is_some());
        // The speakers went away meanwhile: the note stays too.
        let mut next_start = Keeper::new();
        speakers.state.set(None);
        next_start.recover(&speakers, &note);
        assert!(note.read().is_some());
        // Back, and they work.
        speakers.state.set(Some((15, false)));
        speakers.works.set(true);
        next_start.recover(&speakers, &note);
        assert_eq!(speakers.level(), Some(60));
        assert_eq!(note.read(), None);
    }

    #[test]
    fn closing_puts_them_back_and_lowers_nothing_after() {
        let (speakers, note, mut keeper) = (Fake::at(60), Paper::new(), Keeper::new());
        keeper.lower(&speakers, &note);
        keeper.close(&speakers, &note);
        assert_eq!(speakers.level(), Some(60));
        keeper.lower(&speakers, &note);
        assert_eq!(speakers.level(), Some(60));
    }

    #[test]
    fn recovering_never_undoes_a_call_going_on() {
        let (speakers, note, mut keeper) = (Fake::at(60), Paper::new(), Keeper::new());
        keeper.lower(&speakers, &note);
        keeper.recover(&speakers, &note);
        assert_eq!(speakers.level(), Some(15));
        assert!(note.read().is_some());
    }

    #[test]
    fn the_note_says_where_they_were_and_where_they_went() {
        let held = Held { was: 72, set: 18 };
        assert_eq!(Held::parse(&held.to_text()), Some(held));
        assert_eq!(Held::parse("72 18\n"), Some(held));
        assert_eq!(Held::parse(""), None);
        assert_eq!(Held::parse("72"), None);
        assert_eq!(Held::parse("72 18 4"), None);
        assert_eq!(Held::parse("300 18"), None);
        assert_eq!(Held::parse("loud quiet"), None);
    }
}
