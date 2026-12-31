// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Starting a program with administrator rights (the UAC prompt) and
//! following it (the installer and uninstaller, `crate::setup`).

#![allow(unsafe_code)]

use std::{os::windows::ffi::OsStrExt, path::Path, time::Duration};

use windows::{
    Win32::{
        Foundation::{CloseHandle, ERROR_CANCELLED, HANDLE, WAIT_OBJECT_0},
        Security::{
            DuplicateTokenEx, GetTokenInformation, SecurityImpersonation, TOKEN_ADJUST_DEFAULT,
            TOKEN_ADJUST_SESSIONID, TOKEN_ASSIGN_PRIMARY, TOKEN_DUPLICATE, TOKEN_ELEVATION,
            TOKEN_ELEVATION_TYPE, TOKEN_INFORMATION_CLASS, TOKEN_QUERY, TokenElevation, TokenElevationType,
            TokenElevationTypeFull, TokenPrimary,
        },
        System::Com::{COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize},
        System::Threading::{
            CreateProcessWithTokenW, GetCurrentProcess, GetExitCodeProcess, GetProcessId, LOGON_WITH_PROFILE,
            OpenProcess, OpenProcessToken, PROCESS_CREATION_FLAGS, PROCESS_INFORMATION,
            PROCESS_QUERY_LIMITED_INFORMATION, STARTUPINFOW, WaitForSingleObject,
        },
        UI::{
            Shell::{
                SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW,
                ShellExecuteExW,
            },
            WindowsAndMessaging::{GetShellWindow, GetWindowThreadProcessId, SW_HIDE},
        },
    },
    core::{HSTRING, PCWSTR, PWSTR, w},
};

#[derive(Debug)]
pub enum Error {
    Declined,
    Other(String),
}

#[derive(Debug)]
pub struct Process(HANDLE);

// SAFETY: a process handle may be waited on from any thread.
unsafe impl Send for Process {}

impl Process {
    /// Its process ID, while it's known.
    pub fn id(&self) -> Option<u32> {
        // SAFETY: a handle this owns; an invalid one gives 0.
        Some(unsafe { GetProcessId(self.0) }).filter(|id| *id != 0)
    }

    /// The exit code once it has exited.
    pub fn exit_code(&self) -> Option<u32> {
        self.wait(Duration::ZERO)
    }

    /// Waits up to `limit` for it to exit: its exit code, or `None` while it
    /// still runs.
    pub fn wait(&self, limit: Duration) -> Option<u32> {
        if self.0.is_invalid() {
            return Some(0);
        }
        // Below INFINITE (u32::MAX), which would never return.
        let millis = u32::try_from(limit.as_millis()).unwrap_or(u32::MAX - 1).min(u32::MAX - 1);
        // SAFETY: a valid process handle, owned by this value.
        unsafe {
            if WaitForSingleObject(self.0, millis) != WAIT_OBJECT_0 {
                return None;
            }
            let mut code = 1u32;
            GetExitCodeProcess(self.0, &mut code).ok()?;
            Some(code)
        }
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: closed once, here.
            let _ = unsafe { CloseHandle(self.0) };
        }
    }
}

/// Starts `program` with this process's own rights, `params` passed as written.
pub fn start_directly(program: &Path, params: &str) -> Result<Process, Error> {
    use std::os::windows::{io::IntoRawHandle, process::CommandExt};
    std::process::Command::new(program)
        .raw_arg(params)
        .spawn()
        .map(|child| Process(HANDLE(child.into_raw_handle())))
        .map_err(|e| Error::Other(e.to_string()))
}

/// What this process's token says for `class`, whose answer is a `T`.
fn token_says<T: Default>(class: TOKEN_INFORMATION_CLASS) -> Option<T> {
    let mut token = HANDLE::default();
    // SAFETY: the current process's pseudo handle; the token is closed below.
    unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) }.ok()?;
    let mut answer = T::default();
    let mut len = 0u32;
    // SAFETY: `answer` is the size passed, and the token is valid.
    let asked = unsafe {
        GetTokenInformation(
            token,
            class,
            Some(std::ptr::from_mut(&mut answer).cast()),
            std::mem::size_of::<T>() as u32,
            &mut len,
        )
    };
    // SAFETY: opened above, closed once.
    let _ = unsafe { CloseHandle(token) };
    asked.is_ok().then_some(answer)
}

/// Whether this process already has administrator rights.
pub fn is_elevated() -> bool {
    token_says::<TOKEN_ELEVATION>(TokenElevation).is_some_and(|elevation| elevation.TokenIsElevated != 0)
}

/// Whether this process has rights the account's other programs don't, after
/// the administrator prompt. Not where that's turned off, nor for SYSTEM: all
/// of theirs have the same.
pub fn has_more_rights_than_the_user() -> bool {
    token_says::<TOKEN_ELEVATION_TYPE>(TokenElevationType) == Some(TokenElevationTypeFull)
}

/// Runs `program` with the rights Explorer has in this session, the signed-in
/// user's own, and waits up to `limit` for it to end. For what an elevated
/// program has to do in that user's folders and registry.
pub fn run_as_the_user(program: &Path, params: &str, limit: Duration) -> Result<(), String> {
    struct Closed(HANDLE);
    impl Drop for Closed {
        fn drop(&mut self) {
            // SAFETY: a handle this owns, closed once.
            let _ = unsafe { CloseHandle(self.0) };
        }
    }
    let failed = |what: &str| {
        let what = what.to_owned();
        move |e: windows::core::Error| format!("{what}: {}", e.message())
    };
    let mut pid = 0u32;
    // SAFETY: plain calls; a missing shell gives no window and no process.
    unsafe { GetWindowThreadProcessId(GetShellWindow(), Some(&mut pid)) };
    if pid == 0 {
        return Err("Explorer isn't running".into());
    }
    // SAFETY: each handle is owned and closed by the value it goes into.
    let token = unsafe {
        let shell = Closed(
            OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid)
                .map_err(failed("Explorer's process"))?,
        );
        let mut its = HANDLE::default();
        OpenProcessToken(shell.0, TOKEN_DUPLICATE | TOKEN_QUERY, &mut its)
            .map_err(failed("Explorer's token"))?;
        let its = Closed(its);
        let access = TOKEN_QUERY
            | TOKEN_DUPLICATE
            | TOKEN_ASSIGN_PRIMARY
            | TOKEN_ADJUST_DEFAULT
            | TOKEN_ADJUST_SESSIONID;
        let mut copy = HANDLE::default();
        DuplicateTokenEx(its.0, access, None, SecurityImpersonation, TokenPrimary, &mut copy)
            .map_err(failed("a copy of Explorer's token"))?;
        Closed(copy)
    };
    let application = HSTRING::from(program.as_os_str());
    // Windows may write into this one.
    let mut line: Vec<u16> = std::iter::once(u16::from(b'"'))
        .chain(program.as_os_str().encode_wide())
        .chain(format!("\" {params}\0").encode_utf16())
        .collect();
    let startup = STARTUPINFOW { cb: std::mem::size_of::<STARTUPINFOW>() as u32, ..Default::default() };
    let mut started = PROCESS_INFORMATION::default();
    // SAFETY: the token, the strings and both structures outlive the call.
    unsafe {
        CreateProcessWithTokenW(
            token.0,
            LOGON_WITH_PROFILE,
            &application,
            Some(PWSTR(line.as_mut_ptr())),
            PROCESS_CREATION_FLAGS(0),
            None,
            PCWSTR::null(),
            &startup,
            &mut started,
        )
    }
    .map_err(failed("starting it"))?;
    drop(Closed(started.hThread));
    match Process(started.hProcess).wait(limit) {
        Some(0) => Ok(()),
        Some(code) => Err(format!("it ended with code {code}")),
        None => Err("it takes too long".into()),
    }
}

/// Starts `program` with administrator rights (the UAC prompt).
///
/// Already elevated, it's started directly: some Windows installs have lost
/// the "Run as administrator" verb for programs, so asking again fails there,
/// and starting setup from an administrator prompt is the way round it (#364).
///
/// Never a program of a copy that's only this account's ([`super::scope`]).
pub fn start(program: &Path, params: &str) -> Result<Process, Error> {
    if super::scope::never_elevated(program) {
        return Err(Error::Other("other programs of this account can change it".into()));
    }
    if is_elevated() {
        return start_directly(program, params);
    }
    // ShellExecuteEx may hand the verb to shell extensions, which need COM on
    // this thread; Microsoft says to set it up first. Without it, some PCs
    // answer "no app is associated" for runas on an .exe (#364).
    // SAFETY: paired with CoUninitialize below when it succeeded.
    let com = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) }.is_ok();
    let result = shell_runas(program, params);
    if com {
        // SAFETY: balances the successful CoInitializeEx above, on this thread.
        unsafe { CoUninitialize() };
    }
    result
}

fn shell_runas(program: &Path, params: &str) -> Result<Process, Error> {
    let file = HSTRING::from(program.as_os_str());
    let parameters = HSTRING::from(params);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        // No shell error box: its OK would come back as "cancelled" and read
        // as the person saying no, when Windows couldn't ask at all (#364).
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(parameters.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    // SAFETY: the structure and its strings outlive the call.
    match unsafe { ShellExecuteExW(&mut info) } {
        Ok(()) => Ok(Process(info.hProcess)),
        Err(e) if e.code() == ERROR_CANCELLED.to_hresult() => Err(Error::Declined),
        Err(e) => Err(Error::Other(e.message())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_started_directly_gets_its_arguments_as_written_and_reports_its_exit() {
        let cmd = std::env::var_os("ComSpec").map_or_else(|| "cmd.exe".into(), std::path::PathBuf::from);
        let Ok(process) = start_directly(&cmd, "/d /c exit 7") else { panic!("cmd didn't start") };
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        let code = loop {
            if let Some(code) = process.exit_code() {
                break code;
            }
            assert!(std::time::Instant::now() < deadline, "cmd didn't exit");
            std::thread::sleep(std::time::Duration::from_millis(20));
        };
        assert_eq!(code, 7);
    }

    #[test]
    fn waiting_gives_the_exit_code_or_nothing_while_it_runs() {
        let cmd = std::env::var_os("ComSpec").map_or_else(|| "cmd.exe".into(), std::path::PathBuf::from);
        let Ok(quick) = start_directly(&cmd, "/d /c exit 5") else { panic!("cmd didn't start") };
        assert_eq!(quick.wait(Duration::from_secs(10)), Some(5));
        let Ok(slow) = start_directly(&cmd, "/d /c ping -n 2 127.0.0.1 >nul") else {
            panic!("cmd didn't start")
        };
        assert_eq!(slow.wait(Duration::from_millis(50)), None);
        assert_eq!(slow.wait(Duration::from_secs(20)), Some(0));
    }
}
