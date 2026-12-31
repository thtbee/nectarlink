// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The app's processes: the one that's watched, and the ones that make way for other files.

#![allow(unsafe_code)]

use std::{
    os::windows::{ffi::OsStringExt, io::IntoRawHandle},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use windows::{
    Win32::{
        Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0},
        System::{
            Diagnostics::{
                Debug::{SEM_FAILCRITICALERRORS, SetErrorMode},
                ToolHelp::{
                    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
                    TH32CS_SNAPPROCESS,
                },
            },
            RemoteDesktop::ProcessIdToSessionId,
            Threading::{
                EVENT_MODIFY_STATE, GetCurrentProcessId, GetExitCodeProcess, OpenEventW, OpenProcess,
                PROCESS_ACCESS_RIGHTS, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
                PROCESS_SYNCHRONIZE, PROCESS_TERMINATE, QueryFullProcessImageNameW, SetEvent,
                TerminateProcess, WaitForSingleObject,
            },
        },
        UI::WindowsAndMessaging::{GetSystemMetrics, SM_SHUTTINGDOWN},
    },
    core::{HSTRING, PWSTR},
};

use super::scope;

/// How many copies of the app can be asked to quit (its `win/setup_asks.rs`, and `nectarlink.nsi`).
const COPIES: u32 = 32;
/// How long a copy may take that heard it: it saves a recording first, for up to 30 seconds, and
/// quitting takes up to 10. Setup waits as long (`nectarlink.nsi`, `WaitForApp`).
pub const QUITS_WITHIN: Duration = Duration::from_secs(45);
/// The same for copies that didn't: from before 0.1.8, or stuck.
const UNHEARD: Duration = Duration::from_secs(15);

/// Starts `cmd`. When Windows can't, that's an error right away, rather than after somebody closed
/// the message it shows for a program that's broken or misses a DLL.
pub fn start_quietly(cmd: &mut std::process::Command) -> std::io::Result<std::process::Child> {
    // A program takes over the mode of the one that starts it.
    // SAFETY: no pointers; it's set back right after.
    let before = unsafe { SetErrorMode(SEM_FAILCRITICALERRORS) };
    // SAFETY: as above. What was off already stays off.
    unsafe { SetErrorMode(before | SEM_FAILCRITICALERRORS) };
    let child = cmd.spawn();
    // SAFETY: as above.
    unsafe { SetErrorMode(before) };
    child
}

#[derive(Debug)]
pub struct Process(HANDLE);

impl Drop for Process {
    fn drop(&mut self) {
        // SAFETY: a handle this owns, closed once.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

impl Process {
    pub fn of(child: std::process::Child) -> Process {
        Process(HANDLE(child.into_raw_handle()))
    }

    fn open(pid: u32, access: PROCESS_ACCESS_RIGHTS) -> Option<Process> {
        // SAFETY: plain call; the handle is owned by the result.
        unsafe { OpenProcess(access, false, pid) }.ok().map(Process)
    }

    /// The program it runs.
    fn path(&self) -> Option<PathBuf> {
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        // SAFETY: a live handle, and a buffer of the length given.
        unsafe { QueryFullProcessImageNameW(self.0, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len) }
            .ok()?;
        Some(PathBuf::from(std::ffi::OsString::from_wide(&buf[..len as usize])))
    }

    /// The copy of `program` that runs in this session.
    pub fn running_here(program: &Path) -> Option<Process> {
        // SAFETY: plain call.
        let own = session_of(unsafe { GetCurrentProcessId() })?;
        let name = program.file_name()?.to_string_lossy().to_lowercase();
        let access = PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE | PROCESS_TERMINATE;
        with_name(&name)
            .into_iter()
            .filter(|pid| session_of(*pid) == Some(own))
            .filter_map(|pid| Process::open(pid, access))
            .find(|process| process.path().is_some_and(|path| path.as_os_str().eq_ignore_ascii_case(program)))
    }

    /// Its exit code, once it has ended: waits up to `limit` for that.
    pub fn exit_code(&self, limit: Duration) -> Option<u32> {
        let mut code = 1u32;
        // SAFETY: a live handle and a valid out pointer.
        unsafe {
            if WaitForSingleObject(self.0, limit.as_millis() as u32) != WAIT_OBJECT_0 {
                return None;
            }
            GetExitCodeProcess(self.0, &mut code).ok()?;
        }
        Some(code)
    }

    pub fn end(&self) {
        // SAFETY: a live handle.
        unsafe {
            let _ = TerminateProcess(self.0, 1);
            WaitForSingleObject(self.0, 5_000);
        }
    }
}

/// Whether Windows is ending this session.
pub fn signing_out() -> bool {
    // SAFETY: plain call.
    unsafe { GetSystemMetrics(SM_SHUTTINGDOWN) != 0 }
}

fn session_of(pid: u32) -> Option<u32> {
    let mut session = 0;
    // SAFETY: valid out pointer.
    unsafe { ProcessIdToSessionId(pid, &mut session) }.ok()?;
    Some(session)
}

/// The processes whose program has the file name `name`, in lower case, in every session.
fn with_name(name: &str) -> Vec<u32> {
    named(|other| other == name)
}

/// The processes whose program's file name, in lower case, is one that's `wanted`.
fn named(wanted: impl Fn(&str) -> bool) -> Vec<u32> {
    let mut found = Vec::new();
    // SAFETY: a snapshot handle, closed by `Process`.
    let Ok(snapshot) = (unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }) else { return found };
    let snapshot = Process(snapshot);
    let mut entry =
        PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
    // SAFETY: `entry` is a valid, sized PROCESSENTRY32W.
    let mut more = unsafe { Process32FirstW(snapshot.0, &mut entry) }.is_ok();
    while more {
        let len = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(entry.szExeFile.len());
        if wanted(&String::from_utf16_lossy(&entry.szExeFile[..len]).to_lowercase()) {
            found.push(entry.th32ProcessID);
        }
        // SAFETY: as above.
        more = unsafe { Process32NextW(snapshot.0, &mut entry) }.is_ok();
    }
    found
}

/// Whether one of our setups runs, by the name its file has on a release.
pub fn setup_runs() -> bool {
    !named(|name| name.starts_with("nectarlink-") && name.ends_with("-setup.exe")).is_empty()
}

/// What copies are asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum For {
    /// To come back after it.
    Update,
    /// To stay closed.
    Quit,
}

/// Has every copy of the app quit that's in the way of new files in `dir`, as setup does: in every
/// account, or only this one's own ([`scope`]). It's asked to save, and ended when it doesn't quit
/// in time.
pub fn make_way(dir: &Path, app: &str, why: For) {
    let events = scope::events();
    let mut waits = UNHEARD;
    for n in 0..COPIES {
        let name = HSTRING::from(format!("{events}.{why:?}.{n}"));
        // SAFETY: a valid name; the event is closed by `Process`.
        if let Ok(event) = unsafe { OpenEventW(EVENT_MODIFY_STATE, false, &name) } {
            let event = Process(event);
            // SAFETY: a live event handle.
            if unsafe { SetEvent(event.0) }.is_ok() {
                waits = QUITS_WITHIN;
            }
        }
    }
    let (only_me, own) = (scope::only_me(), scope::everybodys_own());
    let in_the_way = |pid: &u32| {
        let path = Process::open(*pid, PROCESS_QUERY_LIMITED_INFORMATION).and_then(|copy| copy.path());
        scope::makes_way(path.as_deref(), dir, only_me, &own)
    };
    let left = || with_name(app).into_iter().filter(in_the_way).collect::<Vec<u32>>();
    let since = Instant::now();
    while !left().is_empty() && since.elapsed() < waits {
        std::thread::sleep(Duration::from_millis(200));
    }
    for pid in left() {
        if let Some(process) = Process::open(pid, PROCESS_TERMINATE | PROCESS_SYNCHRONIZE) {
            process.end();
        }
    }
}
