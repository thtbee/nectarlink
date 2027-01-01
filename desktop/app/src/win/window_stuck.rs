// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Notes in the log where the thread that draws the app's windows is stuck
//! when it stops answering (#1923): its stack, as module plus offset, like a
//! crash's (`crash_note`). Never memory contents, never an address.
//!
//! A thread of its own looks every few seconds, by Windows' own measure of an
//! app that doesn't respond, which costs the window's thread nothing: it isn't
//! asked, so it isn't woken. While the app starts there's no window to go by: a
//! start that takes longer than 10 s is noted the same way.
//!
//! The stuck thread may hold any lock there is, the heap's and the loader's
//! too. So it's only held still while its registers and its stack are copied,
//! into memory that was there before, and nothing is called meanwhile that
//! could need a lock. The copy is read once it runs again. If reading it does
//! get stuck on a lock, only this thread is.

#![allow(unsafe_code)]

use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

use nectarlink_desktop_logic::window_watch::{LOOK_EVERY, Looks, Say};
use windows::Win32::{
    Graphics::Dwm::DwmFlush,
    System::{
        Diagnostics::Debug::IsDebuggerPresent,
        Threading::{GetCurrentThreadId, GetCurrentThreadStackLimits},
    },
    UI::WindowsAndMessaging::IsHungAppWindow,
};

use super::{limited::Limited, tray};

/// A thread to look at.
#[derive(Debug, Clone, Copy)]
struct Watched {
    /// Only x64's stacks are read.
    #[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
    thread: u32,
    /// Its stack's lowest and highest address.
    #[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
    stack: (usize, usize),
}

impl Watched {
    fn this_thread() -> Watched {
        let (mut low, mut high) = (0usize, 0usize);
        // SAFETY: both point at locals; the other call has no preconditions.
        unsafe {
            GetCurrentThreadStackLimits(&mut low, &mut high);
            Watched { thread: GetCurrentThreadId(), stack: (low, high) }
        }
    }
}

/// Set once the app's start is over and the windows' thread takes messages.
static TAKES_MESSAGES: AtomicBool = AtomicBool::new(false);
/// The most stacks noted of one stall, each of another place.
const MOST_STACKS: usize = 3;

/// Looks after the calling thread from now on, which has to be the one that
/// starts the app and then draws its windows.
pub fn start() {
    let window_thread = Watched::this_thread();
    nectarlink_core::threads::spawn("window-watch", move || watch(window_thread));
}

/// The start is over: from now on the windows say whether their thread answers.
pub fn window_takes_over() {
    TAKES_MESSAGES.store(true, Ordering::Release);
}

fn watch(window_thread: Watched) {
    let mut looks = Looks::new();
    let mut last = Instant::now();
    let mut stacks: Vec<String> = Vec::new();
    loop {
        std::thread::sleep(LOOK_EVERY);
        // Quitting has a deadline of its own (`quit_watchdog`).
        if crate::SHUTTING_DOWN.load(Ordering::Acquire) {
            return;
        }
        let gap = last.elapsed();
        last = Instant::now();
        match looks.look(gap, is_stuck()) {
            Say::Nothing => {}
            Say::Stuck(so_far) => {
                // Before its stack is read, which may not come to an end.
                tracing::warn!(
                    seconds = so_far.as_secs(),
                    state = crate::open_steps::current(),
                    starting = !TAKES_MESSAGES.load(Ordering::Acquire),
                    "the window doesn't answer"
                );
                stacks.clear();
                note_stack(&mut stacks, window_thread, so_far);
            }
            Say::Still(so_far) => note_stack(&mut stacks, window_thread, so_far),
            Say::Back(after) => tracing::info!(seconds = after.as_secs(), "the window answers again"),
        }
    }
}

/// Notes where the thread is, unless it was there before in this stall.
fn note_stack(noted: &mut Vec<String>, window_thread: Watched, so_far: Duration) {
    if noted.len() == MOST_STACKS {
        return;
    }
    let step = crate::open_steps::current();
    let Some(stack) = stack_of(window_thread) else { return };
    if noted.contains(&stack) {
        return;
    }
    tracing::warn!(
        seconds = so_far.as_secs(),
        state = step,
        location = %stack,
        "where the window is stuck, innermost first"
    );
    noted.push(stack);
}

/// Whether the start isn't over yet, or else whether Windows says that the
/// tray's hidden window, and with it every window of its thread, hasn't taken a
/// message for 5 s. Not one that waits for some.
fn is_stuck() -> bool {
    // SAFETY: a plain query.
    if unsafe { IsDebuggerPresent() }.as_bool() {
        return false;
    }
    if !TAKES_MESSAGES.load(Ordering::Acquire) {
        return true;
    }
    // SAFETY: a plain query; a window that's gone isn't stuck.
    tray::window().is_some_and(|window| unsafe { IsHungAppWindow(window) }.as_bool())
}

#[cfg(not(target_arch = "x86_64"))]
fn stack_of(_: Watched) -> Option<String> {
    None
}

/// Where `watched` is, innermost first. Not for the calling thread.
#[cfg(target_arch = "x86_64")]
fn stack_of(watched: Watched) -> Option<String> {
    use windows::Win32::{
        Foundation::CloseHandle,
        System::Threading::{OpenThread, THREAD_GET_CONTEXT, THREAD_SUSPEND_RESUME},
    };

    // SAFETY: no preconditions; a thread that's gone gives an error.
    let thread =
        unsafe { OpenThread(THREAD_GET_CONTEXT | THREAD_SUSPEND_RESUME, false, watched.thread) }.ok()?;
    // SAFETY: the handle is that thread's, with the rights this needs.
    let copied = unsafe { copied::Stack::of(thread.0, watched.stack) };
    // SAFETY: opened above and closed once.
    let _ = unsafe { CloseHandle(thread) };
    Some(copied?.text())
}

#[cfg(target_arch = "x86_64")]
mod copied {
    use std::ffi::c_void;

    use windows::Win32::System::Diagnostics::Debug::{CONTEXT, CONTEXT_FULL_AMD64};

    // Not the `windows` crate's: their errors ask COM for its error, which may
    // need a lock that the thread held still has.
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SuspendThread(thread: *mut c_void) -> u32;
        fn ResumeThread(thread: *mut c_void) -> u32;
        fn GetThreadContext(thread: *mut c_void, context: *mut CONTEXT) -> i32;
    }

    /// What Windows wants of the address it writes registers to.
    #[repr(C, align(16))]
    struct Aligned(CONTEXT);

    /// A thread's registers and the part of its stack in use, with every
    /// pointer into that stack pointing into the copy.
    pub(super) struct Stack {
        registers: Aligned,
        copy: Vec<u128>,
    }

    impl Stack {
        /// Copies the stack between `low` and `high` of `thread`, which stands
        /// still meanwhile: some microseconds.
        ///
        /// # Safety
        /// `thread` is an open handle to another thread of this process, with the
        /// rights to hold it and read its registers, and `low` and `high` are its
        /// stack's limits.
        pub(super) unsafe fn of(thread: *mut c_void, (low, high): (usize, usize)) -> Option<Stack> {
            const SLOT: usize = size_of::<u128>();
            // All of it, as how much is in use isn't known yet. What isn't written
            // to never takes up memory.
            let mut copy: Vec<u128> = Vec::with_capacity(high.checked_sub(low)?.div_ceil(SLOT));
            let mut registers = Aligned(CONTEXT { ContextFlags: CONTEXT_FULL_AMD64, ..CONTEXT::default() });
            // SAFETY: as the caller promises. From here until it's resumed nothing
            // may allocate, log, panic or take a lock: that thread may have it.
            if unsafe { SuspendThread(thread) } == u32::MAX {
                return None;
            }
            // SAFETY: the thread is held, and `registers` is aligned and says what to read.
            let read = unsafe { GetThreadContext(thread, &mut registers.0) } != 0;
            let from = registers.0.Rsp as usize & !(SLOT - 1);
            let usable = read && from >= low && from < high;
            if usable {
                // SAFETY: a stack is there from its pointer up to its end, which the
                // copy has room for, and the thread that changes it is held.
                unsafe {
                    std::ptr::copy_nonoverlapping(
                        from as *const u8,
                        copy.as_mut_ptr().cast::<u8>(),
                        high - from,
                    );
                }
            }
            // SAFETY: held once above.
            unsafe { ResumeThread(thread) };
            if !usable {
                return None;
            }
            // SAFETY: so much was written just now; a stack ends at a whole page.
            unsafe { copy.set_len((high - from) / SLOT) };
            let mut stack = Stack { registers, copy };
            stack.point_into_the_copy(from, high);
            Some(stack)
        }

        /// Turns what points into the stack between `from` and `high` into the
        /// same place in the copy: saved frame pointers, and the registers.
        fn point_into_the_copy(&mut self, from: usize, high: usize) {
            let (base, _) = self.limits();
            let moved = |value: &mut u64| {
                if (from as u64..high as u64).contains(value) {
                    *value = *value - from as u64 + base as u64;
                }
            };
            for slot in &mut self.copy {
                let (mut lower, mut upper) = (*slot as u64, (*slot >> 64) as u64);
                moved(&mut lower);
                moved(&mut upper);
                *slot = (u128::from(upper) << 64) | u128::from(lower);
            }
            let r = &mut self.registers.0;
            for register in [
                &mut r.Rsp, &mut r.Rbp, &mut r.Rax, &mut r.Rbx, &mut r.Rcx, &mut r.Rdx, &mut r.Rsi,
                &mut r.Rdi, &mut r.R8, &mut r.R9, &mut r.R10, &mut r.R11, &mut r.R12, &mut r.R13, &mut r.R14,
                &mut r.R15,
            ] {
                moved(register);
            }
        }

        /// The copy's lowest and highest address.
        fn limits(&self) -> (usize, usize) {
            let base = self.copy.as_ptr() as usize;
            (base, base + size_of_val(self.copy.as_slice()))
        }

        pub(super) fn text(&self) -> String {
            // SAFETY: the registers and the stack are of one moment, and the stack
            // is this copy, which stays for the call.
            unsafe { super::super::crash_note::stack_text(&self.registers.0, self.limits()) }
        }
    }
}

/// How long the window may wait for the desktop to be drawn: some frames of a
/// slow screen.
const DRAWN_WITHIN: Duration = Duration::from_millis(100);
static DRAWN: Limited = Limited::new("desktop-drawn", DRAWN_WITHIN);

/// Returns once Windows has drawn what was presented, or after [`DRAWN_WITHIN`]
/// (`cpp/native_window.cpp`): `DwmFlush` has no limit of its own.
#[unsafe(no_mangle)]
pub extern "C" fn nl_win_wait_until_drawn() {
    // SAFETY: no preconditions.
    let _ = DRAWN.run(|| unsafe { DwmFlush() }.is_ok());
}

#[cfg(all(test, target_arch = "x86_64"))]
mod tests {
    use std::sync::mpsc;

    use super::*;

    #[inline(never)]
    fn waits_deep_down(depth: u32, wait: &mpsc::Receiver<()>) -> u32 {
        let depth = std::hint::black_box(depth);
        if depth == 0 {
            let _ = wait.recv_timeout(Duration::from_secs(30));
            return 0;
        }
        waits_deep_down(depth - 1, wait) + std::hint::black_box(1)
    }

    #[test]
    fn a_waiting_thread_s_stack_is_read_to_its_start_and_it_goes_on() {
        let (ready, started) = mpsc::channel();
        let (go, wait) = mpsc::channel();
        let thread = std::thread::spawn(move || {
            ready.send(Watched::this_thread()).unwrap();
            waits_deep_down(5, &wait)
        });
        let watched = started.recv().unwrap();
        // Until it waits.
        std::thread::sleep(Duration::from_millis(200));
        let stack = stack_of(watched).expect("a stack");
        let again = stack_of(watched).expect("a stack");

        let frames: Vec<&str> = stack.split(" < ").collect();
        assert!(frames.len() > 4, "{stack}");
        assert!(frames[0].to_ascii_lowercase().starts_with("ntdll.dll+0x"), "where it waits: {stack}");
        assert!(stack.to_ascii_lowercase().contains(".exe+0x"), "who called it: {stack}");
        let first = frames.last().unwrap().to_ascii_lowercase();
        assert!(first.starts_with("ntdll.dll+0x"), "where every thread begins: {stack}");
        assert_eq!(stack, again, "it stands where it stood");
        assert_eq!(nectarlink_core::diag::redact::text(&stack), stack, "the log writes it as it is");

        go.send(()).unwrap();
        assert_eq!(thread.join().unwrap(), 5);
    }

    /// `DwmFlush` on the window's own thread has no end that's promised.
    #[test]
    fn the_window_waits_for_the_desktop_only_so_long() {
        let window = include_str!("../../cpp/native_window.cpp");
        assert!(!window.contains("DwmFlush("), "nl_win_wait_until_drawn does it");
        let began = Instant::now();
        nl_win_wait_until_drawn();
        // Far more than the limit, for a busy machine.
        assert!(began.elapsed() < Duration::from_secs(10));
    }
}
