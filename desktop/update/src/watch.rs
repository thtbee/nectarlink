// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Watching a new version until it ran properly once, and going back when it doesn't.
//!
//! The updater does it as the user, never as SYSTEM: it opens the app and holds its process.
//! *Ran properly* means that the app said its core started and its window or tray icon is there
//! ([`RAN_WELL_FILE`]), and that it was still there [`STAYS`] later. Ending badly before that,
//! never getting there, or not starting at all, [`MOST_STARTS`] times, means going back. Quitting,
//! signing out and shutting down count for nothing. Nor does an app that's there and says that its
//! core can't start: this PC's key or data can't be opened, which isn't up to the version. After a
//! sign-in a task goes on with it (`tasks::WATCH`), and ends at once when there's nothing to watch.

use std::time::Duration;

use serde::{Deserialize, Serialize};

/// In the app's data folder: the version whose core and window or tray icon were there, written
/// at each start and removed at the next. A later version is watched by an earlier one: never
/// change what it means.
pub const RAN_WELL_FILE: &str = "ran-well";
/// In the app's data folder: how the watching goes.
#[cfg(windows)]
const STATE_FILE: &str = "update-watch.json";
/// What's after the version in [`RAN_WELL_FILE`] while the app is there without its core.
const WITHOUT_CORE: &str = " without-core";
/// How long it has to stay after that.
pub const STAYS: Duration = Duration::from_secs(if cfg!(feature = "test-feed") { 6 } else { 120 });
/// How long it may take to get there. On a slow disk the first start takes long.
pub const READY_WITHIN: Duration = Duration::from_secs(if cfg!(feature = "test-feed") { 10 } else { 180 });
pub const MOST_STARTS: u32 = 3;
/// Between a failed start and the next: what's in the way may be over by then.
pub const BETWEEN_STARTS: Duration = Duration::from_secs(if cfg!(feature = "test-feed") { 2 } else { 30 });
/// More than this between two looks: the PC slept, and so did the app.
const LONGEST_LOOK: Duration = Duration::from_secs(5);

/// How much of the time between two looks the app had.
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
fn awake(between: Duration) -> Duration {
    between.min(LONGEST_LOOK)
}

/// Time that goes by while the PC is awake. Nothing gets on while it sleeps.
#[derive(Debug)]
pub struct Awake {
    so_far: Duration,
    looked: std::time::Instant,
}

impl Awake {
    pub fn start() -> Awake {
        Awake { so_far: Duration::ZERO, looked: std::time::Instant::now() }
    }

    /// Since the start. Ask every second or so.
    pub fn elapsed(&mut self) -> Duration {
        self.so_far += awake(self.looked.elapsed());
        self.looked = std::time::Instant::now();
        self.so_far
    }
}

/// What the app says about itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Said {
    Nothing,
    /// It's there, but its core can't start.
    WithoutCore,
    Ready,
}

/// The text for [`RAN_WELL_FILE`].
pub fn says(version: &str, core: bool) -> String {
    format!("{version}{}", if core { "" } else { WITHOUT_CORE })
}

/// What `text` says about `version`.
pub fn said(text: Option<&str>, version: &str) -> Said {
    match text.map(str::trim) {
        Some(text) if text == version => Said::Ready,
        Some(text) if text.strip_suffix(WITHOUT_CORE) == Some(version) => Said::WithoutCore,
        _ => Said::Nothing,
    }
}

/// Whether the installed version is to be watched: this updater `put` it in the place of
/// `previous`, and it never ran properly on this PC. A version without this updater never says
/// that it did, and an older one was put there by hand.
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
fn to_watch(installed: &str, put: Option<&str>, previous: &crate::previous::Previous) -> bool {
    !previous.ran_well && put == Some(installed) && crate::version::is_newer(installed, &previous.version)
}

/// What became of one start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Start {
    RanWell,
    /// The user quit it, or Windows ended it with the session.
    Ended,
    /// It crashed, stopped with an error, or never got ready.
    Failed,
}

/// What to do then.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Next {
    /// Nothing more to watch.
    Settled,
    /// Another time: it's opened by the user or at the next sign-in.
    Later,
    OpenAgain,
    GoBack,
}

/// What's kept between starts.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    pub version: String,
    /// How often it failed.
    pub failed: u32,
    /// It failed too often, but there was no way back. The app says so once it runs.
    pub no_way_back: bool,
    /// That's because the version before can't use the data, as it said itself.
    pub cant_use_data: bool,
}

impl State {
    /// `self` for `version`, starting over for another one.
    pub fn of(self, version: &str) -> State {
        if self.version == version { self } else { State { version: version.into(), ..State::default() } }
    }

    pub fn after(&mut self, start: Start) -> Next {
        match start {
            Start::RanWell => Next::Settled,
            Start::Ended => Next::Later,
            Start::Failed => {
                self.failed += 1;
                if self.failed >= MOST_STARTS { Next::GoBack } else { Next::OpenAgain }
            }
        }
    }
}

/// One start, judged from what's seen of it every now and then.
#[derive(Debug, Default)]
pub struct Judge {
    ready_at: Option<Duration>,
    without_core: bool,
}

impl Judge {
    /// `at`: since it was opened, without the time the PC slept. `ended`: its exit code, once it ended.
    /// `signing_out`: Windows ends the session. `None` while it's too early to say.
    pub fn look(&mut self, at: Duration, said: Said, ended: Option<u32>, signing_out: bool) -> Option<Start> {
        match said {
            Said::Ready => _ = self.ready_at.get_or_insert(at),
            Said::WithoutCore => self.without_core = true,
            Said::Nothing => {}
        }
        match ended {
            Some(0) => return Some(Start::Ended),
            Some(_) if signing_out => return Some(Start::Ended),
            // DBG_TERMINATE_PROCESS and STATUS_CONTROL_C_EXIT: Windows ended it with the session.
            Some(0x4001_0004 | 0xC000_013A) => return Some(Start::Ended),
            // What Task Manager gives a program it ends. Once the app is up it never ends with that
            // itself; before that it does, when it can't start.
            Some(1) if self.ready_at.is_some() || self.without_core => return Some(Start::Ended),
            Some(_) => return Some(Start::Failed),
            None => {}
        }
        match self.ready_at {
            Some(ready_at) if at.saturating_sub(ready_at) >= STAYS => Some(Start::RanWell),
            // It goes on as it is, and is watched again after the next sign-in.
            None if at >= READY_WITHIN && self.without_core => Some(Start::Ended),
            None if at >= READY_WITHIN => Some(Start::Failed),
            _ => None,
        }
    }
}

#[cfg(windows)]
pub use windows_side::*;

#[cfg(windows)]
mod windows_side {
    use std::{
        path::{Path, PathBuf},
        process::ExitCode,
    };

    use super::*;
    use crate::{
        installed, open,
        previous::{self, Why},
        result::{self, Outcome},
        shared::{self, Ask},
        swap::{APP_EXE, PREVIOUS},
        tasks,
        win::{
            elevated,
            process::{Process, start_quietly},
            registry,
        },
    };

    /// `--watch`: what the task runs at sign-in.
    pub const WATCH_ARG: &str = "--watch";
    /// How long after the sign-in the app may start by itself. If it doesn't, there's nothing to
    /// watch: the user doesn't start it with Windows.
    const STARTS_WITHIN: Duration = Duration::from_secs(5 * 60);
    /// How long going back may take.
    const BACK_WITHIN: Duration = Duration::from_secs(5 * 60);

    /// The app's data folder.
    pub fn data_dir() -> Option<PathBuf> {
        let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).filter(|dir| dir.is_absolute())?;
        Some(local.join("Nectarlink"))
    }

    pub fn state(data: &Path) -> State {
        let text = std::fs::read(data.join(STATE_FILE)).ok();
        text.and_then(|text| serde_json::from_slice(&text).ok()).unwrap_or_default()
    }

    pub fn save(data: &Path, state: &State) {
        if let Ok(text) = serde_json::to_vec(state) {
            let _ = std::fs::write(data.join(STATE_FILE), text);
        }
    }

    pub fn forget(data: &Path) {
        let _ = std::fs::remove_file(data.join(STATE_FILE));
    }

    /// The installed version, while it's to be watched: it replaced one that's kept, and never ran
    /// properly on this PC.
    fn watched() -> Option<String> {
        let (previous, installed) = (previous::read()?, registry::installed_version()?);
        to_watch(&installed, previous::put_in_place().as_deref(), &previous).then_some(installed)
    }

    /// Whether the installed version is still to be watched.
    pub fn is_watched() -> bool {
        watched().is_some()
    }

    /// Opens the app. `None` when Windows can't start it: it's gone, or something blocks it.
    fn open_app(dir: &Path, data: &Path, shown: bool) -> Option<Process> {
        // From the start before: it would count for this one until the app is that far.
        let _ = std::fs::remove_file(data.join(RAN_WELL_FILE));
        start_quietly(&mut open::app_in(dir, shown)).ok().map(Process::of)
    }

    /// Whether Windows starts the app at all, found out without opening it.
    fn can_start(dir: &Path) -> bool {
        // Windows' own errors, such as a DLL that's missing.
        const FIRST_ERROR: u32 = 0xC000_0000;
        let mut cmd = std::process::Command::new(dir.join(APP_EXE));
        cmd.arg("--can-use-data").current_dir(std::env::temp_dir());
        start_quietly(&mut cmd).is_ok_and(|app| {
            Process::of(app).exit_code(Duration::from_secs(60)).is_none_or(|code| code < FIRST_ERROR)
        })
    }

    /// What setup has Windows run once at the next sign-in, where there are no tasks: an update that
    /// was cut off is finished, and a new version is watched.
    pub const SIGN_IN_ARG: &str = "--sign-in";

    pub fn sign_in() -> ExitCode {
        // However it ended, the installed version is looked at next.
        let _ = installed::finish_here();
        run_at_sign_in()
    }

    /// At sign-in: the app starts by itself, or not at all.
    pub fn run_at_sign_in() -> ExitCode {
        let (Some(dir), Some(data)) = (installed::own_folder(), data_dir()) else { return ExitCode::FAILURE };
        // Files may still be swapped, by the task that finishes what was cut off.
        let mut waited = Awake::start();
        while installed::under_way() && waited.elapsed() < STARTS_WITHIN {
            std::thread::sleep(Duration::from_secs(1));
        }
        let Some(version) = watched() else { return ExitCode::SUCCESS };
        let running = || Process::running_here(&dir.join(APP_EXE));
        if running().is_none() && !can_start(&dir) {
            go_on(&dir, &data, &version, None);
            return ExitCode::SUCCESS;
        }
        let mut waited = Awake::start();
        while waited.elapsed() < STARTS_WITHIN {
            if let Some(app) = running() {
                go_on(&dir, &data, &version, Some(app));
                break;
            }
            std::thread::sleep(Duration::from_secs(1));
        }
        ExitCode::SUCCESS
    }

    /// Opens the app after an update and, when it's a new version, watches it. `shown`: with its
    /// window.
    pub fn open_and_watch(dir: &Path, shown: bool) -> ExitCode {
        if let (Some(version), Some(data)) = (watched(), data_dir()) {
            let app = open_app(dir, &data, shown);
            go_on(dir, &data, &version, app);
            return ExitCode::SUCCESS;
        }
        if start_quietly(&mut open::app_in(dir, shown)).is_ok() {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        }
    }

    /// Watches this start of the app and the ones after it. `None`: Windows couldn't start it.
    fn go_on(dir: &Path, data: &Path, version: &str, mut app: Option<Process>) {
        let mut state = state(data).of(version);
        loop {
            let start = app.as_ref().map_or(Start::Failed, |app| watch_one(data, version, app));
            let next = state.after(start);
            save(data, &state);
            match next {
                Next::Settled => {
                    forget(data);
                    // Where there's no task, nobody needs to know.
                    if tasks::exists(tasks::UPDATE) {
                        shared::ask_the_task(&Ask::RanWell(version.to_owned()));
                    }
                    return;
                }
                Next::Later => return,
                Next::OpenAgain => {}
                Next::GoBack => {
                    // Asked first: afterwards it may be gone.
                    let cant_use_data = says_it_cant_use_the_data(dir);
                    if !cant_use_data && go_back(dir) {
                        // Installed again by hand, it gets as many starts as any.
                        forget(data);
                    } else {
                        state.no_way_back = true;
                        state.cant_use_data = cant_use_data;
                        save(data, &state);
                    }
                    // Whichever it is now. It says what happened.
                    let _ = start_quietly(&mut open::app_in(dir, true));
                    return;
                }
            }
            std::thread::sleep(BETWEEN_STARTS);
            // Another one was installed meanwhile, and that setup is about to open it.
            if registry::installed_version().as_deref() != Some(version) {
                return;
            }
            app = open_app(dir, data, false);
        }
    }

    fn watch_one(data: &Path, version: &str, app: &Process) -> Start {
        let (mut since, mut judge) = (Awake::start(), Judge::default());
        loop {
            let said = said(shared::read_small_file(&data.join(RAN_WELL_FILE)).as_deref(), version);
            let ended = app.exit_code(Duration::from_millis(500));
            let at = since.elapsed();
            if let Some(start) = judge.look(at, said, ended, crate::win::process::signing_out()) {
                if start == Start::Failed && ended.is_none() {
                    app.end();
                }
                return start;
            }
        }
    }

    /// Whether the version that's kept can use the data as it is now, asked of itself. It changes
    /// nothing.
    pub fn can_use_the_data(dir: &Path) -> Option<bool> {
        match ask_about_the_data(dir)? {
            0 => Some(true),
            10 => Some(false),
            _ => None,
        }
    }

    /// Whether it answered that it can't. Not when it's gone, doesn't start or doesn't answer.
    fn says_it_cant_use_the_data(dir: &Path) -> bool {
        ask_about_the_data(dir) == Some(1)
    }

    fn ask_about_the_data(dir: &Path) -> Option<u32> {
        let mut cmd = std::process::Command::new(dir.join(PREVIOUS).join(APP_EXE));
        cmd.arg("--can-use-data").current_dir(std::env::temp_dir());
        Process::of(start_quietly(&mut cmd).ok()?).exit_code(Duration::from_secs(60))
    }

    /// Goes back to the version that's kept, and waits until it's done. False when that can't be.
    fn go_back(dir: &Path) -> bool {
        let Some(previous) = previous::read() else { return false };
        if can_use_the_data(dir).is_none() {
            return false;
        }
        let before = result::last_so_far(dir);
        if !ask_to_go_back(dir, &previous.version, Why::ItFailed) {
            return false;
        }
        let mut since = Awake::start();
        while since.elapsed() < BACK_WITHIN {
            match result::ended_since(before.as_ref(), result::last(dir)) {
                Some(outcome) => return outcome == Outcome::WentBack,
                None => std::thread::sleep(Duration::from_secs(1)),
            }
        }
        shared::withdraw_ask();
        false
    }

    /// Asks for the way back to `version`: the task, or an administrator where there's none.
    pub fn ask_to_go_back(dir: &Path, version: &str, why: Why) -> bool {
        let ask = Ask::GoBack(version.to_owned(), why);
        // Windows says it started the task even when its program is gone.
        if tasks::exists(tasks::UPDATE) && installed::in_use(dir).is_some() {
            return shared::ask_the_task(&ask);
        }
        let Some(updater) = installed::updater(dir) else { return false };
        elevated::start(&updater, &format!("{} {ask}", crate::service::ELEVATED_ARG)).is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: fn(u64) -> Duration = Duration::from_secs;

    #[test]
    fn a_version_ran_well_once_it_stayed_for_two_minutes() {
        let mut judge = Judge::default();
        assert_eq!(judge.look(S(5), Said::Nothing, None, false), None);
        assert_eq!(judge.look(S(20), Said::Ready, None, false), None);
        assert_eq!(judge.look(S(139), Said::Ready, None, false), None);
        assert_eq!(judge.look(S(140), Said::Ready, None, false), Some(Start::RanWell));
    }

    #[test]
    fn a_crash_or_a_start_that_hangs_failed() {
        assert_eq!(Judge::default().look(S(1), Said::Nothing, Some(0xC000_0005), false), Some(Start::Failed));
        assert_eq!(Judge::default().look(S(1), Said::Nothing, Some(1), false), Some(Start::Failed));
        let mut judge = Judge::default();
        judge.look(S(20), Said::Ready, None, false);
        assert_eq!(
            judge.look(S(60), Said::Ready, Some(3), false),
            Some(Start::Failed),
            "soon after it was ready"
        );
        assert_eq!(judge.look(S(60), Said::Ready, Some(0xC000_0005), false), Some(Start::Failed));
        assert_eq!(Judge::default().look(S(179), Said::Nothing, None, false), None);
        assert_eq!(Judge::default().look(S(180), Said::Nothing, None, false), Some(Start::Failed));
    }

    #[test]
    fn an_app_without_its_core_isnt_a_version_that_doesnt_run() {
        let text = says("0.2.0", false);
        assert_eq!(said(Some(&text), "0.2.0"), Said::WithoutCore);
        assert_eq!(said(Some(&says("0.2.0", true)), "0.2.0"), Said::Ready);
        for (text, version) in
            [(Some(text.as_str()), "0.2.1"), (Some("0.2.0 else"), "0.2.0"), (None, "0.2.0")]
        {
            assert_eq!(said(text, version), Said::Nothing);
        }
        // The user is asked about the key: nobody ends it, and it isn't counted.
        let mut judge = Judge::default();
        assert_eq!(judge.look(S(9), Said::WithoutCore, None, false), None);
        assert_eq!(judge.look(S(180), Said::WithoutCore, None, false), Some(Start::Ended));
        // With a new key the core starts after all.
        let mut judge = Judge::default();
        judge.look(S(9), Said::WithoutCore, None, false);
        judge.look(S(100), Said::Ready, None, false);
        assert_eq!(judge.look(S(220), Said::Ready, None, false), Some(Start::RanWell));
        // A crash is one all the same.
        let mut judge = Judge::default();
        judge.look(S(9), Said::WithoutCore, None, false);
        assert_eq!(judge.look(S(20), Said::WithoutCore, Some(101), false), Some(Start::Failed));
    }

    #[test]
    fn only_a_version_newer_than_the_one_thats_kept_is_watched() {
        let previous = |ran_well| crate::previous::Previous { version: "0.1.9".into(), until: 0, ran_well };
        assert!(to_watch("0.1.10", Some("0.1.10"), &previous(false)));
        assert!(!to_watch("0.1.10", Some("0.1.10"), &previous(true)));
        assert!(!to_watch("0.1.8", Some("0.1.8"), &previous(false)), "an older one, put there by hand");
        assert!(!to_watch("0.1.11", Some("0.1.10"), &previous(false)), "it came without the updater");
    }

    #[test]
    fn ending_it_in_task_manager_is_the_users_own_choice() {
        let mut judge = Judge::default();
        judge.look(S(20), Said::Ready, None, false);
        assert_eq!(judge.look(S(60), Said::Ready, Some(1), false), Some(Start::Ended));
    }

    #[test]
    fn a_pc_that_slept_meanwhile_takes_nothing_off_the_apps_time() {
        let at = |looks: &[u64]| looks.iter().map(|secs| awake(S(*secs))).sum::<Duration>();
        assert_eq!(Judge::default().look(at(&[1, 1, 8 * 3600, 1]), Said::Nothing, None, false), None);
        assert_eq!(at(&[1; 180]), S(180));
    }

    #[test]
    fn quitting_signing_out_and_shutting_down_count_for_nothing() {
        for (code, signing_out) in [(0, false), (1, true), (0x4001_0004, false), (0xC000_013A, false)] {
            assert_eq!(
                Judge::default().look(S(1), Said::Nothing, Some(code), signing_out),
                Some(Start::Ended)
            );
        }
        let mut state = State::default().of("0.2.0");
        for _ in 0..10 {
            assert_eq!(state.after(Start::Ended), Next::Later);
        }
        assert_eq!(state.failed, 0);
    }

    #[test]
    fn it_goes_back_after_three_failed_starts_also_over_several_sign_ins() {
        let mut state = State::default().of("0.2.0");
        assert_eq!(state.after(Start::Failed), Next::OpenAgain);
        assert_eq!(state.after(Start::Ended), Next::Later);
        let kept = serde_json::to_vec(&state).unwrap();
        let mut state = serde_json::from_slice::<State>(&kept).unwrap().of("0.2.0");
        assert_eq!(state.after(Start::Failed), Next::OpenAgain);
        assert_eq!(state.clone().after(Start::RanWell), Next::Settled);
        assert_eq!(state.after(Start::Failed), Next::GoBack);
        // The next version starts over.
        assert_eq!(state.of("0.2.1").failed, 0);
    }
}
