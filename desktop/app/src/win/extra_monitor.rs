// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The virtual monitor that another PC shows as its own (#1808) goes off the
//! desktop when nobody has looked for a while, and is back when it's asked for.
//! Which and when: `nectarlink_desktop_logic::extra_monitor`.
//!
//! Only a monitor that a driver made and that another PC showed is ever
//! touched, known by its device path. It's written down before it goes, so it
//! comes back also when NectarLink was closed meanwhile. One that its user, or
//! Windows, brought back is left alone until another PC shows it again.

#![allow(unsafe_code)]

use std::{
    path::{Path, PathBuf},
    sync::{
        Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use nectarlink_desktop_logic::extra_monitor::{Extra, Extras, best_size, windows as desktop};
use windows::Win32::UI::Shell::{QUNS_RUNNING_D3D_FULL_SCREEN, SHQueryUserNotificationState};

use super::displays::{self, Display, Mode};

/// How often it's looked whether they have to go.
const LOOK_EVERY: Duration = Duration::from_secs(1);
/// How long someone who asked for one waits until the PC can show it again: Windows
/// may be asking its user for permission.
const READY_WITHIN: Duration = Duration::from_secs(20);
/// How long Windows may take to have it on the desktop.
const THERE_WITHIN: Duration = Duration::from_secs(5);

/// Where they're kept, in the data folder.
pub(crate) const FILE: &str = "extra-monitor.json";

/// `None` until they were read. Never locked while Windows changes the monitors.
static EXTRAS: Mutex<Option<Extras>> = Mutex::new(None);
/// One change of the monitors at a time. Locked before [`EXTRAS`].
static TURN: Mutex<()> = Mutex::new(());

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn path() -> Option<PathBuf> {
    crate::core_host::try_data_dir().map(|dir| dir.join(FILE))
}

fn extras<T>(f: impl FnOnce(&mut Extras) -> T) -> T {
    let mut extras = lock(&EXTRAS);
    if extras.is_none() {
        *extras = match path() {
            Some(path) => {
                Some(std::fs::read_to_string(path).map_or(Extras::new(), |kept| Extras::load(&kept)))
            }
            // Unit tests run without a host, and so without the file.
            None if cfg!(test) => Some(Extras::new()),
            None => return f(&mut Extras::new()),
        };
    }
    f(extras.get_or_insert_with(Extras::new))
}

/// Writes them down. Whether that worked: nothing goes off the desktop that wouldn't
/// be known after a crash.
fn save() -> bool {
    let Some(path) = path() else { return true };
    let kept = extras(|e| (!e.is_empty()).then(|| serde_json::to_string(e)));
    let saved = match kept {
        None => match std::fs::remove_file(&path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        },
        Some(kept) => kept
            .map_err(std::io::Error::from)
            .and_then(|kept| nectarlink_core::state_file::write_private(&path, kept.as_bytes())),
    };
    if let Err(e) = &saved {
        tracing::warn!(error = %e, "can't write down which extra monitors there are");
    }
    saved.is_ok()
}

/// NectarLink started, or the setting changed.
pub fn set_follows(on: bool) {
    nectarlink_core::threads::spawn("extra-monitor-setting", move || {
        // Quick on and off: the last one counts.
        if on != crate::settings::extra_monitor_follows() || extras(|e| e.is_empty()) {
            return;
        }
        if on {
            // Its user may have brought it back while NectarLink was closed.
            screens_changed();
            return watch();
        }
        give_back();
    });
}

/// Puts what's off the desktop back and leaves all of them to their user, until another PC
/// shows one again. Waits a while for a PC that's locked.
pub fn give_back() {
    for extra in extras(|e| e.away()) {
        bring_back(&extra, &AtomicBool::new(false));
    }
    let _turn = lock(&TURN);
    extras(|e| {
        // One that couldn't be brought back is tried again at the next start.
        e.here().iter().for_each(|monitor| e.forget(monitor));
    });
    save();
}

/// The same for the uninstaller, without NectarLink running: its data is in `data_dir`. The
/// file stays as it is. Where NectarLink is installed again, it sees what's on the desktop.
pub fn give_back_uninstalled(data_dir: &Path) {
    let Ok(kept) = std::fs::read_to_string(data_dir.join(FILE)) else { return };
    super::browser::use_physical_pixels();
    for extra in Extras::load(&kept).away() {
        if let Some(setup) = extra.away
            && let Err(why) = desktop::bring_back(&extra.monitor, setup)
        {
            tracing::warn!(?why, "the extra monitor can't be put back on the desktop");
        }
    }
}

/// Another PC shows `display` as its monitor now.
pub fn used(display: Display) {
    if display.primary || !crate::settings::extra_monitor_follows() {
        return;
    }
    let Some(known) = displays::known(display) else { return };
    if known.label.is_virtual != Some(true) {
        return;
    }
    extras(|e| e.used(&known.monitor, known.label.name, display.id()));
    save();
    watch();
}

/// What other devices know `display` by: a monitor that went and came back has the ID
/// from before.
pub fn id_of(display: Display) -> u32 {
    extras(|e| e.id_of(display.id()))
}

/// Those off the desktop that can come back now, for who asks what there is beside
/// `shown`. None while the PC is locked: nothing can be brought back then, and a
/// monitor over there waits for one that isn't listed.
pub fn away(shown: &[Display]) -> Vec<Extra> {
    let taken: Vec<u32> = shown.iter().map(|display| display.id()).collect();
    let away = extras(|e| {
        e.sort_out_ids(&taken);
        e.away()
    });
    if away.is_empty() || !super::input::desktop_ready() {
        return Vec::new();
    }
    let Ok(there) = desktop::on_the_desktop() else { return Vec::new() };
    away.into_iter()
        .filter(|extra| !there.iter().any(|(monitor, _)| *monitor == extra.monitor))
        .filter(|extra| desktop::is_connected(&extra.monitor))
        .collect()
}

/// The screen that a viewer asks for by `id`, or the main one. One that's off the
/// desktop comes back for that, unless the view is over before (`stop`).
pub fn for_capture(id: Option<u32>, stop: &AtomicBool) -> Option<Display> {
    // One that's just going is gone, or stays.
    let turn = lock(&TURN);
    let extra = id.and_then(|id| extras(|e| e.with_id(id).cloned()));
    drop(turn);
    match extra {
        None => displays::for_capture(id),
        Some(extra) if extra.away.is_none() => {
            displays::for_capture(Some(extra.now)).or_else(|| displays::by_monitor(&extra.monitor))
        }
        Some(extra) => bring_back(&extra, stop),
    }
}

/// A virtual monitor for a phone or tablet that is one of `size`, and what gives it that
/// size meanwhile. None where nothing makes one, and while the PC is locked. Never the main
/// monitor: that's the desktop itself.
pub fn for_a_phone(size: (u32, u32), stop: &AtomicBool) -> Option<(Display, Option<Fitted>)> {
    // Which monitor is which, Windows says only on its user's desktop.
    wait_for(READY_WITHIN, stop, || super::input::desktop_ready().then_some(()))?;
    let made = |display: &Display| {
        !display.primary
            && displays::known(*display).is_some_and(|known| known.label.is_virtual == Some(true))
    };
    let shown = displays::list();
    let display = shown.iter().copied().find(made).or_else(|| {
        let gone = away(&shown).into_iter().next()?;
        for_capture(Some(gone.id), stop)
    })?;
    let monitor = displays::known(display).map(|known| known.monitor);
    let fitted = Fitted::to(display, size);
    // It may be somewhere else, and another shape.
    Some((monitor.and_then(|monitor| displays::by_monitor(&monitor)).unwrap_or(display), fitted))
}

/// A virtual monitor has a phone's size and shape for as long as this lives, as near as its
/// driver has it, and then its own again. A phone that turns starts a new one, often
/// before the last one ends: only the newest puts it back.
pub struct Fitted {
    turn: u64,
}

struct Fit {
    newest: u64,
    /// The monitor's device path, and how its user had it.
    before: Option<(String, Mode)>,
}

/// Locked after [`TURN`].
static FIT: Mutex<Fit> = Mutex::new(Fit { newest: 0, before: None });

impl Fitted {
    fn to(display: Display, size: (u32, u32)) -> Option<Fitted> {
        let _turn = lock(&TURN);
        let mut fit = lock(&FIT);
        let monitor = displays::known(display)?.monitor;
        let now = displays::mode(display)?;
        let (own, turned) = best_size(&displays::sizes(display), size)?;
        if fit.before.as_ref().is_none_or(|(before, _)| *before != monitor) {
            fit.before = Some((monitor, now));
        }
        let wanted = Mode { size: own, turns: u32::from(turned) };
        let fits = now == wanted || displays::set_mode(display, wanted);
        tracing::info!(asked = ?size, ?wanted, fits, "the virtual monitor for a phone");
        fit.newest += 1;
        Some(Fitted { turn: fit.newest })
    }
}

impl Drop for Fitted {
    fn drop(&mut self) {
        let _turn = lock(&TURN);
        let mut fit = lock(&FIT);
        if fit.newest != self.turn {
            return;
        }
        let Some((monitor, mode)) = &fit.before else { return };
        // One that can't be changed now, as while the PC is locked, gets it after the next phone.
        if let Some(display) = displays::by_monitor(monitor)
            && (displays::mode(display) == Some(*mode) || displays::set_mode(display, *mode))
        {
            fit.before = None;
        }
    }
}

/// Waits until `ready` has something, for `within` at most.
fn wait_for<T>(within: Duration, stop: &AtomicBool, ready: impl Fn() -> Option<T>) -> Option<T> {
    let from = Instant::now();
    loop {
        let found = ready();
        if found.is_some() || from.elapsed() >= within || stop.load(Ordering::Acquire) {
            return found;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn bring_back(extra: &Extra, stop: &AtomicBool) -> Option<Display> {
    super::browser::use_physical_pixels();
    let setup = extra.away?;
    wait_for(READY_WITHIN, stop, || super::input::desktop_ready().then_some(()))?;
    let _turn = lock(&TURN);
    if let Err(why) = desktop::bring_back(&extra.monitor, setup) {
        tracing::warn!(?why, "the extra monitor can't be put back on the desktop");
        return None;
    }
    // It's there, whether or not the view that asked goes on.
    let there = wait_for(THERE_WITHIN, &AtomicBool::new(false), || displays::by_monitor(&extra.monitor));
    extras(|e| e.is_back(&extra.monitor, there.map_or(0, Display::id)));
    save();
    tracing::info!(there = there.is_some(), "the extra monitor is on the desktop again");
    watch();
    there
}

/// A game has the whole screen, and a change of monitors would throw it out. Not a video
/// or a presentation: that can be on the very monitor nobody sees.
fn a_game_is_on() -> bool {
    // SAFETY: SHQueryUserNotificationState has no preconditions.
    matches!(unsafe { SHQueryUserNotificationState() }, Ok(QUNS_RUNNING_D3D_FULL_SCREEN))
}

/// Looks once a second whether nobody has looked for long enough, as long as one is on
/// the desktop that has to go then.
fn watch() {
    static WATCHING: AtomicBool = AtomicBool::new(false);
    if WATCHING.swap(true, Ordering::AcqRel) {
        return;
    }
    nectarlink_core::threads::spawn("extra-monitor", || {
        loop {
            let mut looked = Instant::now();
            while extras(|e| e.any_here()) {
                std::thread::sleep(LOOK_EVERY);
                let passed = looked.elapsed();
                looked = Instant::now();
                let may_go = crate::settings::extra_monitor_follows()
                    && !crate::pc_mirror::is_active()
                    && super::input::desktop_ready()
                    && !a_game_is_on();
                if extras(|e| e.look(passed, may_go)) {
                    leave();
                }
            }
            WATCHING.store(false, Ordering::Release);
            // One that came just now found this still watching.
            if !extras(|e| e.any_here()) || WATCHING.swap(true, Ordering::AcqRel) {
                return;
            }
        }
    });
}

/// Takes off the desktop what's still on it. What Windows, or its place between others,
/// keeps there is left alone until another PC shows it again.
pub(crate) fn leave() {
    super::browser::use_physical_pixels();
    let _turn = lock(&TURN);
    for monitor in extras(|e| e.here()) {
        // Someone looks after all: they wait for this turn.
        if crate::pc_mirror::is_active() {
            return;
        }
        let going = match displays::is_virtual(&monitor) {
            Some(true) => desktop::can_go(&monitor),
            _ => Err(desktop::Refused::NotThere),
        };
        let gone = going.and_then(|setup| {
            extras(|e| e.goes(&monitor, setup));
            if save() { desktop::take_away(&monitor) } else { Err(desktop::Refused::NotThere) }
        });
        match gone {
            Ok(()) => tracing::info!("nobody looks at the extra monitor: it's off the desktop"),
            Err(why) if why == desktop::Refused::ForNow || !super::input::desktop_ready() => {
                extras(|e| e.stays_for_now(&monitor));
                save();
            }
            Err(why) => {
                tracing::info!(?why, "the extra monitor stays on the desktop");
                extras(|e| e.forget(&monitor));
                save();
            }
        }
    }
}

/// The monitors changed: one that's on the desktop though it was taken off was brought
/// back by its user, in Windows' settings, who has it from now on.
pub fn screens_changed() {
    if extras(|e| e.away().is_empty()) {
        return;
    }
    nectarlink_core::threads::spawn("extra-monitor-look", || {
        // Not in the middle of a change of ours, which says so itself.
        let _turn = lock(&TURN);
        let Ok(there) = desktop::on_the_desktop() else { return };
        let back: Vec<Extra> = extras(|e| e.away())
            .into_iter()
            .filter(|extra| there.iter().any(|(monitor, _)| *monitor == extra.monitor))
            .collect();
        if !back.is_empty() {
            tracing::info!("the extra monitor was brought back by hand");
            extras(|e| back.iter().for_each(|extra| e.forget(&extra.monitor)));
            save();
        }
    });
}

/// What's written down of them, for the trial of a virtual monitor.
#[cfg(test)]
pub(crate) fn kept() -> String {
    extras(|e| serde_json::to_string(e)).expect("they can be written down")
}

/// As after NectarLink was closed and started again, for the same.
#[cfg(test)]
pub(crate) fn start_anew() {
    let kept = kept();
    *lock(&EXTRAS) = Some(Extras::load(&kept));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// On a PC without a virtual monitor, and one whose monitors it doesn't know, nothing
    /// is noted down, listed or asked for by another name.
    #[test]
    fn a_pc_without_a_virtual_monitor_is_left_alone() {
        super::super::browser::use_physical_pixels();
        let stop = AtomicBool::new(false);
        let shown = displays::list();
        for &display in &shown {
            if displays::known(display).is_some_and(|known| known.label.is_virtual == Some(true)) {
                // A machine for trying them out.
                return;
            }
            used(display);
            assert_eq!(id_of(display), display.id());
            assert_eq!(for_capture(Some(display.id()), &stop), Some(display));
        }
        assert!(extras(|e| e.is_empty()));
        assert!(away(&shown).is_empty());
        assert_eq!(for_capture(None, &stop), displays::for_capture(None));
        assert_eq!(for_capture(Some(u32::MAX), &stop), None);
        // A phone that wants to be a monitor gets none of the PC's own (#1908).
        assert!(for_a_phone((720, 1560), &stop).is_none());
        assert_eq!(displays::list(), shown);
    }

    /// A monitor whose driver is gone too, or notes that can't be read: the uninstaller goes on.
    #[test]
    fn an_uninstall_leaves_the_monitors_that_are_there_alone() {
        super::super::browser::use_physical_pixels();
        let before = displays::list();
        let data = tempfile::tempdir().unwrap();
        give_back_uninstalled(data.path());
        let gone = r#"{"list":[{"monitor":"\\\\?\\DISPLAY#NOSUCH#1#{x}","away":{"area":{"left":-1920,"top":0,"width":1920,"height":1080},"rotation":1,"refresh":[60,1]}}]}"#;
        assert_eq!(Extras::load(gone).away().len(), 1);
        for kept in [gone, "broken"] {
            std::fs::write(data.path().join(FILE), kept).unwrap();
            give_back_uninstalled(data.path());
            assert_eq!(displays::list(), before, "{kept}");
        }
    }

    #[test]
    fn a_view_that_ended_waits_for_nothing() {
        let from = Instant::now();
        assert_eq!(wait_for(Duration::from_secs(60), &AtomicBool::new(true), || None::<()>), None);
        assert_eq!(wait_for(Duration::ZERO, &AtomicBool::new(false), || None::<()>), None);
        assert_eq!(wait_for(Duration::from_secs(60), &AtomicBool::new(false), || Some(1)), Some(1));
        assert!(from.elapsed() < Duration::from_secs(30));
    }
}
