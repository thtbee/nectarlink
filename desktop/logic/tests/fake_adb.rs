// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Runs adb commands against a program that stands in for adb: this one, started again with
//! the arguments adb gets. It has no test harness, which would read those as its own; every
//! check runs one after the other from `main`.

use std::{
    path::{Path, PathBuf},
    process::ExitCode,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use nectarlink_desktop_logic::adb_command::{Control, Ended, MAX_BYTES, Output, full_args, parse, run};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("-H") => return adb(&args),
        Some("--beat") => beat(Path::new(&args[1])),
        // `cargo test -- --list` and the like: there's only the one test.
        Some("--list") => return ExitCode::SUCCESS,
        _ => {}
    }
    let checks: &[(&str, fn())] = &[
        ("arguments_arrive_as_they_were_typed", arguments_arrive_as_they_were_typed),
        ("both_streams_and_the_exit_code_come_back", both_streams_and_the_exit_code_come_back),
        ("the_environment_names_no_other_device", the_environment_names_no_other_device),
        ("stop_ends_it_and_what_it_started", stop_ends_it_and_what_it_started),
        ("an_end_takes_what_it_started_along", an_end_takes_what_it_started_along),
        ("endless_output_stays_bounded", endless_output_stays_bounded),
        ("one_stopped_before_it_starts_never_runs", one_stopped_before_it_starts_never_runs),
        ("a_list_runs_on_until_its_stopped", a_list_runs_on_until_its_stopped),
        ("a_program_that_isnt_there_is_an_error", a_program_that_isnt_there_is_an_error),
    ];
    for (name, check) in checks {
        check();
        println!("fake_adb::{name} ... ok");
    }
    ExitCode::SUCCESS
}

// ---- The stand-in ----

/// What it does is the command after `-H <ip> -P <port> -t <number>`.
fn adb(args: &[String]) -> ExitCode {
    let command: Vec<&str> = args[6..].iter().map(String::as_str).collect();
    match command[..] {
        ["shell", "fail"] => {
            println!("to stdout");
            eprintln!("to stderr");
            return ExitCode::from(7);
        }
        ["shell", "env"] => {
            for name in ["ANDROID_SERIAL", "ADB_SERVER_SOCKET", "ADB_INSTALL_DEFAULT_INCREMENTAL"] {
                println!("{name}={}", std::env::var(name).unwrap_or_default());
            }
        }
        ["shell", "flood"] => loop {
            println!("\u{1b}[32mI/Tag\u{1b}[0m a line of logcat that goes on and on and on");
        },
        ["push", file, "stay"] => {
            start_beating(file);
            loop {
                std::thread::sleep(Duration::from_secs(60));
            }
        }
        ["push", file, "leave"] => start_beating(file),
        _ => args.iter().for_each(|arg| println!("{arg:?}")),
    }
    ExitCode::SUCCESS
}

/// Left running on purpose: whoever ran this has to end it.
#[allow(clippy::zombie_processes)]
fn start_beating(file: &str) {
    std::process::Command::new(std::env::current_exe().unwrap()).args(["--beat", file]).spawn().unwrap();
    while !Path::new(file).exists() {
        std::thread::sleep(Duration::from_millis(5));
    }
    println!("beating");
}

/// Writes to `file` for as long as it lives, a minute at most.
fn beat(file: &Path) -> ! {
    let until = Instant::now() + Duration::from_secs(60);
    let mut n = 0u64;
    while Instant::now() < until {
        n += 1;
        let _ = std::fs::write(file, n.to_string());
        std::thread::sleep(Duration::from_millis(10));
    }
    std::process::exit(0)
}

// ---- The checks ----

const SERVER: &str = "127.0.0.1:5037";

fn args_for(line: &str) -> Vec<String> {
    let command = parse(line, cfg!(windows)).unwrap_or_else(|e| panic!("{line}: {e:?}"));
    full_args(SERVER.parse().unwrap(), 12, &command)
}

/// Runs `args` and returns how it ended, with all it printed.
fn finish(args: &[String], control: &Control) -> (Ended, String) {
    let output = Arc::new(Mutex::new(Output::default()));
    let into = output.clone();
    let ended = run(&std::env::current_exe().unwrap(), args, &std::env::temp_dir(), control, move |bytes| {
        into.lock().unwrap().push(bytes)
    })
    .unwrap();
    let text = output.lock().unwrap().text().to_owned();
    (ended, text)
}

fn arguments_arrive_as_they_were_typed() {
    let mut lines = vec![
        "shell getprop ro.product.model",
        r#"shell echo "a  b" 'c' \"d\" \\ | grep -c $HOME; x=`id` & echo %PATH% ^& > /sdcard/ü"#,
        r#"shell am start -d "http://x/?a=1&b=2" "#,
        "shell ls '/sdcard/日本 語/🙂'",
        r"exec-out cat 'C:\a\\'",
        "logcat -d -s Tag:V *:S",
    ];
    if cfg!(windows) {
        lines.push(r#"push "C:\Users\José\My files\日本.txt" "/sdcard/a b/""#);
        lines.push(r#"pull /sdcard/DCIM "D:\My photos\""#);
        lines.push(r"install C:\O'Brien\100%.apk");
    } else {
        lines.push(r#"push '/home/José/My "files"/日本.txt' /sdcard/a\ b/"#);
    }
    for line in lines {
        let args = args_for(line);
        let expected: String = args.iter().map(|arg| format!("{arg:?}\n")).collect();
        let (ended, printed) = finish(&args, &Control::default());
        assert_eq!(ended, Ended::Exit(Some(0)), "{line}");
        assert_eq!(printed, expected, "{line}");
    }
}

fn both_streams_and_the_exit_code_come_back() {
    let (ended, printed) = finish(&args_for("shell fail"), &Control::default());
    assert_eq!(ended, Ended::Exit(Some(7)));
    assert_eq!(printed, "to stdout\nto stderr\n");
}

fn the_environment_names_no_other_device() {
    // Whatever this was started with, adb gets none of it.
    let (_, printed) = finish(&args_for("shell env"), &Control::default());
    assert_eq!(printed, "ANDROID_SERIAL=\nADB_SERVER_SOCKET=\nADB_INSTALL_DEFAULT_INCREMENTAL=0\n");
}

/// A path with no spaces or quotes in the way of `push`.
fn beat_file(dir: &Path) -> PathBuf {
    dir.join("beat")
}

fn push(file: &Path, then: &str) -> Vec<String> {
    let mut args = args_for("push x x");
    let end = args.len() - 2;
    args.truncate(end);
    args.extend([file.to_str().unwrap().to_owned(), then.to_owned()]);
    args
}

/// Whether something still writes to `file`, once what was under way has settled.
fn beats(file: &Path) -> bool {
    std::thread::sleep(Duration::from_millis(200));
    let before = std::fs::read_to_string(file).unwrap_or_default();
    std::thread::sleep(Duration::from_millis(400));
    std::fs::read_to_string(file).unwrap_or_default() != before
}

/// Whether something writes to `file`, given time: a busy machine can hold it up for longer
/// than [`beats`] looks.
fn starts_to_beat(file: &Path) -> bool {
    let until = Instant::now() + Duration::from_secs(20);
    let read = || std::fs::read_to_string(file).ok().filter(|n| !n.is_empty());
    let mut first = None;
    while Instant::now() < until {
        match (&first, read()) {
            (None, n) => first = n,
            (Some(before), Some(now)) if *before != now => return true,
            _ => {}
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    false
}

fn stop_ends_it_and_what_it_started() {
    let dir = tempfile::tempdir().unwrap();
    let file = beat_file(dir.path());
    let control = Arc::new(Control::default());
    let stopper = {
        let (control, file) = (control.clone(), file.clone());
        std::thread::spawn(move || {
            let until = Instant::now() + Duration::from_secs(30);
            while !file.exists() && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(5));
            }
            let ran = starts_to_beat(&file);
            control.stop();
            (ran, Instant::now())
        })
    };
    let (ended, _) = finish(&push(&file, "stay"), &control);
    let (ran, stopped) = stopper.join().unwrap();
    let took = stopped.elapsed();
    assert!(ran, "it runs, and so does what it started");
    assert_eq!(ended, Ended::Stopped);
    assert!(took < Duration::from_secs(5), "{took:?}");
    assert!(!beats(&file), "what it started goes on");
}

fn an_end_takes_what_it_started_along() {
    let dir = tempfile::tempdir().unwrap();
    let file = beat_file(dir.path());
    let started = Instant::now();
    let (ended, printed) = finish(&push(&file, "leave"), &Control::default());
    assert_eq!((ended, printed.as_str()), (Ended::Exit(Some(0)), "beating\n"));
    assert!(started.elapsed() < Duration::from_secs(30), "it waited for what was left");
    assert!(!beats(&file), "something was left running");
}

fn endless_output_stays_bounded() {
    let output = Arc::new(Mutex::new(Output::default()));
    let control = Arc::new(Control::default());
    let into = output.clone();
    let most = Arc::new(Mutex::new((0usize, 0usize)));
    let seen = most.clone();
    let running = {
        let control = control.clone();
        std::thread::spawn(move || {
            run(
                &std::env::current_exe().unwrap(),
                &args_for("shell flood"),
                &std::env::temp_dir(),
                &control,
                move |bytes| {
                    let mut output = into.lock().unwrap();
                    output.push(bytes);
                    let mut seen = seen.lock().unwrap();
                    seen.0 += bytes.len();
                    seen.1 = seen.1.max(output.text().len());
                },
            )
        })
    };
    // Until several times what's kept has gone through.
    let until = Instant::now() + Duration::from_secs(60);
    while most.lock().unwrap().0 < 4 * MAX_BYTES && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(10));
    }
    control.stop();
    assert_eq!(running.join().unwrap().unwrap(), Ended::Stopped);
    let (printed, kept) = *most.lock().unwrap();
    assert!(printed >= 4 * MAX_BYTES, "{printed}");
    assert!(kept <= MAX_BYTES + 128 * 1024, "{kept}");
    let output = output.lock().unwrap();
    assert!(output.is_cut());
    assert!(!output.text().contains('\u{1b}'));
}

fn one_stopped_before_it_starts_never_runs() {
    let control = Control::default();
    control.stop();
    assert_eq!(finish(&args_for("shell flood"), &control), (Ended::Stopped, String::new()));
}

/// One control for all the commands of a list, one after another.
fn a_list_runs_on_until_its_stopped() {
    let control = Control::default();
    for _ in 0..2 {
        assert_eq!(finish(&args_for("shell fail"), &control).0, Ended::Exit(Some(7)));
    }
    control.stop();
    assert_eq!(finish(&args_for("shell fail"), &control), (Ended::Stopped, String::new()));
}

fn a_program_that_isnt_there_is_an_error() {
    let missing = std::env::temp_dir().join("no-such-adb-anywhere");
    let result = run(&missing, &args_for("shell id"), &std::env::temp_dir(), &Control::default(), |_| {});
    assert_eq!(result.unwrap_err().kind(), std::io::ErrorKind::NotFound);
}
