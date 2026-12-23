// SPDX-License-Identifier: GPL-3.0-or-later
//! What this process holds, for the crash record when Windows won't start a
//! thread (#1222): its threads, handles and private memory, and how much
//! memory Windows has left to give. Counts and sizes only, so a report tells
//! a leak in the app from a PC short of memory.

#![allow(unsafe_code)]

use windows::Win32::{
    Foundation::CloseHandle,
    System::{
        Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
        },
        ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX},
        SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX},
        Threading::{GetCurrentProcess, GetCurrentProcessId, GetProcessHandleCount},
    },
};

/// This process's threads, handles and memory now, and the system's memory,
/// for [`nectarlink_core::diag::crash::set_resource_probe`].
pub fn describe() -> Option<String> {
    let mut handles = 0u32;
    // SAFETY: the current process's pseudo-handle; the count goes to a local.
    let handles = unsafe { GetProcessHandleCount(GetCurrentProcess(), &mut handles) }.ok().map(|()| handles);
    let mut counters = PROCESS_MEMORY_COUNTERS_EX {
        cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
        ..Default::default()
    };
    // SAFETY: `counters` is a PROCESS_MEMORY_COUNTERS_EX of the size given, which
    // Windows accepts in place of the shorter PROCESS_MEMORY_COUNTERS.
    let private = unsafe {
        GetProcessMemoryInfo(
            GetCurrentProcess(),
            std::ptr::from_mut(&mut counters).cast::<PROCESS_MEMORY_COUNTERS>(),
            counters.cb,
        )
    }
    .ok()
    .map(|()| counters.PrivateUsage as u64);
    let mut status =
        MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    // SAFETY: `status` is a MEMORYSTATUSEX with its length set.
    let system = unsafe { GlobalMemoryStatusEx(&mut status) }.ok().map(|()| System {
        commit_free: status.ullAvailPageFile,
        commit_limit: status.ullTotalPageFile,
        load: status.dwMemoryLoad,
    });
    summary(own_threads(), handles, private, system)
}

/// What Windows says about its memory.
struct System {
    /// Bytes more that can be committed (`ullAvailPageFile`), and the most
    /// there can be (`ullTotalPageFile`): RAM plus the page file.
    commit_free: u64,
    commit_limit: u64,
    /// Percent of physical memory in use.
    load: u32,
}

/// The line kept in the crash record, or `None` when Windows said nothing.
fn summary(
    threads: Option<u32>,
    handles: Option<u32>,
    private: Option<u64>,
    system: Option<System>,
) -> Option<String> {
    const MB: u64 = 1024 * 1024;
    let mut parts = Vec::new();
    if let Some(threads) = threads {
        parts.push(format!("threads {threads}"));
    }
    if let Some(handles) = handles {
        parts.push(format!("handles {handles}"));
    }
    if let Some(private) = private {
        parts.push(format!("private {} MB", private / MB));
    }
    if let Some(system) = system {
        parts.push(format!("commit free {} of {} MB", system.commit_free / MB, system.commit_limit / MB));
        parts.push(format!("memory load {}%", system.load));
    }
    (!parts.is_empty()).then(|| parts.join(", "))
}

/// How many threads this process has, from a snapshot of the processes.
fn own_threads() -> Option<u32> {
    // SAFETY: plain call; the current process's ID.
    let own = unsafe { GetCurrentProcessId() };
    find_process(|entry| (entry.th32ProcessID == own).then_some(entry.cntThreads))
}

/// Whether a program with this file name (`Name.exe`) runs, for any user.
pub fn process_runs(program: &str) -> bool {
    find_process(|entry| {
        let len = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(entry.szExeFile.len());
        String::from_utf16_lossy(&entry.szExeFile[..len]).eq_ignore_ascii_case(program).then_some(())
    })
    .is_some()
}

/// The first of what `pick` takes from a snapshot of the processes.
fn find_process<T>(pick: impl Fn(&PROCESSENTRY32W) -> Option<T>) -> Option<T> {
    // SAFETY: a snapshot handle, closed below.
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }.ok()?;
    let mut entry =
        PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
    let mut found = None;
    // SAFETY: `entry` is a valid, sized PROCESSENTRY32W.
    let mut more = unsafe { Process32FirstW(snapshot, &mut entry) }.is_ok();
    while more && found.is_none() {
        found = pick(&entry);
        // SAFETY: as above.
        more = unsafe { Process32NextW(snapshot, &mut entry) }.is_ok();
    }
    // SAFETY: opened above.
    let _ = unsafe { CloseHandle(snapshot) };
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_summary_is_counts_and_sizes() {
        let system =
            System { commit_free: 300 * 1024 * 1024, commit_limit: 16 * 1024 * 1024 * 1024, load: 97 };
        assert_eq!(
            summary(Some(4100), Some(52000), Some(2048 * 1024 * 1024), Some(system)).as_deref(),
            Some(
                "threads 4100, handles 52000, private 2048 MB, commit free 300 of 16384 MB, memory load 97%"
            )
        );
        assert_eq!(summary(Some(80), None, None, None).as_deref(), Some("threads 80"));
        assert_eq!(summary(None, None, None, None), None);
    }

    #[test]
    fn a_running_program_is_found_by_its_name() {
        let own = std::env::current_exe().unwrap();
        let own = own.file_name().unwrap().to_str().unwrap();
        assert!(process_runs(&own.to_uppercase()));
        assert!(!process_runs("no-such-program.exe"));
    }

    #[test]
    fn this_process_can_be_described() {
        let line = describe().expect("Windows answers for its own process");
        assert!(line.contains("threads "), "{line}");
        assert!(line.contains("commit free "), "{line}");
    }
}
