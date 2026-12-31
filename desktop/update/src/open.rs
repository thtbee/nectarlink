// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Opening the app again after an update, as the user, and watching a new version from then on
//! ([`crate::watch`]). The app starts this and quits: setup doesn't know which accounts had it open.

use std::{
    path::Path,
    process::{Command, ExitCode},
    time::Duration,
};

use windows::Win32::{
    Foundation::CloseHandle,
    System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject},
};

use crate::{installed, result, swap::APP_EXE, watch::Awake};

/// `--open <process ID of the app> [--shown]`.
pub const OPEN_ARG: &str = "--open";
/// Opens its window, as the user asked for the update, rather than start in the tray.
pub const SHOWN_ARG: &str = "--shown";
/// What the new version gets, so it says that it was updated.
pub const UPDATED_ARG: &str = "--updated";

/// Whatever became of the update by then: the app comes back.
const LONGEST: Duration = Duration::from_secs(15 * 60);
/// The app saves and closes its connections, for up to 10 seconds.
const QUITS_WITHIN: u32 = 30_000;

pub fn run(app: u32, shown: bool) -> ExitCode {
    let Some(dir) = installed::own_folder() else { return ExitCode::FAILURE };
    wait_for_the_update(&dir);
    wait_for_the_files();
    wait_for_the_app(app);
    crate::watch::open_and_watch(&dir, shown)
}

/// Until the updater or setup says how it ended.
fn wait_for_the_update(dir: &Path) {
    // Automatic updates run when nobody is there, which is also when a PC goes to sleep.
    let mut started = Awake::start();
    let last = result::last_so_far(dir);
    let log = dir.join("update.log");
    let before = std::fs::metadata(&log).map_or(0, |meta| meta.len()) as usize;
    while started.elapsed() < LONGEST {
        if result::ended_since(last.as_ref(), result::last(dir)).is_some() {
            return;
        }
        if std::fs::read(&log).is_ok_and(|text| result::setup_is_over(&text, before)) {
            return;
        }
        std::thread::sleep(Duration::from_secs(1));
    }
}

/// While files are still being swapped, by the task that finishes what was cut off, the app would
/// start with half of each version. Not for ever: a file may be held for long.
fn wait_for_the_files() {
    const LONGEST: Duration = Duration::from_secs(5 * 60);
    let mut started = Awake::start();
    while installed::under_way() && started.elapsed() < LONGEST {
        std::thread::sleep(Duration::from_secs(1));
    }
}

/// Until the copy that started this has quit: any sooner, the new one would find it still there
/// and leave it to that.
#[allow(unsafe_code)]
fn wait_for_the_app(pid: u32) {
    // SAFETY: plain call. It fails when the process is gone, as it should be.
    let Ok(process) = (unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, pid) }) else { return };
    // SAFETY: a live handle, closed once.
    unsafe {
        WaitForSingleObject(process, QUITS_WITHIN);
        let _ = CloseHandle(process);
    }
}

/// The app in `dir`, to be started.
pub(crate) fn app_in(dir: &Path, shown: bool) -> Command {
    let mut cmd = Command::new(dir.join(APP_EXE));
    if !shown {
        cmd.arg("--minimized");
    }
    cmd.arg(UPDATED_ARG).current_dir(dir);
    cmd
}
