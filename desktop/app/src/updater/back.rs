// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Going back to the version before (Windows): the app's part.
//!
//! The updater keeps that version for 14 days and watches the new one (`nectarlink_update::watch`).
//! The app tells it, at each start, once its core and its window or tray icon are there
//! ([`core_is_up`], [`is_on_screen`]), and offers **Go back** in Settings.

use nectarlink_update::watch::{RAN_WELL_FILE, says};

use super::*;

const CORE: u8 = 1;
const ON_SCREEN: u8 = 2;
const NO_CORE: u8 = 4;
/// Set once this start is the user's own, not a test copy's or a trial's.
static COUNTS: AtomicBool = AtomicBool::new(false);
static UP: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
/// This is the first start of a newer version.
static UPDATED: AtomicBool = AtomicBool::new(false);

/// This copy starts on the user's data, in `data_dir`: it hasn't run yet.
pub fn starting(data_dir: &Path) {
    trial::clear_leftover(data_dir);
    everyone::clear_leftover(data_dir);
    let _ = std::fs::remove_file(data_dir.join(RAN_WELL_FILE));
    #[cfg(windows)]
    if only_me()
        && (nectarlink_update::installed::under_way() || nectarlink_update::watch::is_watched())
        && let Some(dir) = install_dir()
    {
        go_on_at_next_sign_in(&dir);
    }
    COUNTS.store(true, Ordering::Release);
}

/// Without tasks, nothing else goes on after a sign-in (`nectarlink_update::installed`).
#[cfg(windows)]
fn go_on_at_next_sign_in(dir: &Path) {
    if let Err(e) = nectarlink_update::installed::go_on_at_next_sign_in(dir) {
        tracing::warn!(error = e, "nothing goes on with an update at the next sign-in");
    }
}

/// The core runs. With [`is_on_screen`] in any order.
pub fn core_is_up() {
    part_is_up(CORE);
}

/// The core can't start: this PC's key or its data can't be opened, or Windows doesn't give it what
/// it needs. That says nothing about this version, so nobody goes back over it.
pub fn core_cant_start() {
    part_is_up(NO_CORE);
}

/// The window or the tray icon is there.
pub fn is_on_screen() {
    part_is_up(ON_SCREEN);
}

fn part_is_up(part: u8) {
    /// One at a time: what's written last is how it is then.
    static SAYING: Mutex<()> = Mutex::new(());
    let before = UP.fetch_or(part, Ordering::AcqRel);
    if with_core(before) != with_core(before | part) && COUNTS.load(Ordering::Acquire) {
        nectarlink_core::threads::spawn("ran-well", || {
            let _one = SAYING.lock().unwrap_or_else(|e| e.into_inner());
            let Some(core) = with_core(UP.load(Ordering::Acquire)) else { return };
            let data_dir = &core_host::host().data_dir;
            if let Err(e) =
                std::fs::write(data_dir.join(RAN_WELL_FILE), says(env!("CARGO_PKG_VERSION"), core))
            {
                tracing::warn!(error = %e, "couldn't say that this version runs");
            }
            if !core {
                return;
            }
            #[cfg(windows)]
            tell_if_stuck(data_dir);
            if UPDATED.swap(false, Ordering::AcqRel) {
                result::count(Outcome::Worked);
            }
        });
    }
}

/// Whether the app is there with its core (`true`) or without; `None` while that isn't known.
fn with_core(up: u8) -> Option<bool> {
    match (up & ON_SCREEN != 0, up & CORE != 0, up & NO_CORE != 0) {
        (true, true, _) => Some(true),
        (true, false, true) => Some(false),
        _ => None,
    }
}

/// Says once that this version often didn't start, and why it's still here if that's known.
#[cfg(windows)]
fn tell_if_stuck(data_dir: &Path) {
    use nectarlink_update::watch;
    let state = watch::state(data_dir);
    if state.no_way_back {
        watch::forget(data_dir);
        after_start(
            false,
            tr!("Updater", "NectarLink %1 had trouble starting", state.version),
            why_stuck(&state),
        );
    }
}

/// Empty when it's another reason, such as a file in use: **Go back** in Settings may still work then.
#[cfg(any(windows, test))]
fn why_stuck(state: &nectarlink_update::watch::State) -> String {
    if state.cant_use_data {
        tr!("Updater", "The older version can't read your current data, so this one stays.")
    } else {
        String::new()
    }
}

/// This is the first start of a newer version. It worked once it's up.
pub(super) fn note_updated() {
    UPDATED.store(true, Ordering::Release);
}

/// The version that can be gone back to, and until when it's kept (Unix seconds).
pub fn kept_version() -> Option<(String, u64)> {
    #[cfg(windows)]
    {
        use nectarlink_update::previous;
        let kept = previous::read()?;
        // Setup may have needed its room for an update that didn't happen.
        let there = std::env::current_exe().ok()?.with_file_name("previous").join(APP_EXE);
        // The updater refuses it for the same reasons.
        let may = previous::may_go_back(
            &kept.version,
            previous::Why::Asked,
            Some(&kept),
            previous::unix_now(),
            previous::oldest_known().as_deref(),
        );
        (there.is_file() && may.is_ok()).then_some((kept.version, kept.until))
    }
    #[cfg(not(windows))]
    None
}

/// The version this PC went back from. It isn't offered again, only a newer one.
pub(super) fn went_back_from() -> Option<String> {
    #[cfg(windows)]
    {
        nectarlink_update::previous::bad_version()
    }
    #[cfg(not(windows))]
    None
}

/// What a check the user asked for says when `current` has nothing to update to: a newer version it
/// `went_back_from` is there, and only held back.
pub(super) fn nothing_newer_text(went_back_from: Option<&str>, current: &str) -> String {
    match went_back_from.filter(|version| is_newer(version, current)) {
        Some(version) => tr!("Updater", "It waits for the next version after %1.", version),
        None => tr!("Updater", "NectarLink is up to date."),
    }
}

/// The version before was kept long enough: the task removes it.
pub(super) fn tidy() {
    #[cfg(windows)]
    {
        use nectarlink_update::{
            previous,
            shared::{Ask, ask_the_task},
            tasks,
        };
        if previous::read().is_some_and(|kept| kept.until <= previous::unix_now()) && tasks::exists(TASK) {
            ask_the_task(&Ask::Tidy);
        }
    }
}

/// What the version before could do with the data as it is now.
#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fit {
    Everything,
    /// Only with its copy from before the update.
    Copy,
    Nothing,
}

impl Fit {
    /// For QML.
    pub fn as_str(self) -> &'static str {
        match self {
            Fit::Everything => "everything",
            Fit::Copy => "copy",
            Fit::Nothing => "nothing",
        }
    }
}

/// Asks the version before, which takes a moment. Blocking.
pub fn what_going_back_keeps() -> Fit {
    #[cfg(windows)]
    {
        let dir = std::env::current_exe().ok().and_then(|exe| exe.parent().map(Path::to_path_buf));
        match dir.and_then(|dir| nectarlink_update::watch::can_use_the_data(&dir)) {
            Some(true) => Fit::Everything,
            Some(false) => Fit::Copy,
            None => Fit::Nothing,
        }
    }
    #[cfg(not(windows))]
    Fit::Nothing
}

pub fn couldnt_go_back() -> String {
    tr!("Updater", "NectarLink couldn't go back. Try again.")
}

/// Goes back to the version before. Blocking: it returns when that failed, in words for the user.
/// Otherwise the updater has this copy quit, and opens the older one.
pub fn go_back() -> Result<(), String> {
    let failed = |why: &str| {
        tracing::warn!(error = why, "can't go back to the version before");
        couldnt_go_back()
    };
    #[cfg(windows)]
    {
        use nectarlink_update::{previous::Why, watch::ask_to_go_back};
        /// Asking for an administrator, reading the feeds and swapping the files.
        const WITHIN: Duration = Duration::from_secs(4 * 60);
        let (version, _) = kept_version().ok_or_else(|| failed("it isn't kept any more"))?;
        let exe = std::env::current_exe().map_err(|e| failed(&e.to_string()))?;
        let before = result::last_so_far();
        // An automatic update may be with the task right now: that one goes first.
        let _turn = hand_over_turn(false).ok_or_else(|| failed("an update is under way"))?;
        // The version before finds the monitors as their user has them.
        crate::platform::extra_monitor::give_back();
        keep_waiting(open_again(true).map_err(|e| failed(&e))?);
        // It may be cut off while files are swapped.
        if let Some(dir) = exe.parent() {
            go_on_at_next_sign_in(dir);
        }
        if !exe.parent().is_some_and(|dir| ask_to_go_back(dir, &version, Why::Asked)) {
            cancel_opener();
            return Err(failed("the updater didn't start"));
        }
        // This copy is asked to quit meanwhile, which ends this wait too.
        let since = Instant::now();
        while since.elapsed() < WITHIN {
            std::thread::sleep(Duration::from_millis(500));
            if let Some(now) = result::last().filter(|now| Some(now) != before.as_ref()) {
                if now.outcome == Outcome::TakenBack {
                    return Ok(());
                }
                break;
            }
        }
        cancel_opener();
        nectarlink_update::shared::withdraw_ask();
        Err(failed("the updater refused, or a file was held"))
    }
    #[cfg(not(windows))]
    Err(failed("only on Windows"))
}

/// Counts and says, once, that this PC went back to this version, and why.
pub(super) fn tell_if_back(data_dir: &Path, shown: bool) -> bool {
    const TOLD: &str = "went-back-told";
    let Some(last) = result::last().filter(|last| {
        matches!(last.outcome, Outcome::WentBack | Outcome::TakenBack)
            && last.from == env!("CARGO_PKG_VERSION")
    }) else {
        return false;
    };
    let told = data_dir.join(TOLD);
    if std::fs::read_to_string(&told).is_ok_and(|at| at == last.at.to_string()) {
        return true;
    }
    let _ = std::fs::write(told, last.at.to_string());
    result::count(last.outcome);
    let (title, body) = if last.outcome == Outcome::WentBack {
        (
            tr!("Updater", "NectarLink %1 is back", last.from),
            tr!("Updater", "%1 didn't start on this PC. NectarLink waits for the next version.", last.to),
        )
    } else {
        (
            tr!("Updater", "NectarLink %1 is back", last.from),
            tr!("Updater", "It waits for the next version after %1.", last.to),
        )
    };
    after_start(shown, title, body);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_data_is_only_blamed_when_the_older_version_cant_read_it() {
        let stuck = |cant_use_data| nectarlink_update::watch::State {
            no_way_back: true,
            cant_use_data,
            ..Default::default()
        };
        assert!(why_stuck(&stuck(false)).is_empty());
        assert!(!why_stuck(&stuck(true)).is_empty());
    }

    #[test]
    fn a_version_thats_held_back_isnt_up_to_date() {
        let waits = "It waits for the next version after 0.1.10.";
        assert_eq!(nothing_newer_text(Some("0.1.10"), "0.1.9"), waits);
        let up_to_date = "NectarLink is up to date.";
        assert_eq!(nothing_newer_text(None, "0.1.9"), up_to_date);
        // The next one was installed since.
        assert_eq!(nothing_newer_text(Some("0.1.10"), "0.1.11"), up_to_date);
    }

    #[test]
    fn a_core_that_starts_after_all_counts() {
        assert_eq!(with_core(CORE), None, "nothing on screen yet");
        assert_eq!(with_core(ON_SCREEN), None, "it may still start");
        assert_eq!(with_core(ON_SCREEN | NO_CORE), Some(false));
        assert_eq!(with_core(ON_SCREEN | NO_CORE | CORE), Some(true));
        assert_eq!(with_core(ON_SCREEN | CORE), Some(true));
    }
}
