// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Stands in for the app in the test of whole updates (`scripts/test-updater.ps1`): it's installed
//! as `nectarlink-desktop.exe` by the real setup and updated by the real updater, and behaves as
//! `behaviour.txt` beside it says: `trial=ok|crash|hang|database`, `run=ok|crash|hang|once|without-core|saves` (`once`: the first start
//! gets ready and crashes, the others hang; `saves`: asked to quit, it takes 25 seconds to save) and
//! `data=0|10|1` (the answer to `--can-use-data`).
//!
//! `--update`, `--go-back <version>` and `--sign <channel> <feed>` are the test's own: the first two
//! do what **Update** and **Go back** do.

#[cfg(not(all(windows, feature = "test-feed")))]
fn main() {}

#[cfg(all(windows, feature = "test-feed"))]
fn main() -> std::process::ExitCode {
    fake::main()
}

#[cfg(all(windows, feature = "test-feed"))]
mod fake {
    use std::{
        path::{Path, PathBuf},
        process::{Command, ExitCode, Stdio},
        time::{Duration, Instant},
    };

    use nectarlink_update::{
        installed,
        open::{OPEN_ARG, UPDATED_ARG},
        previous,
        result::{self, Outcome},
        service, shared, swap, tasks, test_feed, watch,
        win::{scope, update_off},
    };

    fn dir() -> PathBuf {
        std::env::current_exe().unwrap().parent().unwrap().to_owned()
    }

    fn behaviour(of: &str) -> String {
        let all = std::fs::read_to_string(dir().join("behaviour.txt")).unwrap_or_default();
        let found = all.lines().find_map(|line| line.split_once('=').filter(|(name, _)| *name == of));
        found.map_or_else(String::new, |(_, value)| value.trim().to_owned())
    }

    fn version() -> String {
        std::fs::read_to_string(dir().join("version.txt")).unwrap_or_default().trim().to_owned()
    }

    // The updater goes on after this ended, as after the app.
    #[allow(clippy::zombie_processes)]
    pub fn main() -> ExitCode {
        let args: Vec<String> = std::env::args().skip(1).collect();
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        match args.as_slice() {
            ["--sign", channel, feed] => {
                test_feed::sign(channel, &std::fs::read_to_string(feed).unwrap()).unwrap();
                ExitCode::SUCCESS
            }
            ["--trial", "--data-dir", data] => trial(Path::new(data)),
            ["--can-use-data"] => ExitCode::from(behaviour("data").parse().unwrap_or(0)),
            ["--uninstall"] => {
                // Where the app takes out this account's entries, or leaves them.
                let left = scope::own_copy_beside().map_or("nothing".into(), |own| own.display().to_string());
                std::fs::write(watch::data_dir().unwrap().join("uninstalled.txt"), left).unwrap();
                ExitCode::SUCCESS
            }
            ["--quit", ..] => ExitCode::SUCCESS,
            // What the task of a version without the updater runs: a newer app starts the updater.
            ["--update-service"] => {
                if let Some(updater) = installed::in_use(&dir()) {
                    Command::new(updater).arg(service::SERVICE_ARG).spawn().unwrap();
                }
                ExitCode::SUCCESS
            }
            [update_off::SET_UP_ARG] => set_up_choices(),
            ["--update"] => update(),
            // What **Go back** does before the updater is started.
            ["--go-back", version] => {
                installed::go_on_at_next_sign_in(&dir()).unwrap();
                let ask = shared::Ask::GoBack((*version).to_owned(), previous::Why::Asked);
                shared::ask(&ask).unwrap();
                ExitCode::SUCCESS
            }
            _ => run(&args),
        }
    }

    /// What setups without the updater have the app do, and wait for.
    fn set_up_choices() -> ExitCode {
        if behaviour("run") == "stuck-in-setup" {
            std::thread::sleep(Duration::from_secs(180));
        }
        if update_off::set_up().is_ok() { ExitCode::SUCCESS } else { ExitCode::FAILURE }
    }

    /// A new version may change the data it's given: only a copy, then.
    fn trial(data: &Path) -> ExitCode {
        println!("database");
        std::fs::write(data.join("data.txt"), "changed by the trial").unwrap();
        match behaviour("trial").as_str() {
            "database" => return ExitCode::FAILURE,
            "crash" => std::process::abort(),
            "hang" => std::thread::sleep(Duration::from_secs(600)),
            _ => println!("ready"),
        }
        ExitCode::SUCCESS
    }

    fn run(args: &[&str]) -> ExitCode {
        let data = watch::data_dir().unwrap();
        std::fs::create_dir_all(&data).unwrap();
        // As `starting` in the app's `updater/back.rs`.
        if installed::under_way() || watch::is_watched() {
            installed::go_on_at_next_sign_in(&dir()).unwrap();
        }
        let once = behaviour("run") == "once";
        if !once {
            // The app does this too, but the watching mustn't rely on it getting that far.
            let _ = std::fs::remove_file(data.join(watch::RAN_WELL_FILE));
        }
        let starts = std::fs::read_to_string(data.join("starts.txt")).unwrap_or_default();
        let again = starts.lines().any(|line| line.starts_with(&format!("{} ", version())));
        let line = format!("{} {}\n", version(), args.join(" "));
        let _ = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(data.join("starts.txt"))
            .and_then(|mut file| std::io::Write::write_all(&mut file, line.as_bytes()));
        match behaviour("run").as_str() {
            "crash" => {
                std::thread::sleep(Duration::from_secs(1));
                return ExitCode::from(3);
            }
            "hang" => {}
            "once" if again => {}
            "once" => {
                std::fs::write(data.join(watch::RAN_WELL_FILE), watch::says(&version(), true)).unwrap();
                std::thread::sleep(Duration::from_secs(1));
                return ExitCode::from(3);
            }
            "without-core" => {
                std::fs::write(data.join(watch::RAN_WELL_FILE), watch::says(&version(), false)).unwrap();
            }
            _ => std::fs::write(data.join(watch::RAN_WELL_FILE), version()).unwrap(),
        }
        if behaviour("run") == "saves" {
            return save_when_asked(&data);
        }
        // Until setup or the updater ends it, or the test.
        std::thread::sleep(Duration::from_secs(1200));
        ExitCode::SUCCESS
    }

    /// Quits when it's asked to, as the app does (its `win/setup_asks.rs`), and has a recording to
    /// save first.
    #[allow(unsafe_code)]
    fn save_when_asked(data: &Path) -> ExitCode {
        use windows::{
            Win32::System::Threading::{CreateEventW, INFINITE, WaitForSingleObject},
            core::HSTRING,
        };
        let name = HSTRING::from(format!("{}.Update.0", scope::events()));
        // SAFETY: a valid name; the event goes with this program.
        let asked = unsafe { CreateEventW(None, false, false, &name) }.unwrap();
        std::fs::write(data.join("recording.txt"), "recording").unwrap();
        // SAFETY: a live event handle.
        unsafe { WaitForSingleObject(asked, INFINITE) };
        std::thread::sleep(Duration::from_secs(25));
        std::fs::write(data.join("recording.txt"), "saved").unwrap();
        ExitCode::SUCCESS
    }

    /// The app's part of an update, as `desktop/app/src/updater/trial.rs` and `handover.rs` do it.
    // The updater outlives this program: it opens the app again.
    #[allow(clippy::zombie_processes)]
    fn update() -> ExitCode {
        let dir = dir();
        let before = result::last(&dir);
        assert!(tasks::start(tasks::UPDATE), "the task doesn't start");
        let since = Instant::now();
        let to = loop {
            assert!(since.elapsed() < Duration::from_secs(120), "nothing was unpacked");
            std::thread::sleep(Duration::from_millis(300));
            let Some(now) = result::last(&dir).filter(|now| Some(now) != before.as_ref()) else { continue };
            match now.outcome {
                Outcome::Unpacked => break now.to,
                Outcome::Unpacking => {}
                stopped => {
                    println!("stopped: {stopped:?}");
                    return ExitCode::from(2);
                }
            }
        };
        let runs = passes_its_trial(&dir.join(swap::NEW).join(swap::APP_EXE));
        println!("the trial of {to}: {runs}");
        if runs {
            let updater = installed::updater(&dir).unwrap();
            let opener = [OPEN_ARG.to_owned(), std::process::id().to_string()];
            // With no pipe of the test's, which would wait for the app it opens to end.
            Command::new(updater)
                .args(opener)
                .current_dir(std::env::temp_dir())
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .unwrap();
        }
        let answer = if runs { shared::Answer::Runs } else { shared::Answer::DoesntRun };
        std::fs::write(shared::trial_file(), shared::trial_answer(&to, answer)).unwrap();
        println!("the app comes back with {UPDATED_ARG}");
        ExitCode::SUCCESS
    }

    fn passes_its_trial(exe: &Path) -> bool {
        let data = watch::data_dir().unwrap();
        let copy = data.join("trial");
        std::fs::create_dir_all(&copy).unwrap();
        std::fs::copy(data.join("data.txt"), copy.join("data.txt")).unwrap();
        let child = Command::new(exe)
            .args(["--trial", "--data-dir"])
            .arg(&copy)
            .current_dir(std::env::temp_dir())
            .stdout(Stdio::piped())
            .spawn();
        let passed = child.is_ok_and(|mut child| {
            let since = Instant::now();
            while matches!(child.try_wait(), Ok(None)) && since.elapsed() < Duration::from_secs(8) {
                std::thread::sleep(Duration::from_millis(100));
            }
            let _ = child.kill();
            let said = child.wait_with_output().map(|out| String::from_utf8_lossy(&out.stdout).into_owned());
            said.is_ok_and(|said| said.lines().any(|line| line == "ready"))
        });
        let _ = std::fs::remove_dir_all(copy);
        passed
    }
}
