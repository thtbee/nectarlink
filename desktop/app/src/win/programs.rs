// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The programs running in this user's session.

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
    // SAFETY: plain call; the current process's ID.
    let Some(own) = session_of(unsafe { GetCurrentProcessId() }) else { return names };
    // SAFETY: a snapshot handle, closed below.
    let Ok(snapshot) = (unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }) else { return names };
    let mut entry =
        PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
    // SAFETY: `entry` is a valid, sized PROCESSENTRY32W.
    let mut more = unsafe { Process32FirstW(snapshot, &mut entry) }.is_ok();
    while more {
        if session_of(entry.th32ProcessID) == Some(own) {
            let len = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(entry.szExeFile.len());
            if len > 0 {
                names.insert(String::from_utf16_lossy(&entry.szExeFile[..len]).to_lowercase());
            }
        }
        // SAFETY: as above.
        more = unsafe { Process32NextW(snapshot, &mut entry) }.is_ok();
    }
    // SAFETY: opened above.
    let _ = unsafe { CloseHandle(snapshot) };
    names
}

#[cfg(test)]
mod tests {
    #[test]
    fn this_program_is_running() {
        let own = std::env::current_exe().unwrap();
        let own = own.file_name().unwrap().to_string_lossy().to_lowercase();
        assert!(super::running().contains(&own), "{own}");
    }
}
