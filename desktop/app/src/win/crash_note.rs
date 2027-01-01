// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! A note of where NectarLink crashed outside Rust, written by the crashing
//! process itself (#1099). Windows' own record of such a crash
//! (`crash_events`) names only the module and the offset it stopped at; this
//! adds what makes the crash readable with the build's symbols: the code, the
//! address it touched (as null plus an offset, or a module plus an offset),
//! the thread's name and the stack as module plus offset, innermost first: the
//! calls that led straight to the crash, and those the thread began with.
//! Never memory contents, never a raw pointer.
//!
//! It runs as the process's unhandled-exception filter, so on a thread
//! that's broken: it takes no locks, doesn't allocate, and writes each line
//! as soon as it has it, so whatever it gets to stays on disk. Then it lets
//! Windows end the process as before, which writes its own record too. The
//! next start reads the note (`crash_events::take_note`).
//!
//! A stack overflow leaves its thread no room for any of that, so another
//! thread, started for this and asleep until then, writes the note while the
//! crashed one waits (#1604).

#![allow(unsafe_code)]

use std::{
    ffi::c_void,
    fmt::Write as _,
    os::windows::ffi::OsStrExt,
    path::Path,
    sync::{
        OnceLock,
        atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering},
    },
    time::{SystemTime, UNIX_EPOCH},
};

use windows::Win32::{
    Foundation::HMODULE,
    System::{
        Diagnostics::Debug::{
            AddVectoredExceptionHandler, EXCEPTION_CONTINUE_SEARCH, EXCEPTION_POINTERS, RtlPcToFileHeader,
            SetUnhandledExceptionFilter,
        },
        LibraryLoader::GetModuleFileNameW,
        Memory::{
            MEM_COMMIT, MEM_FREE, MEM_RESERVE, MEMORY_BASIC_INFORMATION, PAGE_GUARD, PAGE_NOACCESS,
            VirtualQuery,
        },
        Threading::GetCurrentThreadId,
    },
};

/// The collapsed stack frames noted from where it crashed, and from where the
/// thread began: what's between them in a deep stack is mostly Qt calling itself.
/// Together they're what a record keeps (`crash_events::MAX_FRAMES`).
#[cfg(any(target_arch = "x86_64", test))]
const INNERMOST: usize = 10;
#[cfg(any(target_arch = "x86_64", test))]
const OUTERMOST: usize = 6;
/// The most raw unwind steps taken, so a broken stack can't spin for long. Enough
/// for the outermost frames of a recursion that used up its stack.
#[cfg(any(target_arch = "x86_64", test))]
const MAX_WALK_STEPS: usize = 65_536;
/// Below this an address is a null pointer plus an offset: Windows never
/// maps the first 64 KB.
const NULL_REGION: usize = 0x1_0000;
const ACCESS_VIOLATION: u32 = 0xC000_0005;
const IN_PAGE_ERROR: u32 = 0xC000_0006;
const STACK_OVERFLOW: u32 = 0xC000_00FD;
/// Heap corruption (`RtlReportCriticalFailure`): bypasses
/// `SetUnhandledExceptionFilter` on 64-bit Windows, so caught in the vectored
/// handler (#1178).
const HEAP_CORRUPTION: u32 = 0xC000_0374;
/// Fast-fail (`__fastfail` / `qFatal` -> `qAbort`): bypasses Windows'
/// exception filters, so `note_fatal` writes a note with this code before
/// Qt aborts (#1354).
const FAST_FAIL: u32 = 0xC000_0409;
/// Unhandled exception inside a Windows user-mode callback
/// (`KiUserCallbackDispatcher`): can bypass `SetUnhandledExceptionFilter`, so
/// caught in the vectored handler (#1050).
const FATAL_USER_CALLBACK: u32 = 0xC000_041D;

const INFINITE: u32 = 0xFFFF_FFFF;
const THREAD_QUERY_LIMITED_INFORMATION: u32 = 0x0800;
/// The longest a thread that used up its stack waits for its note. The writer
/// can get stuck on something the crashed thread holds, such as the heap.
const OVERFLOW_WAIT_MS: u32 = 2_000;

const GENERIC_WRITE: u32 = 0x4000_0000;
const CREATE_ALWAYS: u32 = 2;
const FILE_ATTRIBUTE_NORMAL: u32 = 0x80;
const INVALID_HANDLE_VALUE: isize = -1;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateFileW(
        name: *const u16,
        access: u32,
        share: u32,
        security: *const c_void,
        disposition: u32,
        flags: u32,
        template: *mut c_void,
    ) -> *mut c_void;
    fn WriteFile(
        file: *mut c_void,
        buffer: *const u8,
        len: u32,
        written: *mut u32,
        overlapped: *mut c_void,
    ) -> i32;
    fn CloseHandle(handle: *mut c_void) -> i32;
    fn GetCurrentThread() -> *mut c_void;
    fn OpenThread(access: u32, inherit: i32, thread: u32) -> *mut c_void;
    fn CreateEventW(security: *const c_void, manual: i32, initial: i32, name: *const u16) -> *mut c_void;
    fn SetEvent(event: *mut c_void) -> i32;
    fn WaitForSingleObject(handle: *mut c_void, ms: u32) -> u32;
    fn GetThreadDescription(thread: *mut c_void, description: *mut *mut u16) -> i32;
    fn LocalFree(memory: *mut c_void) -> *mut c_void;
}

type Filter = unsafe extern "system" fn(*const EXCEPTION_POINTERS) -> i32;

/// The note's path, NUL-terminated, made before anything can crash.
static PATH: OnceLock<Vec<u16>> = OnceLock::new();
/// The thread `install` ran on: the app's main (Qt GUI) thread, which has
/// no name of its own.
static MAIN_THREAD: AtomicU32 = AtomicU32::new(0);
/// The filter that was there before, if any, as a function address.
static PREVIOUS: AtomicUsize = AtomicUsize::new(0);
/// Only the first crash is noted: a second thread crashing meanwhile would
/// write over it.
static NOTING: AtomicBool = AtomicBool::new(false);
/// The events between a thread that used up its stack and the one that writes its
/// note, as addresses: "write it", then "written". Not set without a writer.
static OVERFLOW_EVENTS: OnceLock<(usize, usize)> = OnceLock::new();
/// The overflow to note, set before the first event: the address of its
/// `EXCEPTION_POINTERS`, its thread and that thread's stack.
static OVERFLOW_INFO: AtomicUsize = AtomicUsize::new(0);
static OVERFLOW_THREAD: AtomicU32 = AtomicU32::new(0);
static OVERFLOW_STACK: (AtomicUsize, AtomicUsize) = (AtomicUsize::new(0), AtomicUsize::new(0));

/// The thread that crashed, which needn't be the one writing the note.
struct Crashed {
    thread: u32,
    /// Its stack's lowest and highest address.
    stack: (usize, usize),
}

impl Crashed {
    fn here() -> Crashed {
        let (mut low, mut high) = (0usize, 0usize);
        // SAFETY: both point at locals.
        unsafe { windows::Win32::System::Threading::GetCurrentThreadStackLimits(&mut low, &mut high) };
        // SAFETY: no preconditions.
        Crashed { thread: unsafe { GetCurrentThreadId() }, stack: (low, high) }
    }

    fn on_main(&self) -> bool {
        self.thread == MAIN_THREAD.load(Ordering::Relaxed)
    }

    /// A handle to ask Windows for the thread's name with, or null. Never closed:
    /// the process is ending.
    fn handle(&self) -> *mut c_void {
        // SAFETY: no preconditions; a thread that's gone gives null.
        unsafe {
            if self.thread == GetCurrentThreadId() {
                GetCurrentThread()
            } else {
                OpenThread(THREAD_QUERY_LIMITED_INFORMATION, 0, self.thread)
            }
        }
    }
}

/// From now on, a crash outside Rust leaves a note at `path`. Call once, on
/// the main thread; later calls do nothing.
pub fn install(path: &Path) {
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    if PATH.set(wide).is_err() {
        return;
    }
    // SAFETY: no preconditions.
    MAIN_THREAD.store(unsafe { GetCurrentThreadId() }, Ordering::Relaxed);
    start_overflow_writer();
    // SAFETY: `filter` lives for the whole program and only reads what it's given.
    let previous = unsafe { SetUnhandledExceptionFilter(Some(filter)) };
    if let Some(previous) = previous {
        PREVIOUS.store(previous as usize, Ordering::Release);
    }
    // SAFETY: `veh_filter` lives for the whole program, only notes non-continuable
    // fatal codes that bypass `SetUnhandledExceptionFilter`, and always returns
    // `EXCEPTION_CONTINUE_SEARCH`.
    let _ = unsafe { AddVectoredExceptionHandler(0, Some(veh_filter)) };
}

/// Starts the thread that notes a stack overflow. It sleeps until there's one.
fn start_overflow_writer() {
    // SAFETY: two events of this process alone, with no name; null when there's none.
    let [ask, written] =
        std::array::from_fn(|_| unsafe { CreateEventW(std::ptr::null(), 0, 0, std::ptr::null()) } as usize);
    if ask == 0 || written == 0 {
        return;
    }
    let writer = std::thread::Builder::new().name("crash-note".into()).spawn(move || {
        // SAFETY: the events are never closed.
        if unsafe { WaitForSingleObject(ask as *mut c_void, INFINITE) } != 0 {
            return;
        }
        let crashed = Crashed {
            thread: OVERFLOW_THREAD.load(Ordering::Acquire),
            stack: (OVERFLOW_STACK.0.load(Ordering::Acquire), OVERFLOW_STACK.1.load(Ordering::Acquire)),
        };
        // SAFETY: the crashed thread waits in `hand_over`, or goes on ending the
        // process from there, so its records and its stack stay as they are.
        unsafe {
            note(OVERFLOW_INFO.load(Ordering::Acquire) as *const EXCEPTION_POINTERS, &crashed);
            SetEvent(written as *mut c_void);
        }
    });
    if writer.is_ok() {
        let _ = OVERFLOW_EVENTS.set((ask, written));
    }
}

/// Has the writer note the stack overflow `info` describes, on this thread, and
/// waits for it. Needs next to no stack itself.
#[inline(never)]
fn hand_over(info: *const EXCEPTION_POINTERS) {
    let Some(&(ask, written)) = OVERFLOW_EVENTS.get() else { return };
    let crashed = Crashed::here();
    OVERFLOW_INFO.store(info as usize, Ordering::Release);
    OVERFLOW_THREAD.store(crashed.thread, Ordering::Release);
    OVERFLOW_STACK.0.store(crashed.stack.0, Ordering::Release);
    OVERFLOW_STACK.1.store(crashed.stack.1, Ordering::Release);
    // SAFETY: the events are never closed.
    unsafe {
        if SetEvent(ask as *mut c_void) != 0 {
            WaitForSingleObject(written as *mut c_void, OVERFLOW_WAIT_MS);
        }
    }
}

/// The exception's code.
///
/// # Safety
/// `info` is null or the `EXCEPTION_POINTERS` of a crash.
unsafe fn code_of(info: *const EXCEPTION_POINTERS) -> Option<u32> {
    // SAFETY: as the caller promises; Windows fills in the record.
    unsafe { info.as_ref().and_then(|i| i.ExceptionRecord.as_ref()) }.map(|r| r.ExceptionCode.0 as u32)
}

/// Fatal non-continuable exception codes that Windows can terminate on without
/// invoking `SetUnhandledExceptionFilter`.
fn is_vectored_fatal(code: u32) -> bool {
    matches!(code, HEAP_CORRUPTION | FATAL_USER_CALLBACK)
}

unsafe extern "system" fn veh_filter(info: *mut EXCEPTION_POINTERS) -> i32 {
    // SAFETY: Windows passes this thread's exception record for this call.
    let code = unsafe { code_of(info.cast_const()) };
    if code.is_some_and(is_vectored_fatal) && !NOTING.swap(true, Ordering::AcqRel) {
        // SAFETY: `info` is this thread's crash record, valid for this call.
        unsafe { note(info.cast_const(), &Crashed::here()) };
    }
    EXCEPTION_CONTINUE_SEARCH
}

/// Notes a fatal abort (such as `qFatal`, which ends via `__fastfail` and
/// exception `c0000409`, bypassing Windows' exception filters) before the
/// process terminates (#1354). `cause` must already be single-line redacted
/// ASCII text.
pub fn note_fatal(cause: &str) {
    let Some(path) = PATH.get() else { return };
    if NOTING.swap(true, Ordering::AcqRel) {
        return;
    }
    let Some(file) = NoteFile::create(path) else { return };
    let mut line = Line::new();
    let at = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let _ = write!(line, "nectarlink-native-crash 1\nat {at}\ncode {FAST_FAIL:08x}\n");
    file.write(&mut line);
    if !cause.is_empty() {
        line.push_str("cause ");
        for byte in cause.bytes().take(200) {
            if byte.is_ascii_graphic() || byte == b' ' {
                line.push(byte);
            }
        }
        line.push(b'\n');
        file.write(&mut line);
    }
    let here = Crashed::here();
    if here.on_main() {
        line.push_str("thread main\n");
        file.write(&mut line);
    }
    // SAFETY: walks this thread's live stack from a captured context.
    unsafe {
        walk_current(here.stack, |noted| {
            format_frame(&mut line, noted);
            file.write(&mut line);
        });
    }
    if !here.on_main() {
        thread_name(&mut line, here.handle());
        file.write(&mut line);
    }
}

unsafe extern "system" fn filter(info: *const EXCEPTION_POINTERS) -> i32 {
    if !NOTING.swap(true, Ordering::AcqRel) {
        // SAFETY: Windows passes the crash's own records, valid for this call.
        unsafe {
            if code_of(info) == Some(STACK_OVERFLOW) {
                hand_over(info);
            } else {
                note(info, &Crashed::here());
            }
        }
    }
    let previous = PREVIOUS.load(Ordering::Acquire);
    if previous != 0 {
        // SAFETY: the address came from `SetUnhandledExceptionFilter` as a `Filter`.
        let previous = unsafe { std::mem::transmute::<usize, Filter>(previous) };
        // SAFETY: passes on exactly what Windows gave this filter.
        return unsafe { previous(info) };
    }
    EXCEPTION_CONTINUE_SEARCH
}

/// Writes the note for the crash `info` describes. Never inlined: its buffers would
/// take the last of a used-up stack in `filter`, before that hands it over.
///
/// # Safety
/// `info` is null or the `EXCEPTION_POINTERS` of a crash on the thread `crashed`,
/// which is this one or one that stays where it is meanwhile.
#[inline(never)]
unsafe fn note(info: *const EXCEPTION_POINTERS, crashed: &Crashed) {
    let Some(path) = PATH.get() else { return };
    // SAFETY: as the caller promises.
    let Some(info) = (unsafe { info.as_ref() }) else { return };
    // SAFETY: Windows fills in the record for the crash.
    let Some(record) = (unsafe { info.ExceptionRecord.as_ref() }) else { return };
    let code = record.ExceptionCode.0 as u32;
    let Some(file) = NoteFile::create(path) else { return };
    let mut line = Line::new();
    let at = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let _ = write!(line, "nectarlink-native-crash 1\nat {at}\ncode {code:08x}\n");
    file.write(&mut line);
    if (code == ACCESS_VIOLATION || code == IN_PAGE_ERROR) && record.NumberParameters >= 2 {
        let kind = match record.ExceptionInformation[0] {
            0 => "read",
            1 => "write",
            8 => "execute",
            _ => "other",
        };
        let _ = write!(line, "access {kind} ");
        let address = record.ExceptionInformation[1];
        place(&mut line, address);
        let elsewhere = line.buf[..line.len].ends_with(b"elsewhere");
        line.push(b'\n');
        file.write(&mut line);
        // A line of its own: versions that don't know it skip it.
        if elsewhere {
            let _ = writeln!(line, "memory {}", memory_at(address));
            file.write(&mut line);
        }
    }
    if crashed.on_main() {
        line.push_str("thread main\n");
        file.write(&mut line);
    }
    // SAFETY: `info` is that thread's crash, as `note` requires.
    unsafe {
        walk(info, crashed.stack, |noted| {
            format_frame(&mut line, noted);
            file.write(&mut line);
        })
    };
    // Last: Windows allocates the name, and the heap may be what broke.
    // Skip entirely on heap corruption so we never touch the broken heap.
    if code != HEAP_CORRUPTION && !crashed.on_main() {
        thread_name(&mut line, crashed.handle());
        file.write(&mut line);
    }
}

/// The note file, open for writing.
struct NoteFile(*mut c_void);

impl NoteFile {
    fn create(path: &[u16]) -> Option<NoteFile> {
        // SAFETY: `path` is NUL-terminated; the other arguments are plain values.
        let handle = unsafe {
            CreateFileW(
                path.as_ptr(),
                GENERIC_WRITE,
                0,
                std::ptr::null(),
                CREATE_ALWAYS,
                FILE_ATTRIBUTE_NORMAL,
                std::ptr::null_mut(),
            )
        };
        (!handle.is_null() && handle as isize != INVALID_HANDLE_VALUE).then_some(NoteFile(handle))
    }

    /// Writes `line` out and empties it.
    fn write(&self, line: &mut Line) {
        let mut written = 0u32;
        // SAFETY: the handle is open and the buffer holds `len` bytes.
        let _ = unsafe {
            WriteFile(self.0, line.buf.as_ptr(), line.len as u32, &mut written, std::ptr::null_mut())
        };
        line.len = 0;
    }
}

impl Drop for NoteFile {
    fn drop(&mut self) {
        // SAFETY: the handle came from `CreateFileW` and is closed once.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// Text built on the stack: what doesn't fit is cut off.
struct Line {
    buf: [u8; 512],
    len: usize,
}

impl Line {
    fn new() -> Line {
        Line { buf: [0; 512], len: 0 }
    }

    fn push(&mut self, byte: u8) {
        if self.len < self.buf.len() {
            self.buf[self.len] = byte;
            self.len += 1;
        }
    }

    fn push_str(&mut self, text: &str) {
        for &byte in text.as_bytes() {
            self.push(byte);
        }
    }
}

impl std::fmt::Write for Line {
    fn write_str(&mut self, text: &str) -> std::fmt::Result {
        self.push_str(text);
        Ok(())
    }
}

/// Where `address` is, without the address itself: `null+0x10`, a module
/// and the offset into it (`Qt6Quick.dll+0x1a2b3c`), or `elsewhere`.
fn place(line: &mut Line, address: usize) {
    if address < NULL_REGION {
        let _ = write!(line, "null+0x{address:x}");
        return;
    }
    let mut base = std::ptr::null_mut();
    // SAFETY: only looks the address up in the loaded modules' list.
    let found = unsafe { RtlPcToFileHeader(address as *const c_void, &mut base) };
    if found.is_null() || base.is_null() {
        line.push_str("elsewhere");
        return;
    }
    module_name(line, HMODULE(base));
    let _ = write!(line, "+0x{:x}", address - base as usize);
}

/// What Windows has at an address outside every module, in a word of
/// `crash_events::MEMORY`, never the address (#1742). `none`: no program can have
/// memory there, so the pointer was never one, or was overwritten. `free` and
/// `reserved`: nothing there now, as after giving memory back. `protected`: not to be
/// touched. `held`: memory in use, touched in a way it doesn't allow.
fn memory_at(address: usize) -> &'static str {
    // Programs get the lower half. For an address that isn't even one, the
    // processor doesn't say which, and Windows passes on all ones.
    if address >> 47 != 0 {
        return "none";
    }
    let mut found = MEMORY_BASIC_INFORMATION::default();
    // SAFETY: only asks about the address; `found` is writable and as long as said.
    let len = unsafe {
        VirtualQuery(Some(address as *const c_void), &mut found, size_of::<MEMORY_BASIC_INFORMATION>())
    };
    match found.State {
        _ if len == 0 => "none",
        MEM_FREE => "free",
        MEM_RESERVE => "reserved",
        MEM_COMMIT if found.Protect.0 & (PAGE_NOACCESS.0 | PAGE_GUARD.0) != 0 => "protected",
        _ => "held",
    }
}

/// The file name (without its folder) of the module at `module`. Anything
/// but letters, digits, dots, dashes and underscores comes out as `?`.
fn module_name(line: &mut Line, module: HMODULE) {
    let mut path = [0u16; 260];
    // SAFETY: `module` is a loaded module's base and `path` is writable.
    let len = unsafe { GetModuleFileNameW(Some(module), &mut path) } as usize;
    let path = &path[..len.min(path.len())];
    let name = match path.iter().rposition(|&c| c == u16::from(b'\\') || c == u16::from(b'/')) {
        Some(slash) => &path[slash + 1..],
        None => path,
    };
    if name.is_empty() {
        line.push_str("<unknown>");
        return;
    }
    for &unit in name {
        let byte =
            u8::try_from(unit).ok().filter(|&b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'));
        line.push(byte.unwrap_or(b'?'));
    }
}

/// `thread <name>`, from the name Rust or Qt gave `thread` (a handle), or nothing.
fn thread_name(line: &mut Line, thread: *mut c_void) {
    if thread.is_null() {
        return;
    }
    let mut name: *mut u16 = std::ptr::null_mut();
    // SAFETY: asks for a thread's description by a handle that's open; Windows
    // allocates it.
    let result = unsafe { GetThreadDescription(thread, &mut name) };
    if result < 0 || name.is_null() {
        return;
    }
    let mut len = 0;
    // SAFETY: the description is NUL-terminated; at most 64 characters are read.
    while len < 64 && unsafe { *name.add(len) } != 0 {
        len += 1;
    }
    if len > 0 {
        line.push_str("thread ");
        for i in 0..len {
            // SAFETY: within the `len` characters counted above.
            let unit = unsafe { *name.add(i) };
            let byte = u8::try_from(unit).ok().filter(|&b| b.is_ascii_graphic() || b == b' ');
            line.push(byte.unwrap_or(b'?'));
        }
        line.push(b'\n');
    }
    // SAFETY: Windows allocated it with `LocalAlloc` for this call.
    unsafe { LocalFree(name.cast()) };
}

/// What the note says of the stack, line by line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Noted {
    /// A return address, and how often it's there in a row.
    Frame(usize, usize),
    /// So many frames that aren't noted.
    #[cfg(any(target_arch = "x86_64", test))]
    Skipped(usize),
}

/// Formats one `frame` line into `line`, appending ` x<count>` when a run of
/// identical return addresses was collapsed (`count > 1`), or a `skipped` line.
fn format_frame(line: &mut Line, noted: Noted) {
    match noted {
        Noted::Frame(pc, count) => {
            line.push_str("frame ");
            place(line, pc);
            if count > 1 {
                let _ = write!(line, " x{count}");
            }
        }
        #[cfg(any(target_arch = "x86_64", test))]
        Noted::Skipped(count) => {
            let _ = write!(line, "skipped {count}");
        }
    }
    line.push(b'\n');
}

/// Collapses runs of consecutive identical return addresses into one frame each
/// without allocating, so recursive teardowns don't crowd out their callers
/// (#1483). The first [`INNERMOST`] are passed on as they come, as nobody knows how
/// far the walk gets, and the last [`OUTERMOST`] once it's over.
#[cfg(any(target_arch = "x86_64", test))]
struct FrameCollapser {
    pending: Option<(usize, usize)>,
    /// Finished runs so far.
    runs: usize,
    /// The last runs after the innermost ones, each at its number modulo the length.
    outer: [(usize, usize); OUTERMOST],
}

#[cfg(any(target_arch = "x86_64", test))]
impl FrameCollapser {
    fn new() -> Self {
        Self { pending: None, runs: 0, outer: [(0, 0); OUTERMOST] }
    }

    /// Feeds the next unwound return address.
    fn push(&mut self, pc: usize, emit: impl FnMut(Noted)) {
        if let Some((last, count)) = &mut self.pending
            && *last == pc
        {
            *count = count.saturating_add(1);
            return;
        }
        if let Some(run) = self.pending.replace((pc, 1)) {
            self.keep(run, emit);
        }
    }

    fn keep(&mut self, (pc, count): (usize, usize), mut emit: impl FnMut(Noted)) {
        if self.runs < INNERMOST {
            emit(Noted::Frame(pc, count));
        } else {
            self.outer[self.runs % OUTERMOST] = (pc, count);
        }
        self.runs += 1;
    }

    /// Emits what's left once the walk stops.
    fn finish(mut self, mut emit: impl FnMut(Noted)) {
        if let Some(run) = self.pending.take() {
            self.keep(run, &mut emit);
        }
        let first = self.runs.saturating_sub(OUTERMOST).max(INNERMOST);
        if first > INNERMOST {
            emit(Noted::Skipped(first - INNERMOST));
        }
        for run in first..self.runs {
            let (pc, count) = self.outer[run % OUTERMOST];
            emit(Noted::Frame(pc, count));
        }
    }
}

/// Calls `frame` with what [`FrameCollapser`] keeps of the crashed thread's
/// stack, innermost first, starting where it crashed: the unwind data Windows
/// uses for exceptions, read from the crash's own registers.
///
/// # Safety
/// `info` is the `EXCEPTION_POINTERS` of a crash on the thread `stack` belongs to,
/// which is this one or one that stays where it is meanwhile.
#[cfg(target_arch = "x86_64")]
unsafe fn walk(info: &EXCEPTION_POINTERS, stack: (usize, usize), frame: impl FnMut(Noted)) {
    // SAFETY: Windows fills in the registers for the crash.
    let Some(start) = (unsafe { info.ContextRecord.as_ref() }) else { return };
    // SAFETY: `start` is that thread's crash context.
    unsafe { walk_context(start, stack, frame) };
}

#[cfg(target_arch = "x86_64")]
unsafe fn walk_current(stack: (usize, usize), frame: impl FnMut(Noted)) {
    use windows::Win32::System::Diagnostics::Debug::{CONTEXT, RtlCaptureContext};

    #[repr(C, align(16))]
    struct Aligned(CONTEXT);

    let mut context = Aligned(CONTEXT::default());
    // SAFETY: `context.0` is 16-byte aligned and writable.
    unsafe { RtlCaptureContext(&mut context.0) };
    // SAFETY: `context.0` was just captured on this thread.
    unsafe { walk_context(&context.0, stack, frame) };
}

#[cfg(target_arch = "x86_64")]
unsafe fn walk_context(
    start: &windows::Win32::System::Diagnostics::Debug::CONTEXT,
    (low, high): (usize, usize),
    mut frame: impl FnMut(Noted),
) {
    use windows::Win32::System::Diagnostics::Debug::{
        CONTEXT, RtlLookupFunctionEntry, RtlVirtualUnwind, UNW_FLAG_NHANDLER,
    };

    // The unwinder writes whole XMM registers into it.
    #[repr(C, align(16))]
    struct Aligned(CONTEXT);

    let mut context = Aligned(*start);
    let on_stack = |sp: u64| (low as u64..high as u64).contains(&sp);
    let mut collapser = FrameCollapser::new();
    for depth in 0..MAX_WALK_STEPS {
        let pc = context.0.Rip;
        let sp = context.0.Rsp;
        if depth > 0 && (pc == 0 || !on_stack(sp)) {
            break;
        }
        // Where it crashed counts whatever state the stack is in.
        collapser.push(pc as usize, &mut frame);
        if !on_stack(sp) {
            break;
        }
        let mut base = 0u64;
        // SAFETY: only looks `pc` up in the loaded modules' unwind tables.
        let entry = unsafe { RtlLookupFunctionEntry(pc, &mut base, None) };
        if entry.is_null() {
            // No unwind data: a leaf function, or a call through a null or
            // stale pointer to where no code is. Either way the caller's
            // return address is on top of the stack. Only trusted for the
            // frame that crashed; past it, the stack is lost.
            if depth > 0 || !on_stack(sp + 8) {
                break;
            }
            // SAFETY: `sp` is inside the crashed thread's stack, checked above.
            context.0.Rip = unsafe { (sp as *const u64).read_unaligned() };
            context.0.Rsp = sp + 8;
        } else {
            let mut handler_data = std::ptr::null_mut();
            let mut establisher = 0u64;
            // SAFETY: `entry` and `base` came from the lookup for `pc`, and
            // the context is a copy this owns.
            unsafe {
                RtlVirtualUnwind(
                    UNW_FLAG_NHANDLER,
                    base,
                    pc,
                    entry,
                    &mut context.0,
                    &mut handler_data,
                    &mut establisher,
                    None,
                )
            };
            // A stack that doesn't grow back up is a broken one.
            if context.0.Rsp <= sp {
                break;
            }
        }
    }
    collapser.finish(frame);
}

/// A stack on one line, innermost first, as a note has it frame by frame: for a
/// thread that's stuck rather than crashed (`window_stuck`).
///
/// # Safety
/// `start` is where a thread is, and `stack` the limits of its stack, or of a copy
/// that `start` points into. Neither changes meanwhile.
#[cfg(target_arch = "x86_64")]
pub(super) unsafe fn stack_text(
    start: &windows::Win32::System::Diagnostics::Debug::CONTEXT,
    stack: (usize, usize),
) -> String {
    let mut text = String::new();
    // SAFETY: as the caller promises.
    unsafe {
        walk_context(start, stack, |noted| {
            let mut line = Line::new();
            format_frame(&mut line, noted);
            let line = String::from_utf8_lossy(&line.buf[..line.len]);
            if !text.is_empty() {
                text.push_str(" < ");
            }
            text.push_str(line.trim_end().trim_start_matches("frame "));
        });
    }
    text
}

/// Elsewhere (Windows on Arm), only the frame that crashed.
///
/// # Safety
/// `info` is the `EXCEPTION_POINTERS` of a crash.
#[cfg(not(target_arch = "x86_64"))]
unsafe fn walk(info: &EXCEPTION_POINTERS, _stack: (usize, usize), mut frame: impl FnMut(Noted)) {
    // SAFETY: Windows fills in the record for the crash.
    if let Some(record) = unsafe { info.ExceptionRecord.as_ref() } {
        frame(Noted::Frame(record.ExceptionAddress as usize, 1));
    }
}

#[cfg(not(target_arch = "x86_64"))]
unsafe fn walk_current(_stack: (usize, usize), _frame: impl FnMut(Noted)) {}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(line: &Line) -> &str {
        std::str::from_utf8(&line.buf[..line.len]).unwrap()
    }

    #[test]
    fn places_name_null_pointers_and_modules_never_addresses() {
        let mut line = Line::new();
        place(&mut line, 0x10);
        assert_eq!(text(&line), "null+0x10");

        // An address inside this test's own executable.
        let mut line = Line::new();
        place(&mut line, places_name_null_pointers_and_modules_never_addresses as fn() as usize);
        let here = text(&line).to_owned();
        let (module, offset) = here.split_once("+0x").unwrap();
        assert!(module.to_ascii_lowercase().ends_with(".exe"), "{here}");
        assert!(u64::from_str_radix(offset, 16).is_ok(), "{here}");

        // The heap belongs to no module.
        let heap = Box::new(0u64);
        let mut line = Line::new();
        place(&mut line, &*heap as *const u64 as usize);
        assert_eq!(text(&line), "elsewhere");
    }

    #[test]
    fn an_address_outside_every_module_says_what_is_there() {
        use windows::Win32::System::Memory::{MEM_RELEASE, PAGE_READWRITE, VirtualAlloc, VirtualFree};

        assert_eq!(memory_at(usize::MAX), "none");
        assert_eq!(memory_at(0x1234_5678_9abc_def0), "none");
        let heap = Box::new(0u64);
        assert_eq!(memory_at(&*heap as *const u64 as usize), "held");
        for (kind, protect, word) in [
            (MEM_RESERVE, PAGE_READWRITE, "reserved"),
            (MEM_RESERVE | MEM_COMMIT, PAGE_NOACCESS, "protected"),
            (MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE, "held"),
        ] {
            // SAFETY: new memory of this test's own, which is never touched.
            let at = unsafe { VirtualAlloc(None, 0x1_0000, kind, protect) };
            assert!(!at.is_null());
            assert_eq!(memory_at(at as usize), word);
            // SAFETY: allocated above, given back once.
            unsafe { VirtualFree(at, 0, MEM_RELEASE) }.unwrap();
        }
        for word in ["none", "free", "reserved", "protected", "held"] {
            assert!(crate::crash_events::MEMORY.contains(&word), "{word}");
        }
    }

    #[test]
    fn long_lines_are_cut_not_overrun() {
        let mut line = Line::new();
        for _ in 0..100 {
            line.push_str("0123456789");
        }
        assert_eq!(line.len, line.buf.len());
    }

    #[test]
    fn vectored_handler_only_claims_non_continuable_fatal_codes() {
        assert!(is_vectored_fatal(HEAP_CORRUPTION));
        assert!(is_vectored_fatal(FATAL_USER_CALLBACK));
        // Normal exceptions (caught C++, access violations, breakpoints) stay
        // with the unhandled-exception filter so handled ones are never noted.
        assert!(!is_vectored_fatal(ACCESS_VIOLATION));
        assert!(!is_vectored_fatal(0xE06D_7363));
        assert!(!is_vectored_fatal(0x406D_1388));
        assert!(!is_vectored_fatal(STACK_OVERFLOW));
    }

    /// Uses up the stack of the thread it's called on.
    #[inline(never)]
    fn overflow(depth: usize) -> usize {
        let room = std::hint::black_box([depth as u8; 512]);
        if std::hint::black_box(depth) == usize::MAX {
            return 0;
        }
        overflow(depth + 1) + usize::from(room[depth % room.len()])
    }

    /// #1604's report had only `ntdll.dll+0x31cf6`: the thread had no stack left to
    /// note who called it. In a process of its own, as it ends that process.
    #[test]
    fn a_stack_overflow_is_noted_with_its_thread_and_stack() {
        use windows::Win32::System::Diagnostics::Debug::{SEM_NOGPFAULTERRORBOX, SetErrorMode};

        const NOTE: &str = "NECTARLINK_TEST_OVERFLOW_NOTE";
        if let Some(path) = std::env::var_os(NOTE) {
            // SAFETY: no error window, which would wait for someone to close it.
            unsafe { SetErrorMode(SEM_NOGPFAULTERRORBOX) };
            install(Path::new(&path));
            let thread = std::thread::Builder::new().name("overflows".into()).spawn(|| overflow(0));
            let _ = thread.unwrap().join();
            unreachable!("the process ends with the thread");
        }
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("note.txt");
        let (_, module) = module_path!().split_once("::").unwrap();
        let test = format!("{module}::a_stack_overflow_is_noted_with_its_thread_and_stack");
        let run = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", &test])
            .env(NOTE, &path)
            .output()
            .unwrap();
        assert!(!run.status.success());
        let note = std::fs::read_to_string(&path).expect("a note was written");
        assert!(note.contains("\ncode c00000fd\n"), "{note}");
        #[cfg(target_arch = "x86_64")]
        assert!(
            note.lines().any(|l| l.starts_with("frame ") && l.contains(".exe+0x") && l.contains(" x")),
            "{note}"
        );
        // Where the thread began is there too, past all of that.
        #[cfg(target_arch = "x86_64")]
        {
            let last = note.lines().rfind(|l| l.starts_with("frame ")).unwrap();
            assert!(last.to_ascii_lowercase().contains("ntdll.dll+0x"), "{note}");
        }
        assert!(note.contains("\nthread overflows\n"), "{note}");
    }

    fn collapse(pcs: impl IntoIterator<Item = usize>) -> Vec<Noted> {
        let mut out = Vec::new();
        let mut collapser = FrameCollapser::new();
        for pc in pcs {
            collapser.push(pc, |noted| out.push(noted));
        }
        collapser.finish(|noted| out.push(noted));
        out
    }

    fn once(pcs: impl IntoIterator<Item = usize>) -> Vec<Noted> {
        pcs.into_iter().map(|pc| Noted::Frame(pc, 1)).collect()
    }

    #[test]
    fn repeated_recursive_frames_collapse_so_outer_callers_fit() {
        // #1483: 11 recursive teardown frames cut off the caller.
        let mut stack = vec![0x1000, 0x2000];
        stack.extend(std::iter::repeat_n(0x3000, 11));
        stack.extend([0x4000, 0x5000, 0x6000]);
        let mut expected = once([0x1000, 0x2000, 0x3000, 0x4000, 0x5000, 0x6000]);
        expected[2] = Noted::Frame(0x3000, 11);
        assert_eq!(collapse(stack), expected);
        // Frames that take turns stay separate.
        assert_eq!(collapse([1, 2, 1, 2]), once([1, 2, 1, 2]));
        assert_eq!(collapse([9; 300]), [Noted::Frame(9, 300)]);
        assert_eq!(collapse([]), []);
    }

    #[test]
    fn a_deep_stack_keeps_both_its_ends() {
        let all = INNERMOST + OUTERMOST;
        for frames in [INNERMOST - 1, INNERMOST, INNERMOST + 1, all] {
            assert_eq!(collapse(1..=frames), once(1..=frames), "{frames}");
        }
        for frames in [all + 1, all + 2, all + 7, 5000] {
            let mut expected = once(1..=INNERMOST);
            expected.push(Noted::Skipped(frames - all));
            expected.extend(once(frames - OUTERMOST + 1..=frames));
            assert_eq!(collapse(1..=frames), expected, "{frames}");
        }
        // A run at the very end keeps its count.
        let noted = collapse((1..=40).chain([41; 3]));
        assert_eq!(noted.last(), Some(&Noted::Frame(41, 3)));
        assert_eq!(noted.len(), all + 1);
    }

    #[test]
    fn the_innermost_frames_are_noted_before_the_walk_is_over() {
        let mut collapser = FrameCollapser::new();
        let mut noted = Vec::new();
        for pc in 0..=INNERMOST {
            collapser.push(pc, |frame| noted.push(frame));
        }
        assert_eq!(noted, once(0..INNERMOST));
    }

    #[test]
    fn format_frame_notes_repeat_count_only_when_repeated() {
        let mut line = Line::new();
        format_frame(&mut line, Noted::Frame(0x10, 1));
        assert_eq!(text(&line), "frame null+0x10\n");

        let mut line = Line::new();
        format_frame(&mut line, Noted::Frame(0x10, 11));
        assert_eq!(text(&line), "frame null+0x10 x11\n");

        let mut line = Line::new();
        format_frame(&mut line, Noted::Skipped(240));
        assert_eq!(text(&line), "skipped 240\n");
    }
}
