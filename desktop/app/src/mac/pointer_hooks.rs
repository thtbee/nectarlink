// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! This Mac's mouse and keyboard on a device beside it (#1807).
//!
//! Two event taps, on a thread of their own. While the mouse is on the Mac one
//! only listens to it: it can't hold anything up. The one that holds the mouse
//! and keyboard back is made as the mouse goes over and gone when it's back.
//! What it can't do is keep them from the user for long, whatever happens:
//!
//! - Control+Option+Esc lets go in the tap itself, before anyone else hears of it.
//! - A watchdog on another thread lets go when the tap or the flow hangs, the
//!   permission is taken away, macOS turned the tap off, the Mac or its display
//!   slept, the screen is locked or a password field has the keyboard
//!   (`mac_tap::must_let_go`). The taps' thread watches the watchdog.
//! - A panic in here lets go. If the app crashes or is killed, its taps go with it,
//!   and macOS turns off a tap that doesn't answer.
//!
//! Letting go is one flag ([`HELD`]): without it the tap passes everything on.
//!
//! macOS gives the keys to nobody else while a password field is active, so the
//! mouse stays on the Mac then. Gestures of more than two fingers stay the Mac's.
//!
//! The cursor is never hidden, so there's none to bring back. It waits at the right
//! edge of its display, all but out of sight ([`mac_tap::tucked`]), and letting go
//! puts it where it left. After a crash or a hang it's still on the display, and the
//! first move brings it into view. It's cut loose
//! from the mouse (`CGAssociateMouseAndMouseCursorPosition`), which Apple only
//! promises to the app in front: where it moves all the same it's put back.

#![allow(unsafe_code)]

use std::{
    cell::RefCell,
    ffi::c_void,
    sync::{
        Arc, LazyLock, Mutex, MutexGuard, TryLockError,
        atomic::{AtomicBool, AtomicI32, AtomicU8, AtomicU32, AtomicU64, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

use nectarlink_desktop_logic::mac_tap::{self, Health};

use super::input::{self, CGPoint};
use crate::{
    mac_input as mac,
    pointer_flow::{
        self, AtEdge, Bounds, Edge, KeyEvent, KeyOwners, KeyTo, Monitor, NearEdge, Seen, Side, Stroke, Typed,
    },
    pointer_out::{self, Event, Os, queue},
};

type Ref = *mut c_void;
type TapCallback = unsafe extern "C" fn(proxy: *mut c_void, kind: u32, event: Ref, info: *mut c_void) -> Ref;

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGEventTapCreate(
        tap: u32,
        place: u32,
        options: u32,
        events: u64,
        callback: TapCallback,
        info: *mut c_void,
    ) -> Ref;
    fn CGEventTapEnable(tap: Ref, enable: bool);
    fn CGEventTapIsEnabled(tap: Ref) -> bool;
    fn CGEventGetLocation(event: *const c_void) -> CGPoint;
    fn CGEventGetFlags(event: *const c_void) -> u64;
    fn CGEventGetIntegerValueField(event: Ref, field: u32) -> i64;
    fn CGEventKeyboardGetUnicodeString(
        event: Ref,
        most: std::ffi::c_ulong,
        length: *mut std::ffi::c_ulong,
        units: *mut u16,
    );
    safe fn CGEventSourceFlagsState(state: i32) -> u64;
    safe fn CGEventSourceButtonState(state: i32, button: u32) -> bool;
    safe fn CGAssociateMouseAndMouseCursorPosition(connected: u32) -> i32;
    safe fn CGWarpMouseCursorPosition(to: CGPoint) -> i32;
    fn CGGetActiveDisplayList(most: u32, displays: *mut u32, count: *mut u32) -> i32;
    fn CGMainDisplayID() -> u32;
    fn CGEventSourceCreate(state: i32) -> Ref;
    fn CGEventSourceSetLocalEventsSuppressionInterval(source: *const c_void, seconds: f64);
}

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn CGDisplayCreateUUIDFromDisplayID(display: u32) -> *const c_void;
}

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    safe fn KBGetLayoutType(keyboard: i16) -> u32;
    safe fn IsSecureEventInputEnabled() -> u8;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    static kCFRunLoopDefaultMode: *const c_void;
    static kCFRunLoopCommonModes: *const c_void;
    fn CFMachPortCreateRunLoopSource(alloc: *const c_void, port: Ref, order: isize) -> Ref;
    fn CFMachPortInvalidate(port: Ref);
    fn CFRunLoopGetCurrent() -> Ref;
    fn CFRunLoopAddSource(run_loop: Ref, source: Ref, mode: *const c_void);
    fn CFRunLoopRunInMode(mode: *const c_void, seconds: f64, return_after_one: u8) -> i32;
    fn CFRunLoopWakeUp(run_loop: Ref);
    fn CFRetain(value: *const c_void) -> *const c_void;
    fn CFRelease(value: *const c_void);
    fn CFUUIDCreateString(alloc: *const c_void, uuid: *const c_void) -> *const c_void;
    fn CFStringGetCString(text: *const c_void, buffer: *mut u8, size: isize, encoding: u32) -> u8;
}

unsafe extern "C" {
    safe fn pthread_set_qos_class_self_np(class: u32, priority: std::ffi::c_int) -> std::ffi::c_int;
}

/// `QOS_CLASS_USER_INTERACTIVE`: ahead of what may keep the Mac busy.
const USER_INTERACTIVE: u32 = 0x21;

/// `kCGSessionEventTap`, `kCGHeadInsertEventTap`.
const SESSION_TAP: u32 = 1;
const FIRST: u32 = 0;
/// `kCGEventTapOptionDefault` holds events back, `kCGEventTapOptionListenOnly` can't.
const HOLDS: u32 = 0;
const LISTENS: u32 = 1;
const KEY_DOWN: u32 = 10;
const KEY_UP: u32 = 11;
const FLAGS_CHANGED: u32 = 12;
const SCROLL: u32 = 22;
/// macOS turned a tap off: too slow to answer, or by the user.
const OFF_BY_TIMEOUT: u32 = 0xFFFF_FFFE;
const OFF_BY_USER: u32 = 0xFFFF_FFFF;
// `CGEventField` values.
const FIELD_BUTTON: u32 = 3;
const FIELD_REPEATS: u32 = 8;
const FIELD_KEYCODE: u32 = 9;
const FIELD_KEYBOARD: u32 = 10;
const FIELD_SCROLL_LINES: u32 = 11;
const FIELD_FROM_PROGRAM: u32 = 41;
const FIELD_SCROLL_CONTINUOUS: u32 = 88;
const FIELD_SCROLL_POINTS: u32 = 96;

const MOVES: u64 = 1 << mac::EVENT_MOUSE_MOVED
    | 1 << mac::EVENT_LEFT_MOUSE_DRAGGED
    | 1 << mac::EVENT_RIGHT_MOUSE_DRAGGED
    | 1 << mac::EVENT_OTHER_MOUSE_DRAGGED;
const BUTTONS: u64 = 1 << mac::EVENT_LEFT_MOUSE_DOWN
    | 1 << mac::EVENT_LEFT_MOUSE_UP
    | 1 << mac::EVENT_RIGHT_MOUSE_DOWN
    | 1 << mac::EVENT_RIGHT_MOUSE_UP
    | 1 << mac::EVENT_OTHER_MOUSE_DOWN
    | 1 << mac::EVENT_OTHER_MOUSE_UP;
const KEYS: u64 = 1 << KEY_DOWN | 1 << KEY_UP | 1 << FLAGS_CHANGED;

/// The mouse is on another device: the tap that holds keeps what the mouse and
/// keyboard do from this Mac. Cleared to let go, by anyone at any time.
static HELD: AtomicBool = AtomicBool::new(false);
/// Held mouse buttons, in [`Event::Button`]'s bits, while the mouse is here.
static HELD_BUTTONS: AtomicU8 = AtomicU8::new(0);
static WHEEL_REST: AtomicI32 = AtomicI32::new(0);
/// When the taps' thread last went round ([`now`]).
static TAP_ROUND: AtomicU32 = AtomicU32::new(0);
/// When the watchdog did.
static DOG_ROUND: AtomicU32 = AtomicU32::new(0);
/// Where the cursor stays while the mouse is away, as the bits of two `f64`s.
static STAYS_AT: [AtomicU64; 2] = [AtomicU64::new(0), AtomicU64::new(0)];
/// Where it was as the mouse went over, the same way: where it's put when it's let go of.
static LEFT_AT: [AtomicU64; 2] = [AtomicU64::new(0), AtomicU64::new(0)];
/// It moved all the same this time.
static STRAYED: AtomicBool = AtomicBool::new(false);
/// Counts the times the mouse went over.
static VISIT: AtomicU32 = AtomicU32::new(0);
/// The tap that holds, while there is one. [`HELD`] is only set with it locked.
static HOLDING: Mutex<Option<Tap>> = Mutex::new(None);
/// The run loop of the taps' thread, while it runs.
static RUN_LOOP: Mutex<Option<RunLoop>> = Mutex::new(None);

thread_local! {
    static NEAR: RefCell<NearEdge> = RefCell::default();
    /// Whose each key is, on the taps' thread, and during which visit.
    static OWNERS: RefCell<(u32, KeyOwners)> = RefCell::default();
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Milliseconds of this Mac's steady clock.
fn now() -> u32 {
    static START: LazyLock<Instant> = LazyLock::new(Instant::now);
    START.elapsed().as_millis() as u32
}

/// An event tap, turned off and gone when it's dropped.
struct Tap(Ref);

// SAFETY: a CFMachPort may be used and released on any thread.
unsafe impl Send for Tap {}

impl Tap {
    /// On the run loop `on`, turned on. `None` when macOS doesn't allow it.
    fn new(options: u32, events: u64, callback: TapCallback, on: &RunLoop) -> Option<Tap> {
        // SAFETY: a callback that lives for the whole program and takes no info.
        let port =
            unsafe { CGEventTapCreate(SESSION_TAP, FIRST, options, events, callback, std::ptr::null_mut()) };
        if port.is_null() {
            return None;
        }
        let tap = Tap(port);
        // SAFETY: a live port and run loop; the loop keeps the source, which is
        // released here, until the port is invalidated.
        unsafe {
            let source = CFMachPortCreateRunLoopSource(std::ptr::null(), port, 0);
            if source.is_null() {
                return None;
            }
            CFRunLoopAddSource(on.0, source, kCFRunLoopCommonModes);
            CFRelease(source);
            CFRunLoopWakeUp(on.0);
            CGEventTapEnable(port, true);
        }
        Some(tap)
    }

    fn is_on(&self) -> bool {
        // SAFETY: a live port.
        unsafe { CGEventTapIsEnabled(self.0) }
    }
}

impl Drop for Tap {
    fn drop(&mut self) {
        // SAFETY: the port this made, not used after.
        unsafe {
            CGEventTapEnable(self.0, false);
            CFMachPortInvalidate(self.0);
            CFRelease(self.0);
        }
    }
}

struct RunLoop(Ref);

// SAFETY: a run loop may be added to and woken from any thread.
unsafe impl Send for RunLoop {}

impl Drop for RunLoop {
    fn drop(&mut self) {
        // SAFETY: kept with CFRetain.
        unsafe { CFRelease(self.0) };
    }
}

fn keep(point: &[AtomicU64; 2], (x, y): (f64, f64)) {
    point[0].store(x.to_bits(), Ordering::Relaxed);
    point[1].store(y.to_bits(), Ordering::Relaxed);
}

fn point(point: &[AtomicU64; 2]) -> CGPoint {
    let [x, y] = [0, 1].map(|i| f64::from_bits(point[i].load(Ordering::Relaxed)));
    CGPoint { x, y }
}

/// Lets go of the mouse and keyboard at once: whether they were held. The tap
/// is dropped later, by the flow or the watchdog, since this may be inside it.
fn let_go_now() -> bool {
    let held = HELD.swap(false, Ordering::AcqRel);
    if held {
        // From where it waited out of sight. The flow may have a better place for it.
        let (left, waits) = (point(&LEFT_AT), point(&STAYS_AT));
        if mac_tap::strayed((left.x, left.y), (waits.x, waits.y)) {
            // The display may be gone.
            let (x, y) = input::on_a_display(left.x, left.y);
            CGWarpMouseCursorPosition(CGPoint { x, y });
        }
    }
    // Also when it wasn't: it costs nothing, and the cursor must never stay stuck.
    CGAssociateMouseAndMouseCursorPosition(1);
    held
}

/// The same, and the flow hears why.
fn let_go_because(why: &'static str) {
    if let_go_now() {
        tracing::warn!(why, "the Mac's mouse and keyboard were let go of");
        queue(Event::LetGo(why));
    }
}

/// Whether this Mac's mouse is on another device now.
pub(crate) fn has_the_mouse() -> bool {
    HELD.load(Ordering::Acquire)
}

fn field(event: Ref, field: u32) -> i64 {
    // SAFETY: a live event, from the callback it was given to.
    unsafe { CGEventGetIntegerValueField(event, field) }
}

/// Runs `f` in a tap's callback; a panic lets go instead of reaching macOS.
fn guarded(event: Ref, f: impl FnOnce() -> bool) -> Ref {
    let pass = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).unwrap_or_else(|_| {
        let_go_because("it failed");
        true
    });
    if pass { event } else { std::ptr::null_mut() }
}

/// The button of a click, in [`Event::Button`]'s bits.
fn button_bit(kind: u32, event: Ref) -> u8 {
    match kind {
        mac::EVENT_LEFT_MOUSE_DOWN | mac::EVENT_LEFT_MOUSE_UP => 1,
        mac::EVENT_RIGHT_MOUSE_DOWN | mac::EVENT_RIGHT_MOUSE_UP => 2,
        _ if field(event, FIELD_BUTTON) == 2 => 4,
        _ => 0,
    }
}

fn is_down(kind: u32) -> bool {
    matches!(kind, mac::EVENT_LEFT_MOUSE_DOWN | mac::EVENT_RIGHT_MOUSE_DOWN | mac::EVENT_OTHER_MOUSE_DOWN)
}

/// How far the mouse moved, in points.
fn moved_by(event: Ref) -> (i32, i32) {
    let by = |f| field(event, f).clamp(-10_000, 10_000) as i32;
    (by(mac::FIELD_MOUSE_DELTA_X), by(mac::FIELD_MOUSE_DELTA_Y))
}

/// While the mouse is on the Mac: the moves near an edge that sends it over.
unsafe extern "C" fn listening(_: *mut c_void, kind: u32, event: Ref, _: *mut c_void) -> Ref {
    guarded(event, || {
        if event.is_null() || matches!(kind, OFF_BY_TIMEOUT | OFF_BY_USER) || has_the_mouse() {
            // The watchdog starts it again.
            return true;
        }
        let bit = 1u64 << kind;
        if bit & BUTTONS != 0 {
            let which = button_bit(kind, event);
            if is_down(kind) {
                HELD_BUTTONS.fetch_or(which, Ordering::Relaxed);
                queue(Event::Pressed);
            } else {
                HELD_BUTTONS.fetch_and(!which, Ordering::Relaxed);
            }
        } else if bit & MOVES != 0 {
            // SAFETY: a live event.
            let at = unsafe { CGEventGetLocation(event.cast_const()) };
            let at = (at.x.floor() as i32, at.y.floor() as i32);
            let from_edge = pointer_out::from_nearest_edge(at.0, at.1);
            let (x, y) = if from_edge == 0 {
                mac_tap::pushed_to(&pointer_out::edges(), at, moved_by(event))
            } else {
                at
            };
            // A move a program makes, another computer's mouse here included, is no push.
            let by_hand = field(event, FIELD_FROM_PROGRAM) == 0;
            let can_push = by_hand && HELD_BUTTONS.load(Ordering::Relaxed) == 0;
            let seen = Seen { x, y, ms: now(), can_push };
            NEAR.with_borrow_mut(|near| {
                for seen in near.pass(from_edge, seen).into_iter().flatten() {
                    queue(Event::Moved(seen.x, seen.y, seen.ms, seen.can_push));
                }
            });
        }
        true
    })
}

/// While it's on another device: what the mouse and keyboard do goes there.
unsafe extern "C" fn holding(_: *mut c_void, kind: u32, event: Ref, _: *mut c_void) -> Ref {
    guarded(event, || {
        if matches!(kind, OFF_BY_TIMEOUT | OFF_BY_USER) {
            let_go_because("macOS turned it off");
            return true;
        }
        if event.is_null() || !has_the_mouse() {
            return true;
        }
        // SAFETY: a live event.
        let flags = unsafe { CGEventGetFlags(event) };
        if kind == KEY_DOWN && mac_tap::is_way_back(field(event, FIELD_KEYCODE) as u16, flags) {
            if let_go_now() {
                queue(Event::LetGo("ctrl+alt+esc"));
            }
            return false;
        }
        // Another program's, a clicker's or a remote control's, stays here.
        if field(event, FIELD_FROM_PROGRAM) != 0 {
            return true;
        }
        match kind {
            KEY_DOWN | KEY_UP | FLAGS_CHANGED => key(kind, event, flags),
            SCROLL => {
                let continuous = field(event, FIELD_SCROLL_CONTINUOUS) != 0;
                let (points, lines) = (field(event, FIELD_SCROLL_POINTS), field(event, FIELD_SCROLL_LINES));
                let mut rest = WHEEL_REST.load(Ordering::Relaxed);
                let delta = mac_tap::wheel_delta(continuous, points, lines);
                let notches = pointer_flow::wheel_notches(&mut rest, delta);
                WHEEL_REST.store(rest, Ordering::Relaxed);
                if notches != 0 {
                    queue(Event::Wheel(notches.clamp(-127, 127) as i8));
                }
                false
            }
            _ if (1u64 << kind) & MOVES != 0 => {
                // SAFETY: a live event.
                hold_cursor(unsafe { CGEventGetLocation(event.cast_const()) });
                let (dx, dy) = moved_by(event);
                queue(Event::Delta(dx, dy, now()));
                false
            }
            _ => {
                match button_bit(kind, event) {
                    // The buttons beside the wheel: the first is Back.
                    0 if is_down(kind) && field(event, FIELD_BUTTON) == 3 => queue(Event::BackButton),
                    0 => {}
                    bit => queue(Event::Button(bit, is_down(kind))),
                }
                false
            }
        }
    })
}

/// Puts the cursor back where it stays, if this move took it along.
fn hold_cursor(at: CGPoint) {
    let (CGPoint { x, y }, left) = (point(&STAYS_AT), point(&LEFT_AT));
    // An event from just before it was put there still has it where it left.
    if mac_tap::strayed((at.x, at.y), (x, y)) && mac_tap::strayed((at.x, at.y), (left.x, left.y)) {
        CGWarpMouseCursorPosition(CGPoint { x, y });
        if !has_the_mouse() {
            // Let go of in this very moment.
            CGWarpMouseCursorPosition(point(&LEFT_AT));
        }
        if !STRAYED.swap(true, Ordering::Relaxed) {
            tracing::info!(
                "macOS moves the cursor with the mouse on another device; it's put back each time"
            );
        }
    }
}

/// A key while the mouse is on another device: whether this Mac gets it.
fn key(kind: u32, event: Ref, flags: u64) -> bool {
    /// `kKeyboardISO`.
    const ISO: u32 = u32::from_be_bytes(*b"ISO ");
    let keycode = field(event, FIELD_KEYCODE) as u16;
    let down = match kind {
        KEY_DOWN => true,
        KEY_UP => false,
        // Fn and the like are the Mac's own.
        _ => match mac_tap::modifier_down(keycode, flags) {
            Some(down) => down,
            None => return true,
        },
    };
    let typed = if kind == KEY_DOWN { typed_by(event) } else { String::new() };
    let iso = KBGetLayoutType(field(event, FIELD_KEYBOARD) as i16) == ISO;
    // The volume keys and others without a place on a PC's keyboard.
    let Some(key) = mac_tap::key(keycode, &typed, iso) else { return true };
    let caps = keycode == mac_tap::VK_CAPS_LOCK;
    let owned = |down| KeyEvent {
        code: key.code,
        down,
        ms: now(),
        on_phone: true,
        // It repeats, and the flow never saw it go down: it's held since before
        // the mouse went over, and the Mac gets its end.
        held_here: down && kind == KEY_DOWN && field(event, FIELD_REPEATS) != 0,
        pc_mods: 0,
    };
    let to = OWNERS.with_borrow_mut(|(during, owners)| {
        // What came up after the last visit wasn't seen here. Its release, next
        // time, would be kept from the Mac.
        let visit = VISIT.load(Ordering::Acquire);
        if std::mem::replace(during, visit) != visit {
            *owners = KeyOwners::default();
        }
        let to = owners.key(owned(down), &[]);
        if caps {
            owners.key(owned(false), &[]);
        }
        to
    });
    if matches!(to, KeyTo::Phone | KeyTo::Both) {
        if !typed.is_empty() {
            queue(Event::Typed(typed));
        }
        let send = |down| {
            queue(Event::Key { code: key.code, scan: key.scan, extended: key.extended, down });
        };
        send(down);
        // Each press comes as one event, not as a press and a release.
        if caps {
            send(false);
        }
    }
    matches!(to, KeyTo::Pc | KeyTo::Both)
}

/// The text a key press types with the modifiers held; empty for one that types none.
fn typed_by(event: Ref) -> String {
    let mut units = [0u16; 16];
    let mut length = 0;
    // SAFETY: a live event, and a buffer of the size given.
    unsafe {
        CGEventKeyboardGetUnicodeString(event, units.len() as _, &mut length, units.as_mut_ptr());
    }
    let text = String::from_utf16_lossy(&units[..(length as usize).min(units.len())]);
    // The arrows and function keys "type" private characters.
    let types = |c: char| !c.is_control() && !('\u{F700}'..='\u{F8FF}').contains(&c);
    if text.chars().all(types) { text } else { String::new() }
}

/// The taps' threads, to stop them.
#[derive(Clone)]
pub(crate) struct Running(Arc<AtomicBool>);

/// Starts listening to the mouse; `None` when macOS doesn't allow it.
pub(crate) fn start_hooks() -> Option<Running> {
    /// It's asked again every few seconds until macOS allows it: said once.
    static SAID: AtomicBool = AtomicBool::new(false);
    if !input::accessibility_granted() {
        if !SAID.swap(true, Ordering::Relaxed) {
            tracing::info!("can't watch the mouse for a device beside this Mac: no permission");
        }
        return None;
    }
    SAID.store(false, Ordering::Relaxed);
    // In case it was left cut loose.
    CGAssociateMouseAndMouseCursorPosition(1);
    DOG_ROUND.store(now(), Ordering::Release);
    let stop = Arc::new(AtomicBool::new(false));
    let (ready, started) = mpsc::sync_channel(1);
    let of_taps = stop.clone();
    std::thread::Builder::new().name("pointer-hooks".into()).spawn(move || taps(&of_taps, &ready)).ok()?;
    if !started.recv_timeout(Duration::from_secs(5)).unwrap_or(false) {
        stop.store(true, Ordering::Release);
        return None;
    }
    let of_dog = stop.clone();
    let watched = std::thread::Builder::new().name("pointer-watchdog".into()).spawn(move || {
        pthread_set_qos_class_self_np(USER_INTERACTIVE, 0);
        watchdog(&of_dog);
    });
    if watched.is_err() {
        // Never without it.
        stop.store(true, Ordering::Release);
        return None;
    }
    Some(Running(stop))
}

pub(crate) fn stop_hooks(hooks: Running) {
    hooks.0.store(true, Ordering::Release);
}

/// The thread both taps are on.
fn taps(stop: &AtomicBool, ready: &mpsc::SyncSender<bool>) {
    /// How often it goes round when nothing happens.
    const ROUND: f64 = 0.25;
    /// `kCFRunLoopRunFinished`: there's no tap on the run loop, so it didn't wait.
    const NOTHING_THERE: i32 = 1;
    /// How soon it asks for a listening tap again, in ms: when macOS turned it
    /// off, and when it doesn't allow one. Asking can show its question.
    const AGAIN: [u32; 2] = [1_000, 10_000];
    /// The watchdog looks every second or sooner.
    const DOG_GONE: Duration = Duration::from_secs(5);
    pthread_set_qos_class_self_np(USER_INTERACTIVE, 0);
    // SAFETY: this thread's run loop, kept for the others.
    let me = unsafe {
        let run_loop = CFRunLoopGetCurrent();
        CFRetain(run_loop);
        RunLoop(run_loop)
    };
    let _warps = Warps::start();
    HELD_BUTTONS.store(buttons_down(), Ordering::Relaxed);
    let mut asked = now();
    let mut listener = Tap::new(LISTENS, MOVES | BUTTONS, listening, &me);
    let works = listener.is_some();
    // SAFETY: the same run loop, kept once more.
    let shared = unsafe { RunLoop(CFRetain(me.0).cast_mut()) };
    let mine = shared.0;
    *lock(&RUN_LOOP) = Some(shared);
    TAP_ROUND.store(now(), Ordering::Release);
    if ready.send(works).is_err() || !works {
        return;
    }
    while !stop.load(Ordering::Acquire) {
        // SAFETY: this thread's run loop, in its default mode.
        let ended = unsafe { CFRunLoopRunInMode(kCFRunLoopDefaultMode, ROUND, 0) };
        if ended == NOTHING_THERE {
            std::thread::sleep(Duration::from_secs_f64(ROUND));
        }
        TAP_ROUND.store(now(), Ordering::Release);
        if has_the_mouse() && silent_for(&DOG_ROUND) > DOG_GONE {
            let_go_because("nobody watches it");
        }
        let again = AGAIN[usize::from(listener.is_none())];
        if listener.as_ref().is_none_or(|tap| !tap.is_on())
            && now().wrapping_sub(asked) >= again
            && input::accessibility_granted()
        {
            // Turned off by macOS after a slow answer, or after a sleep.
            asked = now();
            listener = Tap::new(LISTENS, MOVES | BUTTONS, listening, &me);
        }
    }
    // Locked first: nothing is held on this run loop from here on.
    let mut shared = lock(&RUN_LOOP);
    let_go_because("not watching any more");
    lock(&HOLDING).take();
    // Unless a later thread's is there already.
    if shared.as_ref().is_some_and(|run_loop| run_loop.0 == mine) {
        *shared = None;
    }
}

/// macOS ignores the mouse for a quarter of a second after the cursor is put
/// somewhere. With this it's a twentieth, for as long as it lives.
struct Warps(Ref);

impl Warps {
    fn start() -> Self {
        const SECONDS: f64 = 0.05;
        // SAFETY: a new event source, null-checked, and released once below.
        unsafe {
            let source = CGEventSourceCreate(mac::EVENT_SOURCE_COMBINED_SESSION);
            if !source.is_null() {
                CGEventSourceSetLocalEventsSuppressionInterval(source, SECONDS);
            }
            Warps(source)
        }
    }
}

impl Drop for Warps {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: made in `start`, not used after.
            unsafe { CFRelease(self.0) };
        }
    }
}

/// Lets go when anything hangs ([`mac_tap::must_let_go`]), and looks whether
/// the displays changed.
fn watchdog(stop: &AtomicBool) {
    const HELD_EVERY: Duration = Duration::from_millis(250);
    const ELSE_EVERY: Duration = Duration::from_millis(1_000);
    /// More than the two clocks are apart by themselves.
    const A_SLEEP: u64 = 500;
    let mut displays = screens();
    let mut allowed = true;
    let mut slept = slept_ms();
    let mut round = 0u32;
    while !stop.load(Ordering::Acquire) {
        DOG_ROUND.store(now(), Ordering::Release);
        std::thread::sleep(if has_the_mouse() { HELD_EVERY } else { ELSE_EVERY });
        let before = std::mem::replace(&mut slept, slept_ms());
        if has_the_mouse() {
            round = round.wrapping_add(1);
            let health = Health {
                // The second asks more of macOS, once a second.
                allowed: input::accessibility_granted() && (!round.is_multiple_of(4) || may_hold()),
                // Never waits: the flow may hang with it locked.
                tap_off: try_holding().is_some_and(|tap| tap.as_ref().is_none_or(|tap| !tap.is_on())),
                locked: super::session_locked() || super::another_session_shown(),
                slept: slept.saturating_sub(before) > A_SLEEP,
                dark: input::display_asleep(),
                keys_kept: keys_are_kept(),
                tap_silent: silent_for(&TAP_ROUND),
                flow_stuck: pointer_out::stuck_for(),
            };
            if let Some(why) = mac_tap::must_let_go(health) {
                let_go_because(why);
            }
        }
        // At once: a tap that isn't allowed any more holds up every app's input.
        drop_unused_tap();
        let granted = input::accessibility_granted();
        let now = screens();
        if now != displays || granted != allowed {
            (displays, allowed) = (now, granted);
            pointer_out::screens_changed();
        }
    }
    let_go_because("nobody watches it any more");
    drop_unused_tap();
}

/// How long ago one of the threads last said that it goes round.
fn silent_for(round: &AtomicU32) -> Duration {
    // Read first: a round after `now` would look like one an age ago.
    let last = round.load(Ordering::Acquire);
    Duration::from_millis(now().wrapping_sub(last).min(60_000).into())
}

/// The tap that holds, unless someone else has it now.
fn try_holding() -> Option<MutexGuard<'static, Option<Tap>>> {
    match HOLDING.try_lock() {
        Ok(tap) => Some(tap),
        Err(TryLockError::Poisoned(tap)) => Some(tap.into_inner()),
        Err(TryLockError::WouldBlock) => None,
    }
}

/// Takes away a tap that was let go of. The flow does too, unless it hangs.
fn drop_unused_tap() {
    if let Some(mut tap) = try_holding()
        && !has_the_mouse()
    {
        tap.take();
        no_nap(false);
    }
}

/// Whether macOS gives this app a tap that holds events now. `AXIsProcessTrusted`
/// goes on saying yes once the app is taken off the list, and a tap in place
/// then stops every app's input, without a word to the tap.
fn may_hold() -> bool {
    /// `kCGTailAppendEventTap`.
    const LAST: u32 = 1;
    /// `kCGEventTabletProximity`: next to never comes, so this one holds nothing up.
    const RARE: u64 = 1 << 24;
    // SAFETY: a callback that lives for the whole program and takes no info.
    let port = unsafe { CGEventTapCreate(SESSION_TAP, LAST, HOLDS, RARE, listening, std::ptr::null_mut()) };
    if port.is_null() {
        return false;
    }
    drop(Tap(port));
    true
}

/// Whether macOS gives the keys to one app alone: a password field is active,
/// or Terminal's Secure Keyboard Entry is on. No tap sees them then, and
/// Control+Option+Esc wouldn't bring the mouse back.
fn keys_are_kept() -> bool {
    IsSecureEventInputEnabled() != 0
}

/// How long this Mac has slept since it started, in ms.
fn slept_ms() -> u64 {
    let read = |clock| {
        let mut at = libc::timespec { tv_sec: 0, tv_nsec: 0 };
        // SAFETY: writes the time to our own local.
        unsafe { libc::clock_gettime(clock, &mut at) };
        at.tv_sec as u64 * 1_000 + at.tv_nsec as u64 / 1_000_000
    };
    // Only the first goes on while it sleeps.
    read(libc::CLOCK_MONOTONIC_RAW).saturating_sub(read(libc::CLOCK_UPTIME_RAW))
}

/// Keeps macOS from slowing this app's threads down in the background.
fn no_nap(on: bool) {
    // SAFETY: any thread, any number of times.
    unsafe { super::nl_mac_no_nap(on) };
}

/// The mouse buttons physically down now, in [`Event::Button`]'s bits.
fn buttons_down() -> u8 {
    [mac::MOUSE_BUTTON_LEFT, mac::MOUSE_BUTTON_RIGHT, mac::MOUSE_BUTTON_CENTER]
        .into_iter()
        .zip([1, 2, 4])
        .filter(|&(button, _)| CGEventSourceButtonState(mac::EVENT_SOURCE_HID_SYSTEM, button))
        .fold(0, |held, (_, bit)| held | bit)
}

fn main_display() -> u32 {
    // SAFETY: a read-only query.
    unsafe { CGMainDisplayID() }
}

fn displays() -> Vec<u32> {
    let mut ids = [0u32; 32];
    let mut count = 0;
    // SAFETY: room for as many as it's told, and a count to write.
    let failed = unsafe { CGGetActiveDisplayList(ids.len() as u32, ids.as_mut_ptr(), &mut count) };
    let mut ids = ids[..if failed == 0 { (count as usize).min(ids.len()) } else { 0 }].to_vec();
    let main = main_display();
    ids.sort_by_key(|&id| id != main);
    ids
}

fn bounds_of(display: u32) -> Bounds {
    let rect = input::display_bounds(display);
    let (left, top) = (rect.x.round() as i32, rect.y.round() as i32);
    Bounds { left, top, right: left + rect.width.round() as i32, bottom: top + rect.height.round() as i32 }
}

fn screens() -> Vec<Bounds> {
    displays().into_iter().map(bounds_of).collect()
}

/// The display's UUID, which stays when it's unplugged and comes back.
fn uuid_of(display: u32) -> Option<String> {
    /// `kCFStringEncodingUTF8`.
    const UTF8: u32 = 0x0800_0100;
    let mut text = [0u8; 64];
    // SAFETY: both objects are null-checked and released, and the buffer has the size given.
    unsafe {
        let uuid = CGDisplayCreateUUIDFromDisplayID(display);
        if uuid.is_null() {
            return None;
        }
        let string = CFUUIDCreateString(std::ptr::null(), uuid);
        CFRelease(uuid);
        if string.is_null() {
            return None;
        }
        let read = CFStringGetCString(string, text.as_mut_ptr(), text.len() as isize, UTF8);
        CFRelease(string);
        if read == 0 {
            return None;
        }
    }
    std::ffi::CStr::from_bytes_until_nul(&text).ok()?.to_str().ok().map(str::to_owned)
}

/// What the flow asks of macOS.
pub(crate) fn os() -> Mac {
    Mac
}

pub(crate) struct Mac;

impl Os for Mac {
    fn now_ms(&self) -> u32 {
        now()
    }

    fn cursor(&self) -> Option<(i32, i32)> {
        input::cursor_at().map(|(x, y)| (x.floor() as i32, y.floor() as i32))
    }

    fn monitors(&self) -> Vec<Monitor> {
        let main = main_display();
        displays()
            .into_iter()
            .zip(1..)
            .map(|(display, number)| Monitor {
                id: uuid_of(display).unwrap_or_else(|| format!("display-{display}")),
                name: String::new(),
                number,
                bounds: bounds_of(display),
                // Points are as large to the eye on every display.
                dpi: 96,
                main: display == main,
                left_out: false,
            })
            .collect()
    }

    fn screens(&self) -> Vec<Bounds> {
        screens()
    }

    fn look_again(&self) {
        pointer_out::look_again();
    }

    /// The menu bar is at the top of every display, and the Dock can come out
    /// at the bottom of each.
    fn at_the_edge(&self, edge: &Edge, _: i32) -> AtEdge {
        if edge.side == Side::Bottom { AtEdge::HiddenBar } else { AtEdge::Window }
    }

    fn buttons_held(&self) -> bool {
        let held = buttons_down();
        HELD_BUTTONS.store(held, Ordering::Relaxed);
        held != 0
    }

    fn has_the_mouse(&self) -> Option<&'static str> {
        self.keeps_the_keys().then_some("a password field has the keyboard")
    }

    fn keeps_the_keys(&self) -> bool {
        keys_are_kept()
    }

    /// The tap that holds the mouse has the keyboard too.
    fn watch_keys(&self, _: bool) {}

    fn mods(&self) -> u32 {
        mac_tap::modifiers(CGEventSourceFlagsState(mac::EVENT_SOURCE_COMBINED_SESSION))
    }

    fn right_alt_held(&self) -> bool {
        let flags = CGEventSourceFlagsState(mac::EVENT_SOURCE_COMBINED_SESSION);
        mac_tap::modifier_down(mac_tap::VK_RIGHT_OPTION, flags) == Some(true)
    }

    fn caps_on(&self) -> bool {
        CGEventSourceFlagsState(mac::EVENT_SOURCE_COMBINED_SESSION) & mac_tap::FLAG_CAPS != 0
    }

    fn layout(&self) -> isize {
        0
    }

    /// macOS says what a key types with the key itself ([`Event::Typed`]).
    fn typed_on(&self, _: isize, _: &[Stroke]) -> Typed {
        Typed::Nothing
    }

    fn clipboard(&self) -> Option<String> {
        match super::clipboard::read_for_paste() {
            super::clipboard::Clip::Text { text, .. } => Some(text),
            _ => None,
        }
    }

    /// Option types characters of its own, @ on a German Mac's L for one.
    fn has_mac_keys(&self) -> bool {
        true
    }

    /// Control stands in for it, and is pressed for much else.
    fn win_is_home(&self) -> bool {
        false
    }

    fn hold(&self, _: Bounds) -> Option<(i32, i32)> {
        let (x, y) = input::cursor_at()?;
        let waits =
            crate::settings::hide_cursor_on_phone().then(|| mac_tap::tucked(&screens(), (x, y))).flatten();
        // Both locked until it's held: the taps' thread can't end in between,
        // nor the watchdog take the new tap for one that was let go of.
        let run_loop = lock(&RUN_LOOP);
        let mut holding_tap = lock(&HOLDING);
        let events = MOVES | BUTTONS | KEYS | 1 << SCROLL;
        *holding_tap = Some(Tap::new(HOLDS, events, holding, run_loop.as_ref()?)?);
        no_nap(true);
        WHEEL_REST.store(0, Ordering::Relaxed);
        keep(&LEFT_AT, (x, y));
        keep(&STAYS_AT, waits.unwrap_or((x, y)));
        STRAYED.store(false, Ordering::Relaxed);
        VISIT.fetch_add(1, Ordering::AcqRel);
        HELD.store(true, Ordering::Release);
        // The cursor stays where it is while the mouse goes on saying how far it moves.
        CGAssociateMouseAndMouseCursorPosition(0);
        // Let go of in this very moment: that one may have come before the line above.
        if !has_the_mouse() {
            CGAssociateMouseAndMouseCursorPosition(1);
            holding_tap.take();
            no_nap(false);
            return None;
        }
        // Held already: letting go from here on puts it back.
        if let Some((x, y)) = waits {
            CGWarpMouseCursorPosition(CGPoint { x, y });
            if !has_the_mouse() {
                CGWarpMouseCursorPosition(point(&LEFT_AT));
            }
        }
        Some((x.floor() as i32, y.floor() as i32))
    }

    /// Nothing moves the cursor, and moves are measured by themselves.
    fn hold_again(&self) -> Option<(i32, i32)> {
        None
    }

    fn give_back(&self, (x, y): (i32, i32)) {
        // Let go of already, the user may have moved it since.
        if has_the_mouse() {
            // Letting go puts it there. The display it left from may be gone.
            keep(&LEFT_AT, input::on_a_display(f64::from(x), f64::from(y)));
            CGWarpMouseCursorPosition(point(&LEFT_AT));
        }
        self.let_go();
    }

    fn let_go(&self) -> bool {
        let held = let_go_now();
        lock(&HOLDING).take();
        no_nap(false);
        held
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_macs_displays_have_ids_of_their_own() {
        let monitors = os().monitors();
        for monitor in &monitors {
            assert!(!monitor.id.is_empty());
            assert_eq!(monitors.iter().filter(|m| m.id == monitor.id).count(), 1);
        }
        assert_eq!(monitors.iter().filter(|m| m.main).count(), usize::from(!monitors.is_empty()));
    }

    #[test]
    fn letting_go_works_with_nothing_held() {
        assert!(!os().let_go());
        assert!(!has_the_mouse());
        drop_unused_tap();
        assert!(lock(&HOLDING).is_none());
    }

    /// Waits up to two seconds for the cursor to be near (`x`, `y`).
    fn eventually_at((x, y): (f64, f64), what: &str) {
        let until = Instant::now() + Duration::from_secs(2);
        loop {
            let now = input::cursor_at().expect("there's a cursor");
            if !mac_tap::strayed(now, (x, y)) {
                return;
            }
            assert!(Instant::now() < until, "{what}: at {now:?}, not {:?}", (x, y));
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// The cursor waits out of sight and comes back every way there is; also when the app is
    /// killed meanwhile: this test's own program, started again, holds the mouse and keyboard
    /// as the app does. On CI only, and where macOS allows it: they're those of whoever runs it.
    #[test]
    fn nobody_is_left_without_a_cursor() {
        use std::io::{BufRead, BufReader};
        const HOLDS: &str = "NECTARLINK_TEST_HOLDS_THE_MOUSE";
        const READY: &str = "NL-HELD";
        let anywhere = Bounds { left: 0, top: 0, right: 0, bottom: 0 };
        if std::env::var_os(HOLDS).is_some() {
            start_hooks().expect("the taps are in");
            os().hold(anywhere).expect("it's held");
            std::thread::sleep(Duration::from_millis(500));
            println!("{READY}");
            // Killed long before.
            std::thread::sleep(Duration::from_secs(30));
            return;
        }
        if std::env::var_os("CI").is_none() || !input::accessibility_granted() {
            println!("not on CI, or not allowed there: not checked");
            return;
        }
        let _guard = lock(&crate::input_share::ONE_AT_A_TIME);
        let put = |(x, y): (f64, f64)| {
            CGWarpMouseCursorPosition(CGPoint { x, y });
            eventually_at((x, y), "put there");
        };
        let main = screens()[0];
        let left = (f64::from(main.left + 5), f64::from(main.top + 300));
        let waits = mac_tap::tucked(&screens(), left).expect("one display");
        let hooks = start_hooks().expect("the taps are in");
        put(left);
        os().hold(anywhere).expect("it's held");
        eventually_at(waits, "out of sight");
        // The way every emergency goes.
        assert!(let_go_now());
        eventually_at(left, "let go of");
        os().let_go();
        // And the flow's own.
        os().hold(anywhere).expect("it's held");
        eventually_at(waits, "out of sight");
        os().give_back((main.left, main.top + 400));
        eventually_at((f64::from(main.left), f64::from(main.top + 400)), "given back");
        assert!(!has_the_mouse());
        stop_hooks(hooks);

        put(left);
        let (_, module) = module_path!().split_once("::").expect("the crate's name first");
        let mut app = std::process::Command::new(std::env::current_exe().unwrap())
            .arg(format!("{module}::nobody_is_left_without_a_cursor"))
            .args(["--exact", "--nocapture"])
            .env(HOLDS, "1")
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let said = BufReader::new(app.stdout.take().unwrap());
        let held = said.lines().map_while(Result::ok).any(|line| line.contains(READY));
        let there = input::cursor_at();
        app.kill().unwrap();
        app.wait().unwrap();
        assert!(held && there.is_some_and(|at| !mac_tap::strayed(at, waits)), "it held them: {there:?}");
        // Still on the display, and it goes where it's moved.
        eventually_at(waits, "where it waited");
        input::put_pointer_at(main.left + 200, main.top + 200);
        eventually_at((f64::from(main.left + 200), f64::from(main.top + 200)), "moved");
    }

    #[test]
    fn a_moment_awake_is_no_sleep() {
        let before = slept_ms();
        std::thread::sleep(Duration::from_millis(50));
        assert!(slept_ms().saturating_sub(before) < 500);
    }
}
