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
//!   permission is taken away, macOS turned the tap off or the screen is locked
//!   (`mac_tap::must_let_go`).
//! - A panic in here lets go. If the app crashes or is killed, its taps go with it,
//!   and macOS turns off a tap that doesn't answer.
//!
//! Letting go is one flag ([`HELD`]): without it the tap passes everything on.
//!
//! macOS gives the keys to nobody else while a password field is active, so
//! typing goes on on the Mac then. Gestures of more than two fingers stay the Mac's.

#![allow(unsafe_code)]

use std::{
    cell::RefCell,
    ffi::c_void,
    sync::{
        Arc, LazyLock, Mutex,
        atomic::{AtomicBool, AtomicI32, AtomicU8, AtomicU32, Ordering},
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
/// The tap that holds, while there is one.
static HOLDING: Mutex<Option<Tap>> = Mutex::new(None);
/// The run loop of the taps' thread, while it runs.
static RUN_LOOP: Mutex<Option<RunLoop>> = Mutex::new(None);

thread_local! {
    static NEAR: RefCell<NearEdge> = RefCell::default();
    /// Whose each key is, on the taps' thread.
    static OWNERS: RefCell<KeyOwners> = RefCell::default();
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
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

/// Lets go of the mouse and keyboard at once: whether they were held. The tap
/// is dropped later, by the flow or the watchdog, since this may be inside it.
fn let_go_now() -> bool {
    let held = HELD.swap(false, Ordering::AcqRel);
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
    let to = OWNERS.with_borrow_mut(|owners| {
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
    if !input::accessibility_granted() {
        tracing::info!("can't watch the mouse for a device beside this Mac: no permission");
        return None;
    }
    let stop = Arc::new(AtomicBool::new(false));
    let (ready, started) = mpsc::sync_channel(1);
    let of_taps = stop.clone();
    std::thread::Builder::new().name("pointer-hooks".into()).spawn(move || taps(&of_taps, &ready)).ok()?;
    if !started.recv_timeout(Duration::from_secs(5)).unwrap_or(false) {
        stop.store(true, Ordering::Release);
        return None;
    }
    let of_dog = stop.clone();
    let watched = std::thread::Builder::new()
        .name("pointer-watchdog".into())
        .spawn(move || {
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
    pthread_set_qos_class_self_np(USER_INTERACTIVE, 0);
    // SAFETY: this thread's run loop, kept for the others.
    let me = unsafe {
        let run_loop = CFRunLoopGetCurrent();
        CFRetain(run_loop);
        RunLoop(run_loop)
    };
    HELD_BUTTONS.store(buttons_down(), Ordering::Relaxed);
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
        unsafe { CFRunLoopRunInMode(kCFRunLoopDefaultMode, ROUND, 0) };
        TAP_ROUND.store(now(), Ordering::Release);
        if listener.as_ref().is_none_or(|tap| !tap.is_on()) {
            // Turned off by macOS after a slow answer, or after a sleep.
            listener = Tap::new(LISTENS, MOVES | BUTTONS, listening, &me);
        }
    }
    let_go_because("not watching any more");
    let mut shared = lock(&RUN_LOOP);
    // Unless a later thread's is there already.
    if shared.as_ref().is_some_and(|run_loop| run_loop.0 == mine) {
        lock(&HOLDING).take();
        *shared = None;
    }
}

/// Lets go when anything hangs ([`mac_tap::must_let_go`]), and looks whether
/// the displays changed. On a thread that waits for nobody.
fn watchdog(stop: &AtomicBool) {
    const HELD_EVERY: Duration = Duration::from_millis(250);
    const ELSE_EVERY: Duration = Duration::from_millis(1_000);
    let mut displays = screens();
    let mut secure = false;
    let mut allowed = true;
    while !stop.load(Ordering::Acquire) {
        std::thread::sleep(if has_the_mouse() { HELD_EVERY } else { ELSE_EVERY });
        if has_the_mouse() {
            let health = Health {
                allowed: input::accessibility_granted(),
                // Never waits: the flow may hang with it locked.
                tap_off: HOLDING.try_lock().is_ok_and(|tap| tap.as_ref().is_some_and(|tap| !tap.is_on())),
                locked: super::session_locked(),
                tap_silent: Duration::from_millis(
                    now().wrapping_sub(TAP_ROUND.load(Ordering::Acquire)).min(60_000).into(),
                ),
                flow_stuck: pointer_out::stuck_for(),
            };
            if let Some(why) = mac_tap::must_let_go(health) {
                let_go_because(why);
            }
            let is_secure = IsSecureEventInputEnabled() != 0;
            if is_secure && !secure {
                tracing::info!("a password field on this Mac has the keyboard, so the keys stay here");
            }
            secure = is_secure;
            continue;
        }
        if let Ok(mut tap) = HOLDING.try_lock() {
            // One that was let go of without the flow.
            if !has_the_mouse() {
                tap.take();
            }
        }
        let granted = input::accessibility_granted();
        let now = screens();
        if now != displays || granted != allowed {
            (displays, allowed) = (now, granted);
            pointer_out::screens_changed();
        }
    }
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
        None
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
    fn alt_types(&self) -> bool {
        true
    }

    /// Control stands in for it, and is pressed for much else.
    fn win_is_home(&self) -> bool {
        false
    }

    fn hold(&self, _: Bounds) -> Option<(i32, i32)> {
        let at = self.cursor()?;
        let tap = {
            let run_loop = lock(&RUN_LOOP);
            Tap::new(HOLDS, MOVES | BUTTONS | KEYS | 1 << SCROLL, holding, run_loop.as_ref()?)?
        };
        WHEEL_REST.store(0, Ordering::Relaxed);
        *lock(&HOLDING) = Some(tap);
        HELD.store(true, Ordering::Release);
        // The cursor stays where it is while the mouse goes on saying how far it moves.
        CGAssociateMouseAndMouseCursorPosition(0);
        Some(at)
    }

    /// Nothing moves the cursor, and moves are measured by themselves.
    fn hold_again(&self) -> Option<(i32, i32)> {
        None
    }

    fn give_back(&self, (x, y): (i32, i32)) {
        // Let go of already, the user may have moved it since.
        if has_the_mouse() {
            CGWarpMouseCursorPosition(CGPoint { x: f64::from(x), y: f64::from(y) });
        }
        self.let_go();
    }

    fn let_go(&self) -> bool {
        let held = let_go_now();
        lock(&HOLDING).take();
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
    }
}
