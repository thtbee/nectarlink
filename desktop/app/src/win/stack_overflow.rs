// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Keeps a stack overflow on a thread without thread-local storage from
//! being reported as a crash inside std (#1614).
//!
//! std's start adds a vectored exception handler that, on a stack overflow
//! in any thread, reads that thread's Rust thread-locals to print its name.
//! A thread that Windows or another program starts without the loader's
//! per-thread setup (`NtCreateThreadEx` with `SKIP_THREAD_ATTACH` or
//! `SKIP_LOADER_INIT`) has no thread-local storage, so that read is an
//! access violation: Windows then records c0000005 in std's
//! `try_with_current` and the overflow, and where it happened, is lost.
//!
//! The handler here goes before std's. Only for a stack overflow on a
//! thread with no thread-local storage, it ends the process at once with
//! the overflow's own record (`RaiseFailFastException`), so Windows records
//! c00000fd at the module and offset that overflowed. Everything else goes
//! on to the next handler untouched, std's included.
//!
//! It runs with the stack used up: no allocation, no locks, no Rust
//! thread-locals, nothing that can panic, a handful of loads.

#![allow(unsafe_code)]

use std::{
    ffi::c_void,
    sync::atomic::{AtomicBool, Ordering},
};

const EXCEPTION_STACK_OVERFLOW: u32 = 0xC000_00FD;
const EXCEPTION_CONTINUE_SEARCH: i32 = 0;
/// `AddVectoredExceptionHandler`'s "before the handlers already there".
const CALL_FIRST: u32 = 1;

/// The start of `EXCEPTION_POINTERS`.
#[repr(C)]
struct ExceptionPointers {
    record: *mut ExceptionRecord,
    context: *mut c_void,
}

/// The start of `EXCEPTION_RECORD`: only its code is read.
#[repr(C)]
struct ExceptionRecord {
    code: u32,
}

type Handler = unsafe extern "system" fn(*mut ExceptionPointers) -> i32;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn AddVectoredExceptionHandler(first: u32, handler: Handler) -> *mut c_void;
    fn RaiseFailFastException(record: *const c_void, context: *const c_void, flags: u32);
}

unsafe extern "C" {
    /// This module's (the exe's) slot in a thread's TLS array, set by the
    /// loader; the same index std's thread-locals use.
    static _tls_index: u32;
}

/// From now on, a stack overflow on a thread without thread-local storage
/// is recorded as itself. Call early, on any thread; later calls do nothing.
pub fn install() {
    static INSTALLED: AtomicBool = AtomicBool::new(false);
    if INSTALLED.swap(true, Ordering::AcqRel) {
        return;
    }
    // SAFETY: `handler` lives for the whole program and only reads what
    // Windows passes it and this thread's TEB.
    let _ = unsafe { AddVectoredExceptionHandler(CALL_FIRST, handler) };
}

unsafe extern "system" fn handler(info: *mut ExceptionPointers) -> i32 {
    // SAFETY: Windows passes this thread's exception pointers for this call.
    unsafe {
        if info.is_null() {
            return EXCEPTION_CONTINUE_SEARCH;
        }
        let record = (*info).record;
        if record.is_null() || (*record).code != EXCEPTION_STACK_OVERFLOW || has_tls() {
            return EXCEPTION_CONTINUE_SEARCH;
        }
        // Doesn't return: ends the process with this record, skipping the
        // handlers after this one.
        RaiseFailFastException(record.cast_const().cast(), (*info).context.cast_const().cast(), 0);
    }
    EXCEPTION_CONTINUE_SEARCH
}

/// Whether this thread has the exe's thread-local storage: the TLS array in
/// its TEB and this module's block in it, the two loads std's handler makes
/// before it reads a thread-local.
fn has_tls() -> bool {
    let array = tls_array();
    if array.is_null() {
        return false;
    }
    // SAFETY: a non-null TLS array holds a block pointer for every module
    // with TLS, `_tls_index` (set by the loader) among them.
    unsafe { !(*array.add(_tls_index as usize)).is_null() }
}

/// `TEB.ThreadLocalStoragePointer` (offset 0x58 on 64-bit Windows).
#[cfg(target_arch = "x86_64")]
fn tls_array() -> *const *const u8 {
    let array: *const *const u8;
    // SAFETY: on x64 Windows `gs` always points at this thread's TEB.
    unsafe {
        std::arch::asm!("mov {}, gs:[0x58]", out(reg) array, options(nostack, readonly, preserves_flags))
    };
    array
}

/// `TEB.ThreadLocalStoragePointer` (offset 0x58 on 64-bit Windows).
#[cfg(target_arch = "aarch64")]
fn tls_array() -> *const *const u8 {
    let array: *const *const u8;
    // SAFETY: on Arm64 Windows `x18` always holds this thread's TEB, and
    // nothing else may change it.
    unsafe {
        std::arch::asm!("ldr {}, [x18, #0x58]", out(reg) array, options(nostack, readonly, preserves_flags))
    };
    array
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicU8;

    const SKIP_THREAD_ATTACH: u32 = 0x2;
    const THREAD_ALL_ACCESS: u32 = 0x1F_FFFF;

    #[link(name = "ntdll")]
    unsafe extern "system" {
        fn NtCreateThreadEx(
            thread: *mut *mut c_void,
            access: u32,
            attributes: *mut c_void,
            process: *mut c_void,
            start: unsafe extern "system" fn(*mut c_void) -> u32,
            argument: *mut c_void,
            flags: u32,
            zero_bits: usize,
            stack_size: usize,
            max_stack_size: usize,
            attribute_list: *mut c_void,
        ) -> i32;
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentProcess() -> *mut c_void;
        fn WaitForSingleObject(handle: *mut c_void, ms: u32) -> u32;
        fn CloseHandle(handle: *mut c_void) -> i32;
    }

    /// 0 not run, 1 has TLS, 2 has none.
    static SEEN: AtomicU8 = AtomicU8::new(0);

    unsafe extern "system" fn report(_: *mut c_void) -> u32 {
        SEEN.store(if has_tls() { 1 } else { 2 }, Ordering::SeqCst);
        0
    }

    /// What `has_tls` says on a thread made with `flags`.
    fn seen_on_thread(flags: u32) -> u8 {
        SEEN.store(0, Ordering::SeqCst);
        let mut thread = std::ptr::null_mut();
        // SAFETY: plain arguments; `report` only touches a static atomic.
        let status = unsafe {
            NtCreateThreadEx(
                &mut thread,
                THREAD_ALL_ACCESS,
                std::ptr::null_mut(),
                GetCurrentProcess(),
                report,
                std::ptr::null_mut(),
                flags,
                0,
                0,
                0,
                std::ptr::null_mut(),
            )
        };
        assert!(status >= 0, "NtCreateThreadEx failed: {status:#x}");
        // SAFETY: `thread` is the handle just made.
        unsafe {
            assert_eq!(WaitForSingleObject(thread, 10_000), 0);
            CloseHandle(thread);
        }
        SEEN.load(Ordering::SeqCst)
    }

    #[test]
    fn tls_is_seen_where_std_has_it_and_missing_without_thread_attach() {
        assert!(has_tls());
        // One test: both cases share `SEEN`.
        assert_eq!(seen_on_thread(0), 1);
        assert_eq!(seen_on_thread(SKIP_THREAD_ATTACH), 2);
    }

    #[test]
    fn handler_passes_on_everything_on_a_thread_with_tls() {
        for code in [EXCEPTION_STACK_OVERFLOW, 0xC000_0005, 0xE06D_7363] {
            let mut record = ExceptionRecord { code };
            let mut pointers = ExceptionPointers { record: &mut record, context: std::ptr::null_mut() };
            // SAFETY: well-formed pointers to locals; this thread has TLS, so
            // the handler only reads them.
            assert_eq!(unsafe { handler(&mut pointers) }, EXCEPTION_CONTINUE_SEARCH);
        }
        let mut empty = ExceptionPointers { record: std::ptr::null_mut(), context: std::ptr::null_mut() };
        // SAFETY: null pointers are checked before use.
        assert_eq!(unsafe { handler(&mut empty) }, EXCEPTION_CONTINUE_SEARCH);
        // SAFETY: as above.
        assert_eq!(unsafe { handler(std::ptr::null_mut()) }, EXCEPTION_CONTINUE_SEARCH);
    }
}
