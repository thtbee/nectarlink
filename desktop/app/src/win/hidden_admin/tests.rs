// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::{super::stuck_pointer::kind_of, *};

const HIDDEN_ADMIN: Front = Front { shown: false, elevated: Some(true), program_shown: false };
const AT: Option<(i32, i32)> = Some((900, 500));

#[test]
fn only_an_administrator_program_nobody_sees_loses_the_focus() {
    assert!(blocks_unseen(HIDDEN_ADMIN, false));
    // A window the user opened, or a hidden one of a program that shows another.
    assert!(!blocks_unseen(Front { shown: true, ..HIDDEN_ADMIN }, false));
    assert!(!blocks_unseen(Front { program_shown: true, ..HIDDEN_ADMIN }, false));
    // An ordinary program takes input; one that can't be asked is left alone.
    assert!(!blocks_unseen(Front { elevated: Some(false), ..HIDDEN_ADMIN }, false));
    assert!(!blocks_unseen(Front { elevated: None, ..HIDDEN_ADMIN }, false));
    // As administrator, this app's input gets through.
    assert!(!blocks_unseen(HIDDEN_ADMIN, true));
}

#[test]
fn an_administrators_window_that_shows_is_told_of() {
    let shown = Front { shown: true, elevated: Some(true), program_shown: true };
    assert!(blocks_shown(shown, false));
    assert!(!blocks_shown(shown, true), "as administrator, this app's input gets through");
    assert!(!blocks_shown(Front { elevated: Some(false), ..shown }, false));
    assert!(!blocks_shown(Front { elevated: None, ..shown }, false));
    assert!(!blocks_shown(HIDDEN_ADMIN, false), "that one loses the focus instead");
    // Never both.
    assert!(!blocks_unseen(shown, false));

    let start = Instant::now();
    assert!(may_tell(start));
    assert!(!may_tell(start + TELL_EVERY / 2));
    assert!(may_tell(start + TELL_EVERY));
}

/// Input every 100 ms, `looks` times from `start`; the milliseconds at which a try was due.
fn tries(
    gate: &mut Gate,
    start: Instant,
    looks: u32,
    blocker: impl Fn(u32) -> Option<isize>,
    at: impl Fn(u32) -> Option<(i32, i32)>,
) -> Vec<u128> {
    (0..looks)
        .filter(|&n| gate.look(blocker(n), at(n), FOR, start + LOOK_EVERY * n))
        .map(|n| (LOOK_EVERY * n).as_millis())
        .collect()
}

#[test]
fn it_tries_after_a_third_of_a_second_and_three_times_a_minute() {
    let start = Instant::now();
    let due = tries(&mut Gate::new(), start, 600, |_| Some(1), |_| AT);
    assert_eq!(due, [300, 20_300, 40_300]);
    // The pointer's place not being known changes nothing.
    assert_eq!(tries(&mut Gate::new(), start, 8, |_| Some(1), |_| None), [300]);
}

#[test]
fn a_program_that_just_started_has_a_second_to_show_its_window() {
    assert_eq!(wait_for(Some(NEW)), FOR);
    assert_eq!(wait_for(Some(NEW - Duration::from_millis(1))), FOR_NEW);
    // One whose age can't be told may be starting.
    assert_eq!(wait_for(None), FOR_NEW);
    let start = Instant::now();
    let mut gate = Gate::new();
    let due: Vec<u32> =
        (0..15).filter(|&n| gate.look(Some(1), AT, FOR_NEW, start + LOOK_EVERY * n)).collect();
    assert_eq!(due, [10]);
}

#[test]
fn a_programs_age_is_read() {
    // SAFETY: a plain query.
    let shell = unsafe { GetShellWindow() };
    if !shell.is_invalid() {
        assert!(program_age(shell).is_some_and(|age| age > Duration::ZERO));
    }
    assert_eq!(program_age(HWND::default()), None);
}

#[test]
fn input_that_gets_through_is_left_alone() {
    let start = Instant::now();
    assert!(tries(&mut Gate::new(), start, 100, |_| None, |_| AT).is_empty());
    // The pointer moves.
    assert!(tries(&mut Gate::new(), start, 100, |_| Some(1), |n| Some((n as i32, 500))).is_empty());
    // The focus passes from one window to the next, each for less than that.
    assert!(tries(&mut Gate::new(), start, 100, |n| Some((n / 3) as isize), |_| AT).is_empty());
}

#[test]
fn a_pause_starts_over() {
    let start = Instant::now();
    let mut gate = Gate::new();
    assert!(!gate.look(Some(1), AT, FOR, start));
    let later = start + PAUSE + Duration::from_secs(1);
    assert!(!gate.look(Some(1), AT, FOR, later));
    assert!(gate.look(Some(1), AT, FOR, later + FOR));
}

#[test]
fn it_looks_ten_times_a_second() {
    let start = Instant::now();
    let mut gate = Gate::new();
    assert!(gate.look_due(start));
    gate.look(None, AT, FOR, start);
    assert!(!gate.look_due(start + LOOK_EVERY / 2));
    assert!(gate.look_due(start + LOOK_EVERY));
}

/// The real thing, for a Windows runner that's thrown away after, with a desktop
/// whose user is an administrator without UAC (GitHub's are). It makes the
/// runner like a PC with every window closed. It starts this test program
/// twice more: as administrator, holding the focus with a hidden window, and
/// with an ordinary program's rights, sending movements and taking the focus.
mod on_a_runner {
    use std::{
        path::{Path, PathBuf},
        process::Command,
    };

    use windows::{
        Win32::{
            Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0},
            Security::{
                Authorization::ConvertStringSidToSidW, CreateRestrictedToken, GetLengthSid, LUA_TOKEN, PSID,
                SID_AND_ATTRIBUTES, SetTokenInformation, TOKEN_ADJUST_DEFAULT, TOKEN_ASSIGN_PRIMARY,
                TOKEN_DUPLICATE, TOKEN_MANDATORY_LABEL, TOKEN_QUERY, TokenIntegrityLevel,
            },
            System::Threading::{
                CreateProcessAsUserW, GetCurrentProcess, GetExitCodeProcess, OpenProcessToken,
                PROCESS_CREATION_FLAGS, PROCESS_INFORMATION, STARTUPINFOW, WaitForSingleObject,
            },
        },
        core::{HSTRING, PWSTR},
    };

    use super::*;

    /// The folder the three share, set only for the two it starts.
    const FOLDER: &str = "NECTARLINK_TEST_HIDDEN_ADMIN";
    /// `SE_GROUP_INTEGRITY`.
    const INTEGRITY: u32 = 0x20;

    fn folder() -> Option<PathBuf> {
        std::env::var_os(FOLDER).map(PathBuf::from)
    }

    /// This test program's arguments that run only `test`.
    fn only(test: &str) -> String {
        let (_, module) = module_path!().split_once("::").expect("a module of the crate");
        format!("--exact {module}::{test} --ignored --nocapture --test-threads 1")
    }

    fn wait_for(file: &Path) {
        let until = Instant::now() + Duration::from_secs(60);
        while !file.exists() {
            assert!(Instant::now() < until, "{} didn't come", file.display());
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    #[test]
    #[ignore = "takes the focus and moves the pointer; needs an administrator without UAC and a desktop"]
    fn a_hidden_administrator_window_gives_the_focus_back() {
        use std::os::windows::process::CommandExt;

        // It closes Explorer, hides every window and changes two settings of Windows.
        assert!(std::env::var_os("CI").is_some(), "only for a machine that's thrown away after");
        assert!(super::super::super::elevated::is_elevated(), "run this as administrator");
        let folder = std::env::temp_dir().join(format!("nectarlink-hidden-admin-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let program = std::env::current_exe().unwrap();
        // SAFETY: this test is run by itself, so no other thread reads the
        // environment now. `CreateProcessAsUserW` below passes it on.
        unsafe { std::env::set_var(FOLDER, &folder) };

        ordinary_shell();
        set_lock_timeout(200_000).unwrap();
        hide_every_window();
        // Ours runs first, as NectarLink does: Windows lets a program just started do more.
        let ours = start_with_ordinary_rights(&program, &only("part_that_takes_it_back"));
        wait_for(&folder.join("ready"));
        let mut holder = Command::new(&program).raw_arg(only("part_that_holds_the_focus")).spawn().unwrap();
        wait_for(&folder.join("held"));
        let code = exit_code(ours);
        std::fs::write(folder.join("done"), "").unwrap();
        let held = holder.wait().unwrap();
        let said = std::fs::read_to_string(folder.join("said")).unwrap_or_default();
        let _ = std::fs::remove_dir_all(&folder);

        println!("{said}");
        assert!(held.success(), "the hidden window didn't get the focus");
        assert_eq!(code, 0, "{said}");
    }

    #[test]
    #[ignore = "a part of a_hidden_administrator_window_gives_the_focus_back"]
    fn part_that_holds_the_focus() {
        let Some(folder) = folder() else { return };
        // SAFETY: a hidden window of a system class, on this thread until the
        // test program ends.
        unsafe {
            let own = CreateWindowExW(
                WS_EX_TOOLWINDOW,
                w!("STATIC"),
                PCWSTR::null(),
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                None,
                None,
            )
            .unwrap();
            let _ = SetForegroundWindow(own);
            assert!(GetForegroundWindow() == own, "Windows didn't give the hidden window the focus");
            // The user was at the PC a moment ago: the foreground lock counts from here.
            super::super::super::input::move_relative(5.0, 5.0);
            std::thread::sleep(Duration::from_millis(200));
            std::fs::write(folder.join("held"), "").unwrap();
            let until = Instant::now() + Duration::from_secs(90);
            let mut message = MSG::default();
            while !folder.join("done").exists() && Instant::now() < until {
                while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                    DispatchMessageW(&message);
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        }
    }

    #[test]
    #[ignore = "a part of a_hidden_administrator_window_gives_the_focus_back"]
    fn part_that_takes_it_back() {
        let Some(folder) = folder() else { return };
        // It had windows, and the focus, before.
        for _ in 0..3 {
            through_own_window();
            std::thread::sleep(Duration::from_secs(2));
        }
        std::thread::sleep(Duration::from_secs(10));
        std::fs::write(folder.join("ready"), "").unwrap();
        wait_for(&folder.join("held"));
        std::thread::sleep(Duration::from_secs(5));
        // SAFETY: a plain query.
        let front = unsafe { GetForegroundWindow() };
        let seen = look_at(front);
        let moved_before = pointer_moves();
        let outcome = give_back(front);
        let moved_after = pointer_moves();
        let said = format!(
            "front: {seen:?}; pointer moved before: {moved_before}; {outcome:?}; after: {moved_after}"
        );
        std::fs::write(folder.join("said"), &said).unwrap();
        assert!(blocks_unseen(seen, false), "{said}");
        assert!(!moved_before, "Windows didn't block it: {said}");
        assert!(matches!(outcome, Outcome::Gave(_)), "{said}");
        assert!(moved_after, "{said}");
    }

    /// As on a PC: 200 seconds. The runner's image has it never run out.
    fn set_lock_timeout(ms: usize) -> windows::core::Result<()> {
        use windows::Win32::UI::WindowsAndMessaging::{
            SPI_SETFOREGROUNDLOCKTIMEOUT, SPIF_SENDCHANGE, SystemParametersInfoW,
        };
        // SAFETY: this setting takes its value in the pointer's place.
        unsafe { SystemParametersInfoW(SPI_SETFOREGROUNDLOCKTIMEOUT, 0, Some(ms as *mut _), SPIF_SENDCHANGE) }
    }

    /// Every window closed, as the user left it: only the shell's stay.
    fn hide_every_window() {
        use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;
        for window in top_windows() {
            if shows(window) && !matches!(kind_of(window), "desktop" | "taskbar") {
                // SAFETY: a plain call on a window handle.
                let _ = unsafe { ShowWindow(window, SW_HIDE) };
            }
        }
        std::thread::sleep(Duration::from_secs(1));
    }

    /// On a runner the shell runs as administrator like everything else. On a PC it doesn't.
    fn ordinary_shell() {
        let shell = || {
            // SAFETY: a plain query.
            let shell = unsafe { GetShellWindow() };
            (!shell.is_invalid()).then(|| elevated(shell))
        };
        let _ = Command::new("reg")
            .args([
                "add",
                r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Winlogon",
                "/v",
                "AutoRestartShell",
            ])
            .args(["/t", "REG_DWORD", "/d", "0", "/f"])
            .status();
        let _ = Command::new("taskkill").args(["/f", "/im", "explorer.exe"]).status();
        std::thread::sleep(Duration::from_secs(2));
        start_with_ordinary_rights(Path::new(r"C:\Windows\explorer.exe"), "");
        let until = Instant::now() + Duration::from_secs(40);
        while shell() != Some(Some(false)) && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(500));
        }
        assert_eq!(shell(), Some(Some(false)), "Explorer didn't start again as an ordinary program");
        std::thread::sleep(Duration::from_secs(5));
    }

    /// Whether the pointer follows movements, as a phone's touchpad sends them.
    fn pointer_moves() -> bool {
        let place = || {
            let mut at = POINT::default();
            // SAFETY: writes one POINT.
            unsafe { GetCursorPos(&mut at) }.ok().map(|()| (at.x, at.y))
        };
        // There and back, so an edge of the screen can't hold it both times.
        [40.0, -40.0].into_iter().any(|by| {
            let before = place();
            super::super::super::input::move_relative(by, by);
            std::thread::sleep(Duration::from_millis(100));
            place() != before
        })
    }

    /// Runs `program` as an ordinary program of this user: without the
    /// administrators group and at medium integrity. Its exit code.
    fn exit_code(process: HANDLE) -> u32 {
        // SAFETY: a process handle this just got, closed once.
        unsafe {
            assert!(WaitForSingleObject(process, 90_000) == WAIT_OBJECT_0, "it didn't end");
            let mut code = 1u32;
            GetExitCodeProcess(process, &mut code).unwrap();
            let _ = CloseHandle(process);
            code
        }
    }

    fn start_with_ordinary_rights(program: &Path, arguments: &str) -> HANDLE {
        let mut command: Vec<u16> =
            format!("\"{}\" {arguments}\0", program.display()).encode_utf16().collect();
        // SAFETY: the handles are checked, and closed once; every buffer
        // outlives the call it's passed to. The SID is a few bytes the test
        // program leaves to its end.
        unsafe {
            let mut own = HANDLE::default();
            OpenProcessToken(
                GetCurrentProcess(),
                TOKEN_DUPLICATE | TOKEN_ASSIGN_PRIMARY | TOKEN_QUERY | TOKEN_ADJUST_DEFAULT,
                &mut own,
            )
            .unwrap();
            let mut token = HANDLE::default();
            CreateRestrictedToken(own, LUA_TOKEN, None, None, None, &mut token).unwrap();
            let mut medium = PSID::default();
            ConvertStringSidToSidW(w!("S-1-16-8192"), &mut medium).unwrap();
            let label =
                TOKEN_MANDATORY_LABEL { Label: SID_AND_ATTRIBUTES { Sid: medium, Attributes: INTEGRITY } };
            SetTokenInformation(
                token,
                TokenIntegrityLevel,
                std::ptr::from_ref(&label).cast(),
                std::mem::size_of::<TOKEN_MANDATORY_LABEL>() as u32 + GetLengthSid(medium),
            )
            .unwrap();
            let startup =
                STARTUPINFOW { cb: std::mem::size_of::<STARTUPINFOW>() as u32, ..Default::default() };
            let mut started = PROCESS_INFORMATION::default();
            CreateProcessAsUserW(
                Some(token),
                &HSTRING::from(program.as_os_str()),
                Some(PWSTR(command.as_mut_ptr())),
                None,
                None,
                false,
                PROCESS_CREATION_FLAGS(0),
                None,
                PCWSTR::null(),
                &startup,
                &mut started,
            )
            .unwrap();
            for handle in [started.hThread, token, own] {
                let _ = CloseHandle(handle);
            }
            started.hProcess
        }
    }
}
