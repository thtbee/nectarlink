// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Starts the app's part that shows an administrator prompt on a phone
//! (`desktop/app/src/win/secure_desktop_service.rs`), as SYSTEM, for the task
//! [`tasks::PROMPTS`](crate::tasks::PROMPTS). The task is only there where a phone was let in.
//!
//! The task runs the updater and not the app, as the app in the install folder may be another
//! version: one that's half swapped, or an older one after going back. An older one ignores what it
//! doesn't know and would open its window as SYSTEM. So the app is only started when nothing is
//! being swapped and it says in its own file that it knows this ([`MARK`]). The updater in use may
//! be older too: it does nothing with an argument it doesn't know.

#[cfg(any(windows, test))]
use std::io::{self, Read};

/// What the task runs the updater with. Never change it: the task stays through updates.
pub const PROMPTS_ARG: &str = "--administrator-prompts";
/// What the updater runs the app with.
pub const BROKER_ARG: &str = "--secure-desktop-broker";
/// In the app's file when it knows [`BROKER_ARG`]. A version that would do something else with that
/// needs another mark.
pub const MARK: &[u8] = b"nectarlink-knows:secure-desktop-broker:1";

/// Whether the program has [`MARK`] in it.
#[cfg(any(windows, test))]
fn has_mark(mut program: impl Read) -> io::Result<bool> {
    let mut buf = vec![0u8; 1 << 20];
    let mut kept = 0;
    loop {
        let read = program.read(&mut buf[kept..])?;
        if read == 0 {
            return Ok(false);
        }
        let end = kept + read;
        if buf[..end].windows(MARK.len()).any(|part| part == MARK) {
            return Ok(true);
        }
        // It may lie across two reads.
        kept = end.min(MARK.len() - 1);
        buf.copy_within(end - kept..end, 0);
    }
}

/// `--administrator-prompts`, the task's job.
#[cfg(windows)]
pub fn run() -> std::process::ExitCode {
    use std::{
        process::ExitCode,
        time::{Duration, Instant},
    };

    /// The task runs once at a time, so ending no sooner limits how often anyone can start it.
    const AT_LEAST: Duration = Duration::from_secs(3);

    let started = Instant::now();
    let done = start_app();
    std::thread::sleep(AT_LEAST.saturating_sub(started.elapsed()));
    if done { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}

#[cfg(windows)]
fn start_app() -> bool {
    use std::{os::windows::process::CommandExt, process::Stdio};

    use crate::{
        installed,
        swap::APP_EXE,
        win::{permissions::exe_is_admin_only, process::start_quietly},
    };
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    let Some(dir) = installed::own_folder() else { return false };
    let app = dir.join(APP_EXE);
    let knows = || std::fs::File::open(&app).and_then(has_mark).unwrap_or(false);
    // Looked at again at the end: a swap may have begun while the file was read.
    if installed::under_way() || !exe_is_admin_only(&app) || !knows() || installed::under_way() {
        return false;
    }
    let mut cmd = std::process::Command::new(&app);
    cmd.arg(BROKER_ARG).current_dir(&dir).creation_flags(CREATE_NO_WINDOW);
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    start_quietly(&mut cmd).and_then(|mut app| app.wait()).is_ok_and(|status| status.success())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Gives a little at a time, as a file may.
    struct Slowly<'a>(&'a [u8], usize);

    impl Read for Slowly<'_> {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            let n = self.1.min(buf.len()).min(self.0.len());
            buf[..n].copy_from_slice(&self.0[..n]);
            self.0 = &self.0[n..];
            Ok(n)
        }
    }

    #[test]
    fn only_an_app_that_says_it_knows_is_started() {
        assert!(!has_mark(&b""[..]).unwrap());
        // The argument alone, which any version could have somewhere, says nothing.
        assert!(!has_mark(BROKER_ARG.as_bytes()).unwrap());
        assert!(!has_mark(&MARK[1..]).unwrap() && !has_mark(&MARK[..MARK.len() - 1]).unwrap());
        let program = [&[0u8; 5000][..], MARK, &[7u8; 5000][..]].concat();
        assert!(has_mark(&program[..]).unwrap());
        // However the reads fall.
        for step in [1, 7, MARK.len(), 4096] {
            assert!(has_mark(Slowly(&program, step)).unwrap(), "{step}");
            assert!(!has_mark(Slowly(&program[..5000 + MARK.len() - 1], step)).unwrap(), "{step}");
        }
        // Across the end of the buffer.
        let far = [&vec![0u8; (1 << 20) - 3][..], MARK].concat();
        assert!(has_mark(&far[..]).unwrap());
    }

    #[test]
    fn what_a_task_from_an_earlier_version_uses_stays_the_same() {
        assert_eq!(PROMPTS_ARG, "--administrator-prompts");
        assert_eq!(BROKER_ARG, "--secure-desktop-broker");
        assert_eq!(MARK, b"nectarlink-knows:secure-desktop-broker:1");
        assert_eq!(crate::tasks::PROMPTS, "Nectarlink Secure Desktop");
    }
}
