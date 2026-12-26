// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! What this process holds, for the crash record when Windows won't start a
//! thread (#1222) or has no resources left for its connections (#1698): its
//! threads, handles, private memory and non-paged pool, how much memory
//! Windows has left to give, and the whole PC's non-paged pool and handles.
//! Counts and sizes only, so a report tells a leak in the app from one in
//! another program or a driver.

#![allow(unsafe_code)]

use windows::Win32::{
    Foundation::CloseHandle,
    System::{
        Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
        },
        ProcessStatus::{
            GetPerformanceInfo, GetProcessMemoryInfo, PERFORMANCE_INFORMATION, PROCESS_MEMORY_COUNTERS,
            PROCESS_MEMORY_COUNTERS_EX,
        },
        SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX},
        Threading::{GetCurrentProcess, GetCurrentProcessId, GetProcessHandleCount, TerminateProcess},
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
    let own = unsafe {
        GetProcessMemoryInfo(
            GetCurrentProcess(),
            std::ptr::from_mut(&mut counters).cast::<PROCESS_MEMORY_COUNTERS>(),
            counters.cb,
        )
    }
    .ok()
    .map(|()| Own {
        private: counters.PrivateUsage as u64,
        nonpaged: counters.QuotaNonPagedPoolUsage as u64,
    });
    let mut status =
        MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    // SAFETY: `status` is a MEMORYSTATUSEX with its length set.
    let system = unsafe { GlobalMemoryStatusEx(&mut status) }.ok().map(|()| System {
        commit_free: status.ullAvailPageFile,
        commit_limit: status.ullTotalPageFile,
        load: status.dwMemoryLoad,
    });
    let size = std::mem::size_of::<PERFORMANCE_INFORMATION>() as u32;
    let mut info = PERFORMANCE_INFORMATION { cb: size, ..Default::default() };
    // SAFETY: `info` is a PERFORMANCE_INFORMATION of the size given.
    let pc = unsafe { GetPerformanceInfo(&mut info, size) }.ok().map(|()| Pc {
        nonpaged: (info.KernelNonpaged as u64).saturating_mul(info.PageSize as u64),
        handles: info.HandleCount,
    });
    summary(own_threads(), handles, own, system, pc)
}

/// Ends this process now, with nothing run on the way out: what a normal exit
/// runs (each DLL's own clean-up) can wait for a thread that never answers.
pub fn end_now() -> ! {
    // SAFETY: the current process's pseudo-handle.
    let _ = unsafe { TerminateProcess(GetCurrentProcess(), 0) };
    // Only if Windows refused.
    std::process::exit(0)
}

/// What Windows says this process uses, in bytes.
struct Own {
    private: u64,
    /// Kernel memory that's never paged out, mostly for sockets and handles.
    nonpaged: u64,
}

/// What the whole PC uses: what runs out when Windows answers with error 1450
/// or 10055.
struct Pc {
    nonpaged: u64,
    handles: u32,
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
    own: Option<Own>,
    system: Option<System>,
    pc: Option<Pc>,
) -> Option<String> {
    const MB: u64 = 1024 * 1024;
    let mut parts = Vec::new();
    if let Some(threads) = threads {
        parts.push(format!("threads {threads}"));
    }
    if let Some(handles) = handles {
        parts.push(format!("handles {handles}"));
    }
    if let Some(own) = own {
        parts.push(format!("private {} MB", own.private / MB));
        parts.push(format!("non-paged pool {} KB", own.nonpaged / 1024));
    }
    if let Some(system) = system {
        parts.push(format!("commit free {} of {} MB", system.commit_free / MB, system.commit_limit / MB));
        parts.push(format!("memory load {}%", system.load));
    }
    if let Some(pc) = pc {
        parts.push(format!("PC non-paged pool {} MB", pc.nonpaged / MB));
        parts.push(format!("PC handles {}", pc.handles));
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
        let own = Own { private: 2048 * 1024 * 1024, nonpaged: 300 * 1024 };
        let pc = Pc { nonpaged: 6 * 1024 * 1024 * 1024, handles: 412_000 };
        assert_eq!(
            summary(Some(4100), Some(52000), Some(own), Some(system), Some(pc)).as_deref(),
            Some(
                "threads 4100, handles 52000, private 2048 MB, non-paged pool 300 KB, \
                 commit free 300 of 16384 MB, memory load 97%, PC non-paged pool 6144 MB, PC handles 412000"
            )
        );
        assert_eq!(summary(Some(80), None, None, None, None).as_deref(), Some("threads 80"));
        assert_eq!(summary(None, None, None, None, None), None);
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
        assert!(line.contains("PC non-paged pool "), "{line}");
    }
}
