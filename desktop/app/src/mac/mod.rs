// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! macOS integration: system facts, single instance, clipboard, sound,
//! notifications, volume, and shell operations.

pub mod audio;
pub mod audio_in;
pub mod audio_out;
pub mod autostart;
pub mod badge;
pub mod ble_beacon;
pub mod bluetooth_link;
pub mod brightness;
pub mod browser;
pub mod bt_hfp;
pub mod clipboard;
pub mod doctor;
pub mod doorbell;
pub mod elevated;
pub mod h264;
pub mod http;
pub mod image;
pub mod input;
pub(crate) use input::screen_keeper;
pub mod island_aware;
pub mod jumplist;
pub mod media_sessions;
#[path = "../linux/mp4.rs"]
pub mod mp4;
pub mod net;
pub mod pointer_hooks;
pub mod programs;
pub mod quiet;
pub mod radios;
pub mod share;
pub mod share_target;
pub mod shell;
pub mod shortcut;
pub mod single_instance;
pub mod smtc;
pub mod sound;
pub mod storage;
pub mod toast;
pub mod tray;
pub mod vcam;
pub(crate) mod video_source;
pub mod wallpaper;
pub mod widget;
pub mod wifi;
pub mod wifi_share;
pub mod wol;

/// Spawns `cmd` with null stdio and reaps the child in a background thread so
/// terminated subprocesses never remain as `<defunct>` zombies.
pub(crate) fn spawn_and_reap(mut cmd: std::process::Command) -> std::io::Result<()> {
    let mut child = cmd
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()?;
    let _ = std::thread::Builder::new().name("child-reaper".into()).spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

/// Machine GUID on macOS: the Mac's serial number.
#[allow(unsafe_code)]
pub fn machine_guid() -> Option<String> {
    let mut buffer = [0u8; 256];
    // SAFETY: writes a NUL-terminated string of at most the length passed.
    if !unsafe { nl_mac_serial_number(buffer.as_mut_ptr().cast(), buffer.len()) } {
        return None;
    }
    let serial = std::ffi::CStr::from_bytes_until_nul(&buffer).ok()?.to_str().ok()?.trim();
    (!serial.is_empty()).then(|| serial.to_owned())
}

/// The signed-in account, by its user ID: every account here has the same
/// [`machine_guid`].
#[allow(unsafe_code)]
pub fn account_id() -> Option<String> {
    // SAFETY: takes nothing and never fails.
    Some(unsafe { libc::getuid() }.to_string())
}

/// This Mac by its hardware: [`machine_guid`] is its serial number already.
pub fn computer_id() -> Option<String> {
    None
}

/// How long this Mac has been running, in seconds, sleep included.
#[allow(unsafe_code)]
pub fn uptime() -> Option<u64> {
    let mut time = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: writes the time through the pointer to our own local.
    let read = unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut time) } == 0;
    u64::try_from(time.tv_sec).ok().filter(|_| read)
}

/// The macOS version as `sw_vers` writes it: "26.6", or "14.4.1".
#[allow(unsafe_code)]
pub fn os_version() -> String {
    let (mut major, mut minor, mut patch) = (0, 0, 0);
    // SAFETY: writes three integers through the pointers to our own locals.
    unsafe { nl_mac_os_version(&mut major, &mut minor, &mut patch) };
    version_text(major, minor, patch)
}

fn version_text(major: i64, minor: i64, patch: i64) -> String {
    if patch == 0 { format!("{major}.{minor}") } else { format!("{major}.{minor}.{patch}") }
}

/// Whether this Mac runs on its battery now, and whether it has one built in.
#[allow(unsafe_code)]
fn power() -> (bool, bool) {
    let (mut on_battery, mut has_battery) = (false, false);
    // SAFETY: writes two flags through the pointers to our own locals.
    unsafe { nl_mac_power(&mut on_battery, &mut has_battery) };
    (on_battery, has_battery)
}

/// Whether this Mac runs on its battery right now.
pub fn on_battery() -> bool {
    power().0
}

/// Starts watching the keyboard layout, the look, Low Power Mode and waking
/// up. On the main thread, once, after the app object is made.
#[allow(unsafe_code)]
pub fn watch_system() {
    // SAFETY: the callback matches the type and lives as long as the app.
    unsafe { nl_mac_system_watch(input::layout_changed) };
}

/// Whether CoreGraphics says this session is locked, or `None` when the
/// session dictionary can't be read.
///
/// `CGSessionCopyCurrentDictionary` is the public CoreGraphics view of the
/// current login session. Measured on macOS 26.6: while the screen is locked the
/// dictionary carries `CGSSessionScreenIsLocked = true`; when it is unlocked the
/// key is absent entirely, and `kCGSSessionOnConsoleKey` stays true throughout,
/// so only the screen-lock key can answer this.
#[allow(unsafe_code)]
pub fn session_lock_state() -> Option<bool> {
    let dictionary = unsafe { CGSessionCopyCurrentDictionary() };
    if dictionary.is_null() {
        return None;
    }
    let screen_locked = dictionary_bool(dictionary, "CGSSessionScreenIsLocked");
    // SAFETY: CGSessionCopyCurrentDictionary returns one reference we own.
    unsafe { CFRelease(dictionary) };
    Some(is_locked(screen_locked))
}

/// Whether the session is locked, so nothing the phone sends should pop up on
/// this Mac. A dictionary that can't be read counts as unlocked, like Linux
/// when `LockedHint` is missing: better to show a notification than to hide
/// every one.
pub fn session_locked() -> bool {
    session_lock_state().unwrap_or(false)
}

/// Whether another user's session is on the screen (fast user switching).
/// `false` when macOS doesn't say.
#[allow(unsafe_code)]
pub(crate) fn another_session_shown() -> bool {
    let dictionary = unsafe { CGSessionCopyCurrentDictionary() };
    if dictionary.is_null() {
        return false;
    }
    let shown = dictionary_bool(dictionary, "kCGSSessionOnConsoleKey");
    // SAFETY: CGSessionCopyCurrentDictionary returns one reference we own.
    unsafe { CFRelease(dictionary) };
    shown == Some(false)
}

/// The lock decision on its own, so it can be tested without CoreFoundation.
/// Only `true` means locked: the key is absent while the screen is unlocked.
fn is_locked(screen_locked: Option<bool>) -> bool {
    screen_locked == Some(true)
}

type CFTypeRef = *const std::ffi::c_void;

#[allow(unsafe_code)]
#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    /// A +1 dictionary describing the current login session, or null.
    fn CGSessionCopyCurrentDictionary() -> CFTypeRef;
}

#[allow(unsafe_code)]
#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    static kCFBooleanTrue: CFTypeRef;
    static kCFTypeDictionaryKeyCallBacks: u8;
    static kCFTypeDictionaryValueCallBacks: u8;
    fn CFDictionaryCreate(
        allocator: CFTypeRef,
        keys: *const CFTypeRef,
        values: *const CFTypeRef,
        num_values: isize,
        key_call_backs: *const std::ffi::c_void,
        value_call_backs: *const std::ffi::c_void,
    ) -> CFTypeRef;
    fn CFDictionaryGetValue(dictionary: CFTypeRef, key: CFTypeRef) -> CFTypeRef;
    fn CFBooleanGetValue(boolean: CFTypeRef) -> u8;
    fn CFGetTypeID(value: CFTypeRef) -> usize;
    fn CFBooleanGetTypeID() -> usize;
    fn CFStringCreateWithCString(alloc: CFTypeRef, text: *const std::ffi::c_char, encoding: u32)
    -> CFTypeRef;
    fn CFRelease(value: CFTypeRef);
}

#[allow(unsafe_code)]
#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    static kAXTrustedCheckOptionPrompt: CFTypeRef;
    fn AXIsProcessTrustedWithOptions(options: CFTypeRef) -> u8;
}

/// The list in Privacy & Security that lets NectarLink move the mouse and
/// type, as this macOS calls it.
pub fn input_pane() -> nectarlink_desktop_logic::mac_permission::InputPane {
    nectarlink_desktop_logic::mac_permission::InputPane::of_version(&os_version())
}

/// System Settings URL for Privacy & Security, at who may read the clipboard.
const CLIPBOARD_SETTINGS_URL: &str =
    "x-apple.systempreferences:com.apple.preference.security?Privacy_Pasteboard";

/// Opens System Settings where the user says which apps may read the clipboard.
pub fn open_clipboard_settings() {
    let _ = shell::open_url(CLIPBOARD_SETTINGS_URL);
}

/// Asks macOS for the permission to move the mouse and type, so NectarLink is
/// in the list ([`input_pane`]) or, from 27.3, among the apps to add to it, and
/// opens System Settings there.
#[allow(unsafe_code)]
pub fn open_accessibility_settings() {
    // SAFETY: `kAXTrustedCheckOptionPrompt` and `kCFBooleanTrue` are live CF
    // singletons; CoreFoundation owns the callback tables; `opts` is released
    // immediately after the call if non-null.
    unsafe {
        let keys = [kAXTrustedCheckOptionPrompt];
        let values = [kCFBooleanTrue];
        let opts = CFDictionaryCreate(
            std::ptr::null(),
            keys.as_ptr(),
            values.as_ptr(),
            1,
            (&raw const kCFTypeDictionaryKeyCallBacks).cast(),
            (&raw const kCFTypeDictionaryValueCallBacks).cast(),
        );
        if !opts.is_null() {
            let _ = AXIsProcessTrustedWithOptions(opts);
            CFRelease(opts);
        }
    }
    let _ = shell::open_url(input_pane().url());
}

/// A boolean entry of `dictionary`, or `None` when the key is absent or holds
/// something other than a CFBoolean.
#[allow(unsafe_code)]
fn dictionary_bool(dictionary: CFTypeRef, key: &str) -> Option<bool> {
    /// `kCFStringEncodingUTF8`.
    const UTF8: u32 = 0x0800_0100;
    let key = std::ffi::CString::new(key).ok()?;
    // SAFETY: `key` is a live NUL-terminated string and the call copies it.
    let key_ref = unsafe { CFStringCreateWithCString(std::ptr::null(), key.as_ptr(), UTF8) };
    if key_ref.is_null() {
        return None;
    }
    // SAFETY: both are live CoreFoundation objects; the value stays borrowed.
    let value = unsafe { CFDictionaryGetValue(dictionary, key_ref) };
    // SAFETY: `key_ref` came from CFStringCreateWithCString and is ours.
    unsafe { CFRelease(key_ref) };
    if value.is_null() {
        return None;
    }
    // The session dictionary holds strings, numbers and booleans, and reading a
    // non-boolean as one would be unsound, so check the type first.
    // SAFETY: `value` is a non-null CoreFoundation object owned by the dictionary.
    if unsafe { CFGetTypeID(value) } != unsafe { CFBooleanGetTypeID() } {
        return None;
    }
    // SAFETY: the check above proved `value` is a CFBoolean.
    Some(unsafe { CFBooleanGetValue(value) != 0 })
}

/// Whether this Mac has a battery built in (a MacBook).
pub fn is_laptop() -> bool {
    power().1
}

/// Whether Low Power Mode is on.
#[allow(unsafe_code)]
pub fn power_saver() -> bool {
    // SAFETY: reads a setting; no arguments.
    unsafe { nl_mac_low_power() }
}

/// No system accent to follow here: the Fluent theme uses its own blue.
pub fn accent_colors() -> Option<([u8; 3], [u8; 3])> {
    None
}

/// Whether macOS is in dark mode.
#[allow(unsafe_code)]
pub fn system_dark() -> bool {
    // SAFETY: reads a setting; no arguments.
    unsafe { nl_mac_dark() }
}

/// Whether the desktop is shown somewhere else: macOS doesn't say.
pub fn remote_session() -> bool {
    false
}

/// Whether Reduce Motion is enabled.
#[allow(unsafe_code)]
pub fn reduce_motion() -> bool {
    // SAFETY: reads a setting; no arguments.
    unsafe { nl_mac_reduce_motion() }
}

#[allow(unsafe_code)]
unsafe extern "C" {
    /// `mac_system.mm`: reads the keyboard layout into `layout_changed` and
    /// watches it, the look, the power mode and waking up. Main thread.
    fn nl_mac_system_watch(layout_changed: unsafe extern "C" fn(*const u16, usize));
    /// `mac_system.mm`: calls `changed` on any thread when the network changes.
    pub(crate) fn nl_mac_net_watch(changed: extern "C" fn());
    /// `mac_system.mm`: ends that watch.
    pub(crate) fn nl_mac_net_stop();
    /// `mac_system.mm`: whether macOS is in dark mode. Any thread.
    fn nl_mac_dark() -> bool;
    /// `mac_system.mm`: whether Reduce motion is on.
    fn nl_mac_reduce_motion() -> bool;
    /// `mac_system.mm`: whether Low Power Mode is on.
    fn nl_mac_low_power() -> bool;
    /// `mac_system.mm`: the macOS version.
    fn nl_mac_os_version(major: *mut i64, minor: *mut i64, patch: *mut i64);
    /// `mac_system.mm`: the serial number, NUL-terminated in `out`.
    fn nl_mac_serial_number(out: *mut std::ffi::c_char, size: usize) -> bool;
    /// `mac_system.mm`: keeps macOS from slowing the app down in the background. Any thread.
    fn nl_mac_no_nap(on: bool);
    /// `mac_system.mm`: on battery now, and has a battery.
    fn nl_mac_power(on_battery: *mut bool, has_battery: *mut bool);
}

#[allow(unsafe_code)]
unsafe extern "C" {
    /// `mac_window.mm`: the primary screen's work area; false without a screen.
    pub(crate) fn nl_mac_work_area(x: *mut i32, y: *mut i32, width: *mut i32, height: *mut i32) -> bool;
    /// `mac_window.mm`: makes the window titled `title` an overlay (above
    /// others, on every Space, kept when the app isn't active).
    pub(crate) fn nl_mac_style_overlay_window(title: *const std::ffi::c_char, non_activating: bool);
    /// `mac_window.mm`: frontmost external application's PID, or 0 if ours.
    pub(crate) fn nl_mac_frontmost_external_pid() -> i32;
    /// `mac_window.mm`: whether the external application with `pid` is still running.
    pub(crate) fn nl_mac_pid_alive(pid: i32) -> bool;
    /// `mac_window.mm`: activates the external application with `pid`.
    pub(crate) fn nl_mac_activate_pid(pid: i32) -> bool;
    /// `mac_status_item.mm`: what the menu bar item shows while something is
    /// live (`glyph` is a `menu_bar_island::Glyph`), and its tooltip.
    pub(crate) fn nl_mac_status_item_set_live(
        glyph: i32,
        full: *const std::ffi::c_char,
        short_text: *const std::ffi::c_char,
        tooltip: *const std::ffi::c_char,
        cap: f64,
    );
    /// `mac_status_item.mm`: the item, its screen and that screen below the
    /// menu bar, 12 values in points; false while not known.
    pub(crate) fn nl_mac_status_item_anchor(out: *mut f64) -> bool;
    /// `mac_status_item.mm`: whether the item can be seen.
    pub(crate) fn nl_mac_status_item_in_sight() -> bool;
    /// `mac_status_item.mm`: the Island's card is open under the item.
    pub(crate) fn nl_mac_status_item_set_panel_open(open: bool);
    /// `mac_status_item.mm`: the badge on the Dock icon and beside the menu
    /// bar item's icon (`label`, empty for none).
    pub(crate) fn nl_mac_set_badge(label: *const std::ffi::c_char);
}

/// The primary display's work area, the screen minus the menu bar and the
/// Dock, in physical pixels: `(left, top, width, height)`.
#[allow(unsafe_code)]
pub fn work_area() -> Option<(i32, i32, i32, i32)> {
    let (mut x, mut y, mut w, mut h) = (0, 0, 0, 0);
    // SAFETY: writes four integers through the pointers to our own locals.
    unsafe { nl_mac_work_area(&mut x, &mut y, &mut w, &mut h) }.then_some((x, y, w, h))
}

/// How far this PC's time zone is from UTC at `at_ms` (Unix milliseconds).
pub fn local_offset_ms(at_ms: i64) -> i64 {
    crate::bridge::native::ffi::mac_local_offset_ms(at_ms)
}

/// Free bytes on the drive holding `path`.
pub fn free_space(path: &std::path::Path) -> Option<u64> {
    let s = path.to_str()?;
    let mut ok = false;
    let bytes = crate::bridge::native::ffi::mac_free_space(s, &mut ok);
    ok.then_some(bytes)
}

/// Fills `buf` from cryptographic randomness.
pub fn secure_random(buf: &mut [u8]) -> bool {
    use std::io::Read;
    if let Ok(mut f) = std::fs::File::open("/dev/urandom") { f.read_exact(buf).is_ok() } else { false }
}

/// On macOS, COM is not used. Runs `f` directly.
#[allow(dead_code)]
pub fn with_com<T>(f: impl FnOnce() -> T) -> T {
    f()
}

#[allow(dead_code)]
pub(crate) fn reg_string(_root: u32, _key: &str, _value: &str) -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn work_area_is_inside_the_screen_when_there_is_one() {
        // No screen on a headless runner: nothing to check then.
        if let Some((x, y, w, h)) = work_area() {
            assert!(x >= 0 && y >= 0 && w > 0 && h > 0, "{x},{y} {w}x{h}");
        }
    }

    #[test]
    fn the_version_reads_as_macos_writes_it() {
        assert_eq!(version_text(26, 6, 0), "26.6");
        assert_eq!(version_text(14, 4, 1), "14.4.1");
        let (major, _) = os_version().split_once('.').map(|(a, b)| (a.to_owned(), b.to_owned())).unwrap();
        assert!(major.parse::<u32>().unwrap() >= 14);
    }

    #[test]
    fn the_macs_own_facts_answer() {
        assert!(machine_guid().is_none_or(|id| !id.is_empty() && !id.contains('"')));
        assert!(!on_battery() || is_laptop(), "only a Mac with a battery runs on it");
        let _ = (system_dark(), reduce_motion(), power_saver());
    }

    #[test]
    fn styling_a_window_that_isnt_there_does_nothing() {
        tray::apply_no_activate_style_by_title("no such window");
    }

    #[test]
    fn free_space_returns_some_on_system_drive() {
        let space = free_space(std::path::Path::new("/"));
        assert!(space.is_some());
    }

    #[test]
    fn locked_only_when_the_key_says_so() {
        assert!(is_locked(Some(true)));
        assert!(!is_locked(Some(false)));
        // The key is absent, not `false`, while the screen is unlocked (measured).
        assert!(!is_locked(None));
    }

    #[test]
    fn reads_this_machines_session_without_panicking() {
        // Whatever this machine's state, the call must answer, not crash.
        let _ = session_locked();
    }

    #[test]
    fn spawn_and_reap_runs_and_reports_missing_binary() {
        assert!(spawn_and_reap(std::process::Command::new("/usr/bin/true")).is_ok());
        assert!(spawn_and_reap(std::process::Command::new("/nonexistent/nectarlink/helper")).is_err());
    }
}
