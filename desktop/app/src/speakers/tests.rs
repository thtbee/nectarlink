// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use std::cell::{Cell, RefCell};

use super::*;

/// An output's name, and its level and mute (`None`: unplugged).
type Output = (&'static str, Option<(u8, bool)>);

/// Stand-in outputs.
struct Fake {
    devices: RefCell<Vec<Output>>,
    default: Cell<Option<&'static str>>,
    works: Cell<bool>,
}

impl Fake {
    fn new(devices: &[(&'static str, u8, bool)]) -> Fake {
        Fake {
            devices: RefCell::new(
                devices.iter().map(|(id, level, muted)| (*id, Some((*level, *muted)))).collect(),
            ),
            default: Cell::new(devices.first().map(|(id, ..)| *id)),
            works: Cell::new(true),
        }
    }

    /// The laptop's own speakers, on at `level`.
    fn at(level: u8) -> Fake {
        Fake::new(&[("laptop", level, false)])
    }

    fn put(&self, id: &str, state: Option<(u8, bool)>) {
        for device in self.devices.borrow_mut().iter_mut().filter(|(known, _)| *known == id) {
            device.1 = state;
        }
    }

    fn laptop(&self) -> (u8, bool) {
        self.state("laptop").expect("the laptop's speakers are always there")
    }
}

impl Speakers for Fake {
    fn default_id(&self) -> Option<String> {
        self.default.get().map(str::to_owned)
    }

    fn state(&self, id: &str) -> Option<(u8, bool)> {
        self.devices.borrow().iter().find(|(known, _)| *known == id).and_then(|(_, state)| *state)
    }

    fn set_volume(&self, id: &str, level: u8) -> bool {
        match self.state(id) {
            Some((_, muted)) if self.works.get() => {
                self.put(id, Some((level, muted)));
                true
            }
            _ => false,
        }
    }

    fn set_muted(&self, id: &str, muted: bool) -> bool {
        match self.state(id) {
            Some((level, _)) if self.works.get() => {
                self.put(id, Some((level, muted)));
                true
            }
            _ => false,
        }
    }
}

#[derive(Default)]
struct Paper {
    says: RefCell<Vec<Changed>>,
    full: Cell<bool>,
}

impl Paper {
    fn blank(&self) -> bool {
        self.says.borrow().is_empty()
    }
}

impl Note for Paper {
    fn read(&self) -> Vec<Changed> {
        self.says.borrow().clone()
    }

    fn write(&self, changed: &[Changed]) -> bool {
        if self.full.get() {
            return false;
        }
        *self.says.borrow_mut() = changed.to_vec();
        true
    }
}

fn start(speakers: Fake) -> (Fake, Paper, Keeper) {
    (speakers, Paper::default(), Keeper::new())
}

#[test]
fn muted_while_a_phone_plays_and_back_afterwards() {
    let (speakers, note, mut keeper) = start(Fake::at(50));
    keeper.quiet(&speakers, &note);
    assert_eq!(speakers.laptop(), (50, true));
    assert!(!note.blank(), "noted, for a crash");
    keeper.give_back(&speakers, &note);
    assert_eq!(speakers.laptop(), (50, false));
    assert!(note.blank());
}

#[test]
fn speakers_the_user_muted_stay_muted() {
    let (speakers, note, mut keeper) = start(Fake::new(&[("laptop", 50, true)]));
    keeper.quiet(&speakers, &note);
    assert!(note.blank(), "nothing to undo");
    // On again meanwhile, and something else changes: theirs.
    speakers.put("laptop", Some((50, false)));
    keeper.devices_changed(&speakers, &note);
    assert_eq!(speakers.laptop(), (50, false));
    speakers.put("laptop", Some((50, true)));
    keeper.give_back(&speakers, &note);
    assert_eq!(speakers.laptop(), (50, true), "never unmuted by this");
}

#[test]
fn speakers_the_user_unmuted_meanwhile_stay_on() {
    let (speakers, note, mut keeper) = start(Fake::at(50));
    keeper.quiet(&speakers, &note);
    speakers.put("laptop", Some((50, false)));
    // A new capture for the same phone must not mute them again.
    keeper.quiet(&speakers, &note);
    keeper.devices_changed(&speakers, &note);
    assert_eq!(speakers.laptop(), (50, false));
    keeper.give_back(&speakers, &note);
    keeper.give_back(&speakers, &note);
    assert_eq!(speakers.laptop(), (50, false));
    assert!(note.blank());
    // The next time a phone plays, they're muted again.
    keeper.quiet(&speakers, &note);
    assert_eq!(speakers.laptop(), (50, true));
}

#[test]
fn lowered_for_a_call_and_back_exactly_afterwards() {
    let (speakers, note, mut keeper) = start(Fake::at(60));
    keeper.lower(&speakers, &note);
    keeper.lower(&speakers, &note);
    assert_eq!(speakers.laptop(), (15, false), "not a quarter of a quarter");
    assert_eq!(note.read()[0].volume, Some(Was { was: 60, set: 15 }));
    // Read back one off after rounding: still ours.
    speakers.put("laptop", Some((14, false)));
    keeper.raise(&speakers, &note);
    keeper.raise(&speakers, &note);
    assert_eq!(speakers.laptop(), (60, false));
    assert!(note.blank());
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
fn a_call_leaves_muted_silent_or_missing_speakers_alone() {
    for speakers in [Fake::new(&[("laptop", 50, true)]), Fake::at(0), Fake::new(&[])] {
        let (speakers, note, mut keeper) = start(speakers);
        let before = speakers.state("laptop");
        keeper.lower(&speakers, &note);
        assert_eq!(keeper.call, Hold::Off);
        assert_eq!(speakers.state("laptop"), before);
        assert!(note.blank());
    }
}

#[test]
fn a_level_the_user_changed_during_a_call_is_kept() {
    let (speakers, note, mut keeper) = start(Fake::at(80));
    keeper.lower(&speakers, &note);
    speakers.put("laptop", Some((45, false)));
    keeper.raise(&speakers, &note);
    assert_eq!(speakers.laptop(), (45, false));
    assert!(note.blank());
}

#[test]
fn plugging_headphones_in_puts_the_speakers_back() {
    let (speakers, note, mut keeper) = start(Fake::new(&[("laptop", 60, false), ("headphones", 40, false)]));
    keeper.quiet(&speakers, &note);
    keeper.lower(&speakers, &note);
    assert_eq!(speakers.laptop(), (15, true));
    speakers.default.set(Some("headphones"));
    keeper.devices_changed(&speakers, &note);
    assert_eq!(speakers.laptop(), (60, false), "back as they were");
    assert_eq!(speakers.state("headphones"), Some((10, true)), "heard there now, so treated the same");
    keeper.give_back(&speakers, &note);
    keeper.raise(&speakers, &note);
    assert_eq!(speakers.state("headphones"), Some((40, false)));
    assert_eq!(speakers.laptop(), (60, false));
    assert!(note.blank());
}

#[test]
fn a_device_that_is_away_is_put_back_when_it_returns() {
    let (speakers, note, mut keeper) = start(Fake::new(&[("headset", 70, false), ("laptop", 50, false)]));
    keeper.quiet(&speakers, &note);
    // Switched off while muted.
    speakers.put("headset", None);
    speakers.default.set(Some("laptop"));
    keeper.devices_changed(&speakers, &note);
    keeper.give_back(&speakers, &note);
    assert_eq!(speakers.laptop(), (50, false));
    assert_eq!(note.read().len(), 1, "the headset is still muted");
    // Windows remembers the mute; back on, even as the default again.
    speakers.put("headset", Some((70, true)));
    speakers.default.set(Some("headset"));
    keeper.devices_changed(&speakers, &note);
    assert_eq!(speakers.state("headset"), Some((70, false)));
    assert!(note.blank());
}

#[test]
fn a_ring_is_heard_on_a_muted_pc_and_everything_goes_back() {
    let (speakers, note, mut keeper) = start(Fake::new(&[("laptop", 5, true)]));
    keeper.loud(&speakers, &note);
    assert_eq!(speakers.laptop(), (LOUD, false));
    assert!(!note.blank());
    keeper.loud_over(&speakers, &note);
    assert_eq!(speakers.laptop(), (5, true));
    assert!(note.blank());
    // Loud already: not turned down.
    speakers.put("laptop", Some((90, false)));
    keeper.loud(&speakers, &note);
    assert_eq!(speakers.laptop(), (90, false));
    keeper.loud_over(&speakers, &note);
    assert_eq!(speakers.laptop(), (90, false));
}

#[test]
fn a_ring_during_a_call_and_a_phones_sound_ends_in_any_order() {
    for ring_ends_first in [true, false] {
        let (speakers, note, mut keeper) = start(Fake::at(40));
        keeper.quiet(&speakers, &note);
        keeper.lower(&speakers, &note);
        assert_eq!(speakers.laptop(), (10, true));
        keeper.loud(&speakers, &note);
        assert_eq!(speakers.laptop(), (LOUD, false));
        if ring_ends_first {
            keeper.loud_over(&speakers, &note);
            assert_eq!(speakers.laptop(), (10, true), "quiet for the call and the phone again");
        }
        keeper.give_back(&speakers, &note);
        keeper.raise(&speakers, &note);
        keeper.loud_over(&speakers, &note);
        assert_eq!(speakers.laptop(), (40, false), "ring ends first: {ring_ends_first}");
        assert!(note.blank());
    }
}

#[test]
fn a_ring_the_user_turned_down_stays_down() {
    let (speakers, note, mut keeper) = start(Fake::at(20));
    keeper.loud(&speakers, &note);
    speakers.put("laptop", Some((30, false)));
    keeper.devices_changed(&speakers, &note);
    assert_eq!(speakers.laptop(), (30, false));
    keeper.loud_over(&speakers, &note);
    assert_eq!(speakers.laptop(), (30, false));
    assert!(note.blank());
}

#[test]
fn without_the_note_the_speakers_stay_as_they_are() {
    let (speakers, note, mut keeper) = start(Fake::at(70));
    note.full.set(true);
    keeper.lower(&speakers, &note);
    keeper.quiet(&speakers, &note);
    keeper.loud(&speakers, &note);
    assert_eq!(speakers.laptop(), (70, false));
    assert_eq!(keeper.call, Hold::Off);
    keeper.close(&speakers, &note);
    assert_eq!(speakers.laptop(), (70, false));
}

#[test]
fn a_change_that_fails_leaves_no_note() {
    let (speakers, note, mut keeper) = start(Fake::at(70));
    speakers.works.set(false);
    keeper.lower(&speakers, &note);
    keeper.quiet(&speakers, &note);
    assert_eq!(speakers.laptop(), (70, false));
    assert!(note.blank());
    speakers.works.set(true);
    keeper.give_back(&speakers, &note);
    assert_eq!(speakers.laptop(), (70, false));
}

#[test]
fn a_crash_is_put_right_at_the_next_start() {
    let (speakers, note, mut keeper) = start(Fake::at(90));
    keeper.quiet(&speakers, &note);
    keeper.lower(&speakers, &note);
    assert_eq!(speakers.laptop(), (23, true));
    // The keeper is gone without putting anything back, as in a crash.
    let mut next_start = Keeper::new();
    // The first try fails: the note stays for another.
    speakers.works.set(false);
    next_start.recover(None, &speakers, &note);
    assert!(!note.blank());
    speakers.works.set(true);
    Keeper::new().recover(None, &speakers, &note);
    assert_eq!(speakers.laptop(), (90, false));
    assert!(note.blank());
}

#[test]
fn a_crash_and_then_other_speakers_still_puts_the_right_ones_back() {
    let (speakers, note, mut keeper) = start(Fake::new(&[("laptop", 60, false), ("headphones", 15, true)]));
    keeper.lower(&speakers, &note);
    speakers.default.set(Some("headphones"));
    Keeper::new().recover(None, &speakers, &note);
    assert_eq!(speakers.laptop(), (60, false));
    assert_eq!(speakers.state("headphones"), Some((15, true)), "never touched");
    assert!(note.blank());
}

#[test]
fn the_next_start_leaves_speakers_changed_since_alone() {
    let (speakers, note, mut keeper) = start(Fake::at(60));
    keeper.lower(&speakers, &note);
    speakers.put("laptop", Some((33, true)));
    Keeper::new().recover(None, &speakers, &note);
    assert_eq!(speakers.laptop(), (33, true));
    assert!(note.blank());
}

#[test]
fn closing_puts_everything_back_and_changes_nothing_after() {
    let (speakers, note, mut keeper) = start(Fake::at(60));
    keeper.quiet(&speakers, &note);
    keeper.lower(&speakers, &note);
    keeper.loud(&speakers, &note);
    keeper.close(&speakers, &note);
    assert_eq!(speakers.laptop(), (60, false));
    assert!(note.blank());
    keeper.quiet(&speakers, &note);
    keeper.lower(&speakers, &note);
    keeper.loud(&speakers, &note);
    assert_eq!(speakers.laptop(), (60, false));
}

#[test]
fn notes_of_earlier_versions_are_read_once() {
    let dir = tempfile::tempdir().unwrap();
    assert!(!has_old_notes(dir.path()), "so nobody asks for the default output");
    assert_eq!(old_notes(dir.path(), "laptop".into()), None);
    std::fs::write(dir.path().join("speakers-muted-for-phone"), b"").unwrap();
    assert!(has_old_notes(dir.path()));
    std::fs::write(dir.path().join("speakers-lowered-for-call"), "72 18").unwrap();
    let old = old_notes(dir.path(), "laptop".into()).unwrap();
    assert_eq!(old.volume, Some(Was { was: 72, set: 18 }));
    assert_eq!(old.muted, Some(Was { was: false, set: true }));
    assert_eq!(old_notes(dir.path(), "laptop".into()), None);

    let speakers = Fake::new(&[("laptop", 18, true)]);
    let note = Paper::default();
    Keeper::new().recover(Some(old), &speakers, &note);
    assert_eq!(speakers.laptop(), (72, false));
    assert!(note.blank());
    // One that makes no sense can't put anything back.
    std::fs::write(dir.path().join("speakers-lowered-for-call"), "300 18").unwrap();
    assert_eq!(old_notes(dir.path(), "laptop".into()), None);
}

#[test]
fn a_phones_sound_is_heard_here_while_another_plays_this_pcs() {
    let (speakers, note, mut keeper) = start(Fake::at(50));
    keeper.quiet(&speakers, &note);
    assert!(keeper.muted_for_phone());
    keeper.set_audible(true, &speakers, &note);
    assert_eq!(speakers.laptop(), (50, false));
    assert!(!keeper.muted_for_phone());
    assert!(note.blank());
    keeper.set_audible(false, &speakers, &note);
    assert_eq!(speakers.laptop(), (50, true));
    // Turned on by the user: a phone's sound coming and going changes nothing.
    speakers.put("laptop", Some((50, false)));
    for audible in [true, false] {
        keeper.set_audible(audible, &speakers, &note);
        assert_eq!(speakers.laptop(), (50, false));
    }
    assert!(!keeper.muted_for_phone());
    keeper.give_back(&speakers, &note);
    assert_eq!(speakers.laptop(), (50, false));
}

#[test]
fn a_mute_that_failed_is_tried_again() {
    let (speakers, note, mut keeper) = start(Fake::at(70));
    speakers.works.set(false);
    keeper.quiet(&speakers, &note);
    assert_eq!(speakers.laptop(), (70, false));
    assert!(!keeper.muted_for_phone());
    speakers.works.set(true);
    keeper.quiet(&speakers, &note);
    assert_eq!(speakers.laptop(), (70, true));
    // One that worked and was undone isn't.
    speakers.put("laptop", Some((70, false)));
    keeper.quiet(&speakers, &note);
    assert_eq!(speakers.laptop(), (70, false));
}

#[test]
fn speakers_the_user_muted_arent_muted_for_a_phone() {
    let (speakers, note, mut keeper) = start(Fake::new(&[("laptop", 50, true)]));
    keeper.quiet(&speakers, &note);
    assert!(!keeper.muted_for_phone(), "the volume buttons turn them on as always");
}
