// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The programs running on this PC, by the session they're in.

#![allow(unsafe_code)]

use std::collections::HashSet;

use windows::Win32::{
    Foundation::CloseHandle,
    System::{
        Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
        },
        RemoteDesktop::ProcessIdToSessionId,
        Threading::GetCurrentProcessId,
    },
};

fn session_of(pid: u32) -> Option<u32> {
    let mut session = 0;
    // SAFETY: valid out pointer.
    unsafe { ProcessIdToSessionId(pid, &mut session) }.ok()?;
    Some(session)
}

/// The file names of the running programs (`slack.exe`), in lower case.
/// Another signed-in user's don't count. Empty when Windows gives no list.
pub fn running() -> HashSet<String> {
    let mut names = HashSet::new();
    let Some(own) = own_session() else { return names };
    each(|session, name| {
        if session == Some(own) {
            names.insert(name);
        }
    });
    names
}

/// Whether `name` (`nectarlink-desktop.exe`, in lower case) runs in a session
/// other than this one: another signed-in user's, or SYSTEM's. One Windows
/// doesn't say the session of is somebody else's.
pub fn runs_in_another_session(name: &str) -> bool {
    let Some(own) = own_session() else { return false };
    let mut found = false;
    each(|session, running| found |= session != Some(own) && running == name);
    found
}

fn own_session() -> Option<u32> {
    // SAFETY: plain call; the current process's ID.
    session_of(unsafe { GetCurrentProcessId() })
}

/// Calls `program` with the session and the file name, in lower case, of each
/// running program.
fn each(mut program: impl FnMut(Option<u32>, String)) {
    // SAFETY: a snapshot handle, closed below.
    let Ok(snapshot) = (unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }) else { return };
    let mut entry =
        PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
    // SAFETY: `entry` is a valid, sized PROCESSENTRY32W.
    let mut more = unsafe { Process32FirstW(snapshot, &mut entry) }.is_ok();
    while more {
        let len = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(entry.szExeFile.len());
        if len > 0 {
            let name = String::from_utf16_lossy(&entry.szExeFile[..len]).to_lowercase();
            program(session_of(entry.th32ProcessID), name);
        }
        // SAFETY: as above.
        more = unsafe { Process32NextW(snapshot, &mut entry) }.is_ok();
    }
    // SAFETY: opened above.
    let _ = unsafe { CloseHandle(snapshot) };
}

#[cfg(test)]
mod tests {
    #[test]
    fn this_program_is_running() {
        let own = std::env::current_exe().unwrap();
        let own = own.file_name().unwrap().to_string_lossy().to_lowercase();
        assert!(super::running().contains(&own), "{own}");
        assert!(!super::runs_in_another_session(&own), "{own}");
        // Windows' own, in the session of the services.
        assert!(super::runs_in_another_session("services.exe"));
    }
}
