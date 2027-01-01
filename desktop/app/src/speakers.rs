// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! What NectarLink does to this PC's speakers for a while, and putting them
//! back: muted while a phone plays this PC's sound (`pc_mute`), lowered
//! during a call (`call_volume`), and turned up while a phone looks for this
//! PC (`ring_sound`). The three can overlap, so one place knows where each
//! output device was before any of it, and where it should be now.
//!
//! It's kept by device: when headphones are plugged in meanwhile, the
//! speakers go back as they were and the headphones are treated instead.
//! While a device isn't as it was, a note in the data folder says so; a crash
//! leaves the note there, and the next start puts the device back. One that's
//! unplugged is put back when it's there again.
//!
//! Whoever changes the volume or mute meanwhile keeps their own: it isn't
//! changed again for the same reason, and isn't put back.

use std::{
    path::{Path, PathBuf},
    sync::{
        Mutex, MutexGuard,
        atomic::{AtomicU64, Ordering},
    },
};

use serde::{Deserialize, Serialize};

/// How far the speakers go down for a call: to this share of their level, in percent.
const LOWERED_TO_PERCENT: u16 = 25;
/// The least a ring from a phone is played at, in percent.
const LOUD: u8 = 60;

/// Mutes the speakers until [`give_back`], if they aren't muted already.
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub(crate) fn quiet() {
    keeper().quiet(&Live, &NoteFile);
}

/// While `audible`, NectarLink plays a phone's sound here: [`quiet`] lets the
/// speakers be heard, and mutes them again afterwards.
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub(crate) fn set_audible(audible: bool) {
    keeper().set_audible(audible, &Live, &NoteFile);
}

/// Whether the speakers are muted now because a phone plays their sound.
pub(crate) fn muted_for_phone() -> bool {
    keeper().muted_for_phone()
}

/// Whether this PC rings for a phone that looks for it.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) fn ringing() -> bool {
    keeper().loud != Hold::Off
}

/// The sound isn't on a phone any more: undoes [`quiet`].
pub(crate) fn give_back() {
    keeper().give_back(&Live, &NoteFile);
}

/// Lowers the speakers until [`raise`], if they're on.
pub(crate) fn lower() {
    keeper().lower(&Live, &NoteFile);
}

/// Undoes [`lower`].
pub(crate) fn raise() {
    keeper().raise(&Live, &NoteFile);
}

/// Whether the speakers are down for a call now.
pub(crate) fn lowered() -> bool {
    keeper().call != Hold::Off
}

/// Turns the speakers on and up until [`loud_over`], so a ring is heard.
pub(crate) fn loud() {
    keeper().loud(&Live, &NoteFile);
}

/// Undoes [`loud`].
pub(crate) fn loud_over() {
    keeper().loud_over(&Live, &NoteFile);
}

/// Counts [`devices_changed`].
static CHANGES: AtomicU64 = AtomicU64::new(0);

/// How often this PC's output devices may have changed so far.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) fn changes() -> u64 {
    CHANGES.load(Ordering::Acquire)
}

/// This PC's output devices or the default one changed. Costs nothing while
/// nothing is held or left to put back. Not on a Mac, where what's held goes by the
/// default output, whichever it is.
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub(crate) fn devices_changed() {
    CHANGES.fetch_add(1, Ordering::AcqRel);
    keeper().devices_changed(&Live, &NoteFile);
}

/// NectarLink is quitting: everything goes back, and nothing changes the
/// speakers after this.
pub(crate) fn close() {
    keeper().close(&Live, &NoteFile);
}

/// At start: puts back what a crash left changed.
pub(crate) fn recover() {
    // Windows' sound service is asked only if there's something to put back:
    // the start waits for its answer (#1923).
    let old = data_dir()
        .filter(|dir| has_old_notes(dir))
        .and_then(|dir| Live.default_id().and_then(|device| old_notes(&dir, device)));
    keeper().recover(old, &Live, &NoteFile);
}

static KEEPER: Mutex<Keeper> = Mutex::new(Keeper::new());

fn keeper() -> MutexGuard<'static, Keeper> {
    KEEPER.lock().unwrap_or_else(|e| e.into_inner())
}

/// This PC's output devices.
trait Speakers {
    /// The ID of the default one; `None` when there is none.
    fn default_id(&self) -> Option<String>;
    /// A device's `(volume 0..=100, muted)`; `None` while it isn't there.
    fn state(&self, id: &str) -> Option<(u8, bool)>;
    /// Sets a device's volume; true if that worked.
    fn set_volume(&self, id: &str, level: u8) -> bool;
    /// Mutes or unmutes a device; true if that worked.
    fn set_muted(&self, id: &str, muted: bool) -> bool;
}

/// The devices that aren't as they were, on disk so a crash can't lose them.
trait Note {
    fn read(&self) -> Vec<Changed>;
    /// Replaces the note (none left removes it). True if it's on disk now.
    fn write(&self, changed: &[Changed]) -> bool;
}

/// Where something was, and where this put it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
struct Was<T> {
    was: T,
    set: T,
}

impl<T: PartialEq> Was<T> {
    fn differs(&self) -> bool {
        self.was != self.set
    }
}

/// One output device this looks after.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Changed {
    device: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    volume: Option<Was<u8>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    muted: Option<Was<bool>>,
}

impl Changed {
    /// Whether there's anything to put back.
    fn differs(&self) -> bool {
        self.volume.is_some_and(|v| v.differs()) || self.muted.is_some_and(|m| m.differs())
    }

    /// Whether this changes something `old` didn't, which has to be noted first.
    fn goes_beyond(&self, old: &Changed) -> bool {
        self.volume.is_some_and(|v| v.differs() && self.volume != old.volume)
            || self.muted.is_some_and(|m| m.differs() && self.muted != old.muted)
    }
}

/// One reason to change the speakers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Hold {
    Off,
    On,
    /// Still going on, but someone set the speakers themselves since: theirs stays.
    Spent,
}

impl Hold {
    fn spend(&mut self) {
        if *self == Hold::On {
            *self = Hold::Spent;
        }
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

/// The bookkeeping.
struct Keeper {
    /// A phone plays this PC's sound.
    quiet: Hold,
    /// NectarLink plays a phone's sound here meanwhile, which has to be heard.
    audible: bool,
    /// What `quiet` wants couldn't be done: worth another try.
    missed: bool,
    /// A call rings or goes on.
    call: Hold,
    /// A phone looks for this PC.
    loud: Hold,
    /// The device the holds apply to.
    on: Option<String>,
    changed: Vec<Changed>,
    /// What the note on disk says.
    noted: Vec<Changed>,
    closed: bool,
}

impl Keeper {
    const fn new() -> Keeper {
        Keeper {
            quiet: Hold::Off,
            audible: false,
            missed: false,
            call: Hold::Off,
            loud: Hold::Off,
            on: None,
            changed: Vec::new(),
            noted: Vec::new(),
            closed: false,
        }
    }

    fn quiet(&mut self, speakers: &impl Speakers, note: &impl Note) {
        // Asked for again: only a mute that failed is tried once more.
        let again = self.quiet == Hold::On && self.missed;
        if (self.quiet != Hold::Off && !again) || self.closed {
            return;
        }
        self.notice(speakers);
        self.quiet = Hold::On;
        if self.settle(speakers, note) {
            if !self.audible {
                tracing::info!("this PC's speakers muted while a phone plays its sound");
            }
        } else if !again {
            tracing::info!("can't mute this PC's speakers while a phone plays its sound");
        }
    }

    fn set_audible(&mut self, audible: bool, speakers: &impl Speakers, note: &impl Note) {
        if self.audible == audible || self.closed {
            return;
        }
        if self.quiet != Hold::Off {
            self.notice(speakers);
        }
        self.audible = audible;
        if self.quiet == Hold::On {
            tracing::info!(audible, "a phone's sound on this PC changes whether its speakers are heard");
            self.settle(speakers, note);
        }
    }

    fn muted_for_phone(&self) -> bool {
        self.quiet == Hold::On
            && self
                .changed
                .iter()
                .any(|c| Some(&c.device) == self.on.as_ref() && c.muted.is_some_and(|m| m.set && m.differs()))
    }

    fn give_back(&mut self, speakers: &impl Speakers, note: &impl Note) {
        if self.quiet != Hold::Off {
            self.notice(speakers);
            self.quiet = Hold::Off;
            self.settle(speakers, note);
        }
    }

    fn lower(&mut self, speakers: &impl Speakers, note: &impl Note) {
        if self.call != Hold::Off || self.closed {
            return;
        }
        self.notice(speakers);
        // Muted by the user, silent or no speakers: nothing to lower, or undo.
        let Some(id) = speakers.default_id() else { return };
        let Some((volume, muted)) = speakers.state(&id) else { return };
        let known = self.changed.iter().find(|c| c.device == id);
        let volume = known.and_then(|c| c.volume).map_or(volume, |v| v.was);
        let muted = known.and_then(|c| c.muted).map_or(muted, |m| m.was);
        if muted || lowered_from(volume).is_none() {
            return;
        }
        self.call = Hold::On;
        if self.settle(speakers, note) {
            tracing::info!("this PC's speakers lowered for a call");
        } else {
            self.call = Hold::Off;
            tracing::info!("this PC's speakers stay as they are for the call");
        }
    }

    fn raise(&mut self, speakers: &impl Speakers, note: &impl Note) {
        if self.call != Hold::Off {
            self.notice(speakers);
            self.call = Hold::Off;
            self.settle(speakers, note);
        }
    }

    fn loud(&mut self, speakers: &impl Speakers, note: &impl Note) {
        if self.closed {
            return;
        }
        // Asked for again: heard again, whatever was set since the last time.
        self.notice(speakers);
        self.loud = Hold::On;
        if !self.settle(speakers, note) {
            tracing::info!("can't turn this PC's speakers up for the ring");
        }
    }

    fn loud_over(&mut self, speakers: &impl Speakers, note: &impl Note) {
        if self.loud != Hold::Off {
            self.notice(speakers);
            self.loud = Hold::Off;
            self.settle(speakers, note);
        }
    }

    #[cfg_attr(target_os = "macos", allow(dead_code))]
    fn devices_changed(&mut self, speakers: &impl Speakers, note: &impl Note) {
        if self.closed || (self.changed.is_empty() && !self.holding()) {
            return;
        }
        self.notice(speakers);
        self.settle(speakers, note);
    }

    fn close(&mut self, speakers: &impl Speakers, note: &impl Note) {
        if !self.changed.is_empty() || self.holding() {
            self.notice(speakers);
            (self.quiet, self.call, self.loud) = (Hold::Off, Hold::Off, Hold::Off);
            self.settle(speakers, note);
        }
        self.closed = true;
    }

    /// `old` is what an earlier version's notes say.
    fn recover(&mut self, old: Option<Changed>, speakers: &impl Speakers, note: &impl Note) {
        self.noted = note.read();
        let mut found = false;
        for c in self.noted.iter().cloned().chain(old) {
            // One that's looked after already is newer than the note.
            if c.differs() && !self.changed.iter().any(|known| known.device == c.device) {
                self.changed.push(c);
                found = true;
            }
        }
        if found {
            tracing::info!("putting back this PC's speakers, changed before NectarLink stopped");
            self.settle(speakers, note);
        }
    }

    fn holding(&self) -> bool {
        [self.quiet, self.call, self.loud].iter().any(|h| *h != Hold::Off)
    }

    /// Sees what someone else changed on the device in use since the last
    /// time: that's theirs now, and what's held doesn't change it again.
    fn notice(&mut self, speakers: &impl Speakers) {
        let Some(on) = self.on.as_deref() else { return };
        let Some(c) = self.changed.iter_mut().find(|c| c.device == on) else { return };
        let Some((volume, muted)) = speakers.state(on) else { return };
        if c.volume.is_some_and(|v| !still_at(volume, v.set)) {
            c.volume = None;
            self.call.spend();
            self.loud.spend();
        }
        if c.muted.is_some_and(|m| m.set != muted) {
            c.muted = None;
            if self.quiet == Hold::On {
                tracing::info!(
                    muted,
                    "someone else changed the speakers' mute while a phone plays their sound; it stays"
                );
            }
            self.quiet.spend();
            self.loud.spend();
        }
    }

    /// Puts every other device back, and the default one where what's held
    /// now wants it. False when the default one couldn't be changed.
    fn settle(&mut self, speakers: &impl Speakers, note: &impl Note) -> bool {
        let default = speakers.default_id();
        self.changed.retain_mut(|c| Some(&c.device) == default.as_ref() || !put_back(speakers, c));
        self.on.clone_from(&default);
        let done = default.is_some_and(|id| self.settle_default(&id, speakers, note));
        self.missed = !done;
        self.write(note);
        done
    }

    fn settle_default(&mut self, id: &str, speakers: &impl Speakers, note: &impl Note) -> bool {
        let Some((volume, muted)) = speakers.state(id) else { return false };
        let at = self.changed.iter().position(|c| c.device == id).unwrap_or_else(|| {
            self.changed.push(Changed { device: id.to_owned(), volume: None, muted: None });
            self.changed.len() - 1
        });
        let old = self.changed[at].clone();
        let was_volume = old.volume.filter(|v| still_at(volume, v.set)).map_or(volume, |v| v.was);
        let was_muted = old.muted.filter(|m| m.set == muted).map_or(muted, |m| m.was);
        let want_muted = match (self.loud, self.quiet) {
            (Hold::On, _) => false,
            (_, Hold::On) if !self.audible => true,
            _ => was_muted,
        };
        let want_volume = if self.loud == Hold::On {
            was_volume.max(LOUD)
        } else if self.call == Hold::On && !was_muted {
            lowered_from(was_volume).unwrap_or(was_volume)
        } else {
            was_volume
        };
        let new = Changed {
            device: id.to_owned(),
            volume: Some(Was { was: was_volume, set: want_volume }),
            muted: Some(Was { was: was_muted, set: want_muted }),
        };
        let beyond = new.goes_beyond(&old);
        self.changed[at] = new;
        // Without the note a crash would leave the speakers changed: better
        // left as they are.
        if beyond && !self.write(note) {
            tracing::debug!("can't note what changes, so this PC's speakers stay as they are");
            self.changed[at] = old;
            return false;
        }
        // Muted before the volume goes up, and unmuted after it's set.
        let mute = || muted == want_muted || speakers.set_muted(id, want_muted);
        let turn = || volume == want_volume || speakers.set_volume(id, want_volume);
        let (muted_ok, volume_ok) = if want_muted {
            let muted_ok = mute();
            (muted_ok, turn())
        } else {
            let volume_ok = turn();
            (mute(), volume_ok)
        };
        let c = &mut self.changed[at];
        // What didn't change is still where it was put before.
        if !volume_ok {
            c.volume = Some(Was { was: was_volume, set: volume });
        }
        if !muted_ok {
            c.muted = Some(Was { was: was_muted, set: muted });
        }
        if !self.holding() && !self.changed[at].differs() {
            self.changed.remove(at);
        }
        volume_ok && muted_ok
    }

    /// Brings the note up to date. True if it says what's to put back.
    fn write(&mut self, note: &impl Note) -> bool {
        let left: Vec<Changed> = self.changed.iter().filter(|c| c.differs()).cloned().collect();
        if left == self.noted {
            return true;
        }
        let written = note.write(&left);
        if written {
            self.noted = left;
        }
        written
    }
}

/// Puts a device back, except for what someone set since. True when there's
/// nothing left to do for it; not while it's away, or won't change.
fn put_back(speakers: &impl Speakers, c: &mut Changed) -> bool {
    if !c.differs() {
        return true;
    }
    let Some((volume, muted)) = speakers.state(&c.device) else { return false };
    if let Some(v) = c.volume
        && (!v.differs() || !still_at(volume, v.set) || speakers.set_volume(&c.device, v.was))
    {
        c.volume = None;
    }
    if let Some(m) = c.muted
        && (!m.differs() || m.set != muted || speakers.set_muted(&c.device, m.was))
    {
        c.muted = None;
    }
    !c.differs()
}

fn data_dir() -> Option<PathBuf> {
    crate::core_host::try_host().map(|host| host.data_dir.clone())
}

/// The notes of earlier versions: muted for a phone, and lowered for a call.
fn old_note_files(dir: &Path) -> (PathBuf, PathBuf) {
    (dir.join("speakers-muted-for-phone"), dir.join("speakers-lowered-for-call"))
}

fn has_old_notes(dir: &Path) -> bool {
    let (muted, lowered) = old_note_files(dir);
    muted.exists() || lowered.exists()
}

/// What the notes of earlier versions say, which didn't name the device: the
/// default one was meant. Removes them.
fn old_notes(dir: &Path, device: String) -> Option<Changed> {
    let (muted, lowered) = old_note_files(dir);
    let changed = Changed {
        device,
        volume: std::fs::read_to_string(&lowered).ok().and_then(|text| {
            let mut parts = text.split_whitespace().map(|p| p.parse::<u8>().ok().filter(|v| *v <= 100));
            let held = Was { was: parts.next()??, set: parts.next()?? };
            parts.next().is_none().then_some(held)
        }),
        muted: muted.exists().then_some(Was { was: false, set: true }),
    };
    for path in [muted, lowered] {
        let _ = std::fs::remove_file(path);
    }
    changed.differs().then_some(changed)
}

/// The note in the data folder.
struct NoteFile;

impl NoteFile {
    fn path() -> Option<PathBuf> {
        data_dir().map(|dir| dir.join("speakers-changed.json"))
    }
}

impl Note for NoteFile {
    fn read(&self) -> Vec<Changed> {
        let Some(text) = Self::path().and_then(|path| std::fs::read_to_string(path).ok()) else {
            return Vec::new();
        };
        serde_json::from_str(&text).unwrap_or_default()
    }

    fn write(&self, changed: &[Changed]) -> bool {
        let Some(path) = Self::path() else { return false };
        if changed.is_empty() {
            return match std::fs::remove_file(path) {
                Ok(()) => true,
                Err(e) => e.kind() == std::io::ErrorKind::NotFound,
            };
        }
        serde_json::to_vec(changed).is_ok_and(|text| std::fs::write(path, text).is_ok())
    }
}

/// The real devices.
struct Live;

/// Logs why a device couldn't be set.
fn done(what: &str, result: Result<(), String>) -> bool {
    match result {
        Ok(()) => true,
        Err(e) => {
            tracing::debug!(error = %e, what, "can't set this PC's speakers");
            false
        }
    }
}

#[cfg(windows)]
impl Speakers for Live {
    fn default_id(&self) -> Option<String> {
        crate::platform::audio::default_output_id()
    }

    fn state(&self, id: &str) -> Option<(u8, bool)> {
        crate::platform::audio::output_state(id)
    }

    fn set_volume(&self, id: &str, level: u8) -> bool {
        done("volume", crate::platform::audio::set_output_volume(id, level))
    }

    fn set_muted(&self, id: &str, muted: bool) -> bool {
        done("mute", crate::platform::audio::set_output_mute(id, muted))
    }
}

/// Where a device can't be told from another: the default one, whichever it is.
#[cfg(not(windows))]
const ANY: &str = "default";

/// The default output as PulseAudio (or PipeWire's stand-in for it) names it.
#[cfg(target_os = "linux")]
fn pactl(args: &[&str]) -> Option<String> {
    crate::platform::run_cmd_timeout("pactl", args, std::time::Duration::from_millis(800))
        .filter(|out| out.status.success())
        .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

#[cfg(target_os = "linux")]
impl Speakers for Live {
    fn default_id(&self) -> Option<String> {
        let name = pactl(&["get-default-sink"]).filter(|name| !name.is_empty() && !name.starts_with('-'));
        Some(name.unwrap_or_else(|| ANY.to_owned()))
    }

    fn state(&self, id: &str) -> Option<(u8, bool)> {
        if id == ANY {
            return crate::platform::audio::speaker_state();
        }
        let volume = pactl(&["get-sink-volume", id])?;
        let muted = pactl(&["get-sink-mute", id])?;
        crate::platform::audio::parse_pactl_volume_and_mute(&volume, Some(&muted))
    }

    fn set_volume(&self, id: &str, level: u8) -> bool {
        if id == ANY {
            return done("volume", crate::platform::audio::set_speaker_volume(level));
        }
        pactl(&["set-sink-volume", id, &format!("{}%", level.min(100))]).is_some()
    }

    fn set_muted(&self, id: &str, muted: bool) -> bool {
        if id == ANY {
            return done("mute", crate::platform::audio::set_speaker_mute(muted));
        }
        pactl(&["set-sink-mute", id, if muted { "1" } else { "0" }]).is_some()
    }
}

#[cfg(target_os = "macos")]
impl Speakers for Live {
    fn default_id(&self) -> Option<String> {
        Some(ANY.to_owned())
    }

    fn state(&self, _id: &str) -> Option<(u8, bool)> {
        crate::platform::audio::speaker_state()
    }

    fn set_volume(&self, _id: &str, level: u8) -> bool {
        done("volume", crate::platform::audio::set_speaker_volume(level))
    }

    fn set_muted(&self, _id: &str, muted: bool) -> bool {
        done("mute", crate::platform::audio::set_speaker_mute(muted))
    }
}

#[cfg(test)]
mod tests;
