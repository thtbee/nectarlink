// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! A new version is tried before it takes the old one's place (Windows).
//!
//! The updater (`nectarlink_update::service`) has setup unpack it into `new` beside the running version, says so
//! ([`Outcome::Unpacked`]) and waits. This app, which keeps running, starts it as the user on a
//! copy of the user's data (`crate::trial`), and answers with one line in the shared folder:
//! `ok <version>`, `no <version>` or, when somebody uses the PC again, `later <version>`. Without
//! an `ok` in time it removes it again, and nothing has changed.
//!
//! Any user may write the answer. A false `ok` only skips a check that didn't exist before
//! 0.1.9, a false `no` keeps the old version for now, and neither says what's installed.

use std::process::{Child, Command, Stdio};

// Where in the data folder the copy goes that a trial may change. The core removes it with its
// own copies when a device is unpaired or everything is cleared.
use nectarlink_core::TRIAL_FOLDER as FOLDER;
#[cfg(windows)]
pub(super) use nectarlink_update::shared::Answer;

use super::*;

/// How long the new version may take to say that it runs. It's read from the disk for the first
/// time then, by a virus scanner too.
const READY_WITHIN: Duration = Duration::from_secs(60);
/// How long the app waits for the task to unpack the new version, which may download it first.
#[cfg_attr(not(windows), allow(dead_code))]
const UNPACKED_WITHIN: Duration = Duration::from_secs(20 * 60);

/// Answers for `version`.
#[cfg(windows)]
pub(super) fn answer(version: &str, answer: Answer) {
    use nectarlink_update::shared::{trial_answer, trial_file};
    if let Err(e) = std::fs::write(trial_file(), trial_answer(version, answer)) {
        // The task gives up in a while, and the update is tried again later.
        tracing::warn!(error = %e, "can't tell the update task how the trial went");
    }
}

/// Has the updater leave `version` for another time, and waits until it's done with that: while
/// the task runs it isn't started again.
#[cfg(windows)]
pub(super) fn put_off(version: &str) {
    /// It reads the answer and has setup remove what was unpacked.
    const WITHIN: Duration = Duration::from_secs(60);
    /// It writes the result, deletes its download and ends.
    const ENDS_WITHIN: Duration = Duration::from_secs(2);
    answer(version, Answer::Later);
    let since = Instant::now();
    while since.elapsed() < WITHIN {
        std::thread::sleep(Duration::from_millis(500));
        if result::last().is_some_and(|last| last.outcome.is_final()) {
            std::thread::sleep(ENDS_WITHIN);
            return;
        }
    }
}

/// How long the updater may take to read the answer: it looks twice a second.
#[cfg(windows)]
const TAKEN_WITHIN: Duration = Duration::from_secs(10);

/// Waits until the updater goes on after the answer `ok` about `version`. It may have given up
/// waiting just before, and then this app mustn't quit.
#[cfg(windows)]
pub(super) fn is_taken(version: &str) -> Result<(), Outcome> {
    let since = Instant::now();
    loop {
        match taken(version, result::last()) {
            Some(taken) => return taken,
            None if since.elapsed() > TAKEN_WITHIN => return Err(Outcome::NoAnswer),
            None => std::thread::sleep(Duration::from_millis(200)),
        }
    }
}

/// Whether `last` says that `version` is being installed; `None` while it's still waiting.
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
fn taken(version: &str, last: Option<result::Last>) -> Option<Result<(), Outcome>> {
    // Not readable for a moment, perhaps.
    let last = last?;
    match last.outcome {
        _ if last.to != version => Some(Err(Outcome::NoAnswer)),
        Outcome::Unpacked => None,
        Outcome::Installing | Outcome::Worked => Some(Ok(())),
        stopped => Some(Err(stopped)),
    }
}

/// Removes the copy of the data a trial left that was cut off. Not while one runs: only the app
/// that starts does this.
pub fn clear_leftover(data_dir: &Path) {
    if let Err(e) = remove_folder(&data_dir.join(FOLDER)) {
        tracing::warn!(error = %e, "can't remove an old trial's copy of the data");
    }
}

/// How far the task and setup are with an update asked for when the last result was `before`.
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
#[derive(Debug, PartialEq, Eq)]
enum Progress {
    Waiting,
    /// This version is ready to be tried.
    Unpacked(String),
    /// It's being installed without a trial (a folder that has to be made new first).
    Installing,
    Stopped(Outcome),
}

#[cfg_attr(not(any(windows, test)), allow(dead_code))]
fn progress(before: Option<&result::Last>, now: Option<result::Last>) -> Progress {
    let Some(now) = now.filter(|now| Some(now) != before) else { return Progress::Waiting };
    match now.outcome {
        Outcome::Unpacking => Progress::Waiting,
        Outcome::Unpacked => Progress::Unpacked(now.to),
        Outcome::Installing | Outcome::Worked => Progress::Installing,
        stopped => Progress::Stopped(stopped),
    }
}

/// The app's side of an update the task (or the elevated update) was just asked for: waits until
/// it's unpacked, and tries it. The version that runs, to [`answer`] for once everything is
/// ready for it, or `None` when it's installed without a trial. `asked` is the last result
/// from before, `starts_within` how long whoever installs it may take to note anything, and `gone`
/// whether that has ended. `meanwhile` is called twice a second until it's unpacked.
#[cfg(windows)]
pub(super) fn wait_and_try(
    asked: Option<&result::Last>,
    starts_within: Option<Duration>,
    gone: impl Fn() -> bool,
    mut meanwhile: impl FnMut(),
) -> Result<Option<String>, Outcome> {
    let since = Instant::now();
    loop {
        // Before looking: what it wrote last is there once it has ended.
        let ended = gone();
        let last = result::last();
        let silent = last.as_ref() == asked && starts_within.is_some_and(|limit| since.elapsed() > limit);
        match progress(asked, last) {
            Progress::Unpacked(version) => {
                crate::bridge::updater::trying();
                let new = std::env::current_exe().map(|exe| exe.with_file_name("new").join(APP_EXE));
                let runs = new.is_ok_and(|new| runs_here(&new, &core_host::host().data_dir));
                if !runs {
                    answer(&version, Answer::DoesntRun);
                    return Err(Outcome::Trial);
                }
                return Ok(Some(version));
            }
            Progress::Installing => return Ok(None),
            Progress::Stopped(outcome) => return Err(outcome),
            Progress::Waiting if ended || silent || since.elapsed() > UNPACKED_WITHIN => {
                return Err(Outcome::NotStarted);
            }
            Progress::Waiting => {
                meanwhile();
                std::thread::sleep(Duration::from_millis(500));
            }
        }
    }
}

/// Whether the program at `exe`, a version that isn't installed yet, runs on a copy of the data
/// in `data_dir`. The copy goes again.
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
pub(super) fn runs_here(exe: &Path, data_dir: &Path) -> bool {
    let started = Instant::now();
    let folder = data_dir.join(FOLDER);
    let tried = copy_data(data_dir, &folder)
        .and_then(|()| {
            let mut cmd = Command::new(exe);
            cmd.args([crate::trial::ARG, "--data-dir"]).arg(&folder);
            // Not in the folder with the new version, which is moved afterwards.
            cmd.current_dir(std::env::temp_dir());
            says_ready_within(cmd, READY_WITHIN)
        })
        .inspect_err(|e| tracing::warn!(error = %e, "the new version doesn't run here"));
    if let Err(e) = remove_folder(&folder) {
        tracing::warn!(error = %e, "can't remove the trial's copy of the data");
    }
    tracing::info!(runs = tried.is_ok(), ms = started.elapsed().as_millis() as u64, "tried the new version");
    tried.is_ok()
}

fn remove_folder(folder: &Path) -> std::io::Result<()> {
    let mut tries = 10;
    loop {
        match std::fs::remove_dir_all(folder) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            // A program that just ended, or a virus scanner, may still have a file open.
            Err(_) if tries > 0 => {
                tries -= 1;
                std::thread::sleep(Duration::from_millis(200));
            }
            done => return done,
        }
    }
}

/// The database and the settings, in a new folder only this user can open.
fn copy_data(data_dir: &Path, folder: &Path) -> Result<(), String> {
    remove_folder(folder).map_err(|e| format!("an old trial: {e}"))?;
    new_folder(folder).map_err(|e| format!("its folder: {e}"))?;
    nectarlink_core::copy_database(data_dir, folder).map_err(|e| format!("the database: {e}"))?;
    match std::fs::copy(data_dir.join(SETTINGS), folder.join(SETTINGS)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(format!("the settings: {e}")),
        _ => Ok(()),
    }
}

#[cfg(unix)]
fn new_folder(folder: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::DirBuilderExt;
    std::fs::DirBuilder::new().mode(0o700).create(folder)
}

/// In the user's own profile, which other accounts can't open.
#[cfg(not(unix))]
fn new_folder(folder: &Path) -> std::io::Result<()> {
    std::fs::create_dir(folder)
}

const SETTINGS: &str = "desktop-settings.json";

/// Runs `cmd` until it says it's ready, `limit` at most, and ends it. The error says how far it
/// came: the last of its lines, which are the names of its steps.
fn says_ready_within(mut cmd: Command, limit: Duration) -> Result<(), String> {
    use std::io::BufRead;
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    let mut child = spawn_quietly(&mut cmd).map_err(|e| format!("it doesn't start: {e}"))?;
    let (sender, lines) = std::sync::mpsc::channel();
    if let Some(out) = child.stdout.take() {
        // Ends with the program, whose end of the pipe closes.
        let _ = std::thread::Builder::new().name("trial".into()).spawn(move || {
            for line in std::io::BufReader::new(out).lines().map_while(Result::ok) {
                if sender.send(line).is_err() {
                    break;
                }
            }
        });
    }
    let deadline = Instant::now() + limit;
    let mut last = String::from("start");
    let result = loop {
        match lines.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            Ok(line) if line.trim() == crate::trial::READY => break Ok(()),
            Ok(line) if line.len() <= 32 && line.chars().all(|c| c.is_ascii_lowercase()) => last = line,
            Ok(_) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => break Err(format!("it hangs at {last}")),
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                let code = child.wait().ok().and_then(|status| status.code());
                break Err(format!("it ends at {last}, exit code {code:?}"));
            }
        }
    };
    end(child);
    result
}

/// Gives it a moment to end by itself, then ends it: `new` can't be moved while it runs.
fn end(mut child: Child) {
    for _ in 0..50 {
        if !matches!(child.try_wait(), Ok(None)) {
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// Starts `cmd` with no window, and without Windows' own message over the user's work when a
/// file is missing or it crashes.
#[cfg(windows)]
#[allow(unsafe_code)]
fn spawn_quietly(cmd: &mut Command) -> std::io::Result<Child> {
    use windows::Win32::System::Diagnostics::Debug::{
        SEM_FAILCRITICALERRORS, SEM_NOGPFAULTERRORBOX, SetErrorMode,
    };
    cmd.creation_flags(CREATE_NO_WINDOW);
    // A program takes over the mode of the one that starts it.
    // SAFETY: no pointers; it's set back right after.
    let before = unsafe { SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX) };
    let child = cmd.spawn();
    // SAFETY: as above.
    unsafe { SetErrorMode(before) };
    child
}

#[cfg(not(windows))]
fn spawn_quietly(cmd: &mut Command) -> std::io::Result<Child> {
    cmd.spawn()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_result_from_after_asking_counts() {
        let last = |outcome, at| result::Last { from: "0.1.9".into(), to: "0.2.0".into(), outcome, at };
        let before = last(Outcome::Unpacked, 5);
        assert_eq!(progress(Some(&before), Some(before.clone())), Progress::Waiting);
        assert_eq!(progress(None, None), Progress::Waiting);
        let unpacked = progress(Some(&before), Some(last(Outcome::Unpacked, 9)));
        assert_eq!(unpacked, Progress::Unpacked("0.2.0".into()));
        assert_eq!(progress(None, Some(last(Outcome::Unpacking, 9))), Progress::Waiting);
        assert_eq!(progress(None, Some(last(Outcome::Installing, 9))), Progress::Installing);
        assert_eq!(progress(None, Some(last(Outcome::Check, 9))), Progress::Stopped(Outcome::Check));
    }

    #[test]
    fn the_app_only_quits_for_an_update_that_goes_on() {
        let last =
            |to: &str, outcome| Some(result::Last { from: "0.1.9".into(), to: to.into(), outcome, at: 5 });
        assert_eq!(taken("0.2.0", None), None);
        assert_eq!(taken("0.2.0", last("0.2.0", Outcome::Unpacked)), None);
        assert_eq!(taken("0.2.0", last("0.2.0", Outcome::Installing)), Some(Ok(())));
        for (now, why) in [
            (last("0.2.0", Outcome::NoAnswer), Outcome::NoAnswer),
            (last("0.2.0", Outcome::InUse), Outcome::InUse),
            (last("0.2.1", Outcome::Unpacked), Outcome::NoAnswer),
        ] {
            assert_eq!(taken("0.2.0", now), Some(Err(why)));
        }
    }

    #[test]
    fn a_copy_left_by_a_trial_goes_at_the_next_start() {
        let data = tempfile::tempdir().unwrap();
        clear_leftover(data.path());
        std::fs::create_dir(data.path().join(FOLDER)).unwrap();
        std::fs::write(data.path().join(FOLDER).join("nectarlink.db"), "chats").unwrap();
        std::fs::write(data.path().join(SETTINGS), "{}").unwrap();
        clear_leftover(data.path());
        assert!(!data.path().join(FOLDER).exists() && data.path().join(SETTINGS).exists());
    }

    #[cfg(unix)]
    mod with_a_program {
        use super::*;

        fn says(script: &str, limit: Duration) -> Result<(), String> {
            let mut cmd = Command::new("sh");
            cmd.args(["-c", script]);
            says_ready_within(cmd, limit)
        }

        #[test]
        fn a_version_that_crashes_hangs_or_is_missing_fails() {
            let long = Duration::from_secs(20);
            assert_eq!(says("echo database; echo window; echo ready", long), Ok(()));
            assert_eq!(says("echo ready; exit 3", long), Ok(()), "it did run");
            let crashed = says("echo database; exit 9", long).unwrap_err();
            assert_eq!(crashed, "it ends at database, exit code Some(9)");
            let hung = says("echo graphics; exec sleep 60", Duration::from_millis(400)).unwrap_err();
            assert_eq!(hung, "it hangs at graphics");
            // Never what it wrote itself, which could be anything.
            assert_eq!(
                says("echo 'C:/Users/me'; exit 1", long).unwrap_err(),
                "it ends at start, exit code Some(1)"
            );
            assert!(says_ready_within(Command::new("/no/such/program"), long).is_err());
        }

        #[test]
        fn it_gets_a_copy_of_the_data_that_goes_afterwards() {
            use std::os::unix::fs::PermissionsExt;
            let data = tempfile::tempdir().unwrap();
            std::fs::write(data.path().join(SETTINGS), "{}").unwrap();
            // Left by one that was cut off.
            std::fs::create_dir(data.path().join(FOLDER)).unwrap();
            let program = data.path().join("new-version");
            let seen = data.path().join("seen");
            let script = format!(
                "#!/bin/sh\n[ \"$1 $2\" = '--trial --data-dir' ] && ls \"$3\" > '{}' && echo x > \"$3/{SETTINGS}\" && echo ready\n",
                seen.display()
            );
            std::fs::write(&program, script).unwrap();
            std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
            assert!(runs_here(&program, data.path()));
            assert_eq!(std::fs::read_to_string(seen).unwrap().trim(), SETTINGS);
            assert_eq!(std::fs::read_to_string(data.path().join(SETTINGS)).unwrap(), "{}");
            assert!(!data.path().join(FOLDER).exists());
        }
    }
}
