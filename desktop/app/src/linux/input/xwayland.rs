// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Another PC's mouse on GNOME and KDE Plasma with Wayland, through XWayland.
//!
//! Mutter (from 46) and KWin (from 6.1) have XWayland hand XTest input on to
//! them, over libei. It then moves the desktop's own pointer, to a point on
//! any monitor, once the user allowed it in a question of the desktop's. Its
//! buttons and wheel go the same way, so they stay behind the moves they
//! belong to, also while the question is open: XWayland keeps them till then.
//!
//! Nobody tells an X11 program about the answer. What there is to see:
//! - After a no in the portal's question, XWayland plays what it kept on X11's
//!   own test pointer, which nothing else moves.
//! - KWin from 6.7 asks by itself, with a program that runs that long. After a
//!   no it runs again with the next move.
//!
//! Other desktops don't take XTest input: there it reaches X11 programs only.

use std::{
    cell::Cell,
    os::unix::fs::MetadataExt,
    sync::atomic::{AtomicBool, AtomicU8, Ordering},
    time::{Duration, Instant},
};

use super::*;
use crate::pointer_desk::Screen;

/// How long the desktop's screens, and whether it takes this, are good for.
const LOOK_EVERY: Duration = Duration::from_secs(3);
/// How long the mouse isn't let in after a no in the portal's question.
const REFUSED_FOR: Duration = Duration::from_secs(30 * 60);
/// ... and after KWin asked again: that may have been answered with a yes.
const ASKED_AGAIN_FOR: Duration = Duration::from_secs(5 * 60);
/// How long KWin's question is looked for once the mouse starts to move.
const WATCH_FOR: Duration = Duration::from_secs(5);
const WATCH_EVERY: Duration = Duration::from_millis(250);
/// The mouse stood still that long: a question may come anew.
const PAUSE: Duration = Duration::from_secs(2);
/// XWayland 24.1.2, as `XVendorRelease` has it: from there on it waits for all
/// of the desktop's devices before it hands on what it kept.
const HANDS_ON_IN_ORDER: c_int = 12_401_002;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Desktop {
    Mutter,
    KWin,
}

/// A desktop that takes XTest input, and its screens in its own coordinates.
#[derive(Clone, Debug, PartialEq)]
struct Taker {
    desktop: Desktop,
    /// KWin asks by itself, without the portal.
    asks_itself: bool,
    screens: Vec<Screen>,
}

static TAKER: Mutex<Option<(Instant, Option<Taker>)>> = Mutex::new(None);
static ANSWERS: Mutex<Answers> = Mutex::new(Answers::new());
/// The mouse of another PC goes this way now.
static IN_USE: AtomicBool = AtomicBool::new(false);
/// The buttons it holds down, as in `remote`: 1 left, 2 right, 4 middle.
static HELD: AtomicU8 = AtomicU8::new(0);

thread_local! {
    static TAKES_BUTTONS: Cell<bool> = const { Cell::new(false) };
}

/// What can be told of the user's answers.
#[derive(Debug)]
struct Answers {
    /// Where X11's test pointer was last seen.
    test_pointer: Option<(f64, f64)>,
    /// How often it moved: XWayland kept something to itself.
    kept: u8,
    /// KWin's question seen last, and whether it's open now.
    question: Option<u32>,
    open: bool,
    /// KWin's question is looked for until then, and was last looked for.
    watch_until: Option<Instant>,
    looked: Option<Instant>,
    moved: Option<Instant>,
    refused_until: Option<Instant>,
}

impl Answers {
    const fn new() -> Self {
        Self {
            test_pointer: None,
            kept: 0,
            question: None,
            open: false,
            watch_until: None,
            looked: None,
            moved: None,
            refused_until: None,
        }
    }

    fn refused(&self, now: Instant) -> bool {
        self.refused_until.is_some_and(|until| now < until)
    }

    fn refuse(&mut self, now: Instant, how_long: Duration) {
        *self = Self { refused_until: Some(now + how_long), ..Self::new() };
        tracing::info!("the desktop doesn't take another PC's mouse: the user said no");
    }

    /// X11's test pointer is at `at`. `expected` of its moves say nothing.
    fn see_test_pointer(&mut self, at: (f64, f64), expected: u8, now: Instant) {
        if self.test_pointer.replace(at).is_some_and(|before| before != at) {
            self.kept = self.kept.saturating_add(1);
            if self.kept > expected {
                self.refuse(now, REFUSED_FOR);
            }
        }
    }

    /// Whether to look for KWin's question with this move.
    fn watch_due(&mut self, now: Instant) -> bool {
        if self.moved.replace(now).is_none_or(|last| now.saturating_duration_since(last) >= PAUSE) {
            self.watch_until = Some(now + WATCH_FOR);
        }
        let due = self.watch_until.is_some_and(|until| now < until)
            && self.looked.is_none_or(|last| now.saturating_duration_since(last) >= WATCH_EVERY);
        if due {
            self.looked = Some(now);
        }
        due
    }

    /// KWin's question is open in the process `question`, or none is.
    fn see_question(&mut self, question: Option<u32>, now: Instant) {
        self.open = question.is_some();
        let Some(asking) = question else { return };
        self.watch_until = Some(now + WATCH_FOR);
        if self.question.replace(asking).is_some_and(|before| before != asking) {
            self.refuse(now, ASKED_AGAIN_FOR);
        }
    }

    /// Whether a press goes where the moves before it went. `expected` as in
    /// [`Self::see_test_pointer`]: before that the question is open.
    fn lets_press(&self, expected: u8, now: Instant) -> bool {
        !self.refused(now) && !self.open && self.kept >= expected
    }
}

fn answers() -> std::sync::MutexGuard<'static, Answers> {
    ANSWERS.lock().unwrap_or_else(|e| e.into_inner())
}

/// How often X11's test pointer moves without a no: on GNOME, an XWayland from
/// before [`HANDS_ON_IN_ORDER`] gets the device for buttons first after a yes. It
/// keeps the moves it had to itself then, and hands on the buttons.
fn expected_moves(desktop: Desktop, release: c_int) -> u8 {
    u8::from(desktop == Desktop::Mutter && release < HANDS_ON_IN_ORDER)
}

/// The desktop's screens, where another PC's mouse can go this way. Empty where
/// it can't, or the user said no.
pub(super) fn screens() -> Vec<Screen> {
    if answers().refused(Instant::now()) {
        return Vec::new();
    }
    let Some(taker) = taker() else { return Vec::new() };
    IN_USE.store(true, Ordering::Release);
    taker.screens
}

/// Another way places the pointer.
pub(super) fn not_in_use() {
    IN_USE.store(false, Ordering::Release);
}

pub(super) fn in_use() -> bool {
    IN_USE.load(Ordering::Acquire)
}

/// Whether the user said no to another PC's mouse that is here.
pub fn pointer_refused() -> bool {
    in_use() && answers().refused(Instant::now())
}

fn taker() -> Option<Taker> {
    let known = known_taker().clone();
    if let Some((at, taker)) = known
        && at.elapsed() < LOOK_EVERY
    {
        return taker;
    }
    // Not under the lock: the moves would wait for it.
    let taker = look();
    *known_taker() = Some((Instant::now(), taker.clone()));
    taker
}

fn known_taker() -> std::sync::MutexGuard<'static, Option<(Instant, Option<Taker>)>> {
    TAKER.lock().unwrap_or_else(|e| e.into_inner())
}

/// As it was last found.
fn last_taker() -> Option<Taker> {
    known_taker().as_ref().and_then(|(_, taker)| taker.clone())
}

fn look() -> Option<Taker> {
    // Without it a no can't be told. Opens the display too, which starts an
    // XWayland that only runs once something needs it.
    let mut readable = false;
    with_xtest(|_, dpy| readable = test_pointer(dpy).is_some());
    if !readable {
        return None;
    }
    let display = own_display(&std::env::var("DISPLAY").ok()?)?;
    let way = processes().find_map(|(_, dir, cmdline)| {
        hands_on(&cmdline, &display, || std::fs::read(dir.join("environ")).unwrap_or_default())
    })?;
    let (desktop, screens) = super::non_tokio(desktop_screens)?;
    (!screens.is_empty()).then_some(Taker { desktop, asks_itself: way == Way::Socket, screens })
}

/// `:0` of a `DISPLAY` on this PC.
fn own_display(display: &str) -> Option<String> {
    let (host, number) = display.rsplit_once(':')?;
    let number = number.split('.').next().filter(|n| !n.is_empty())?;
    matches!(host, "" | "unix").then(|| format!(":{number}"))
}

/// This user's processes: ID, folder in `/proc` and command line.
fn processes() -> impl Iterator<Item = (u32, std::path::PathBuf, Vec<u8>)> {
    // SAFETY: reads this process's own user ID.
    let user = unsafe { libc::geteuid() };
    std::fs::read_dir("/proc").into_iter().flatten().flatten().filter_map(move |entry| {
        let id = entry.file_name().to_str()?.parse().ok()?;
        entry.metadata().ok().filter(|m| m.uid() == user)?;
        let cmdline = std::fs::read(entry.path().join("cmdline")).ok()?;
        Some((id, entry.path(), cmdline))
    })
}

/// How XWayland hands XTest input on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Way {
    /// `-enable-ei-portal`: through the RemoteDesktop portal, which asks.
    Portal,
    /// `LIBEI_SOCKET`: straight to KWin, which asks unless it's set not to.
    Socket,
}

fn program(cmdline: &[u8]) -> &[u8] {
    let path = cmdline.split(|&b| b == 0).next().unwrap_or_default();
    path.rsplit(|&b| b == b'/').next().unwrap_or_default()
}

/// Whether this process is the XWayland behind `display`, and hands input on.
fn hands_on(cmdline: &[u8], display: &str, environ: impl FnOnce() -> Vec<u8>) -> Option<Way> {
    // `.Xwayland-wrapped` on NixOS.
    if !program(cmdline).windows(8).any(|name| name == b"Xwayland") {
        return None;
    }
    let mut args = cmdline.split(|&b| b == 0).skip(1);
    if !args.clone().any(|arg| arg == display.as_bytes()) {
        return None;
    }
    if args.any(|arg| arg == b"-enable-ei-portal") {
        return Some(Way::Portal);
    }
    environ()
        .split(|&b| b == 0)
        .any(|var| var.strip_prefix(b"LIBEI_SOCKET=").is_some_and(|path| !path.is_empty()))
        .then_some(Way::Socket)
}

/// KWin's question about this program, while it's open.
fn kwin_question() -> Option<u32> {
    let own = std::fs::read("/proc/self/cmdline").ok()?;
    let own = program(&own);
    processes().find_map(|(id, _, cmdline)| asks_about(&cmdline, own).then_some(id))
}

fn asks_about(cmdline: &[u8], own: &[u8]) -> bool {
    program(cmdline) == b"kwin_eis_prompter" && cmdline.split(|&b| b == 0).any(|arg| arg == own)
}

/// XTest input is in the desktop's coordinates, not X11's: with scaling the two differ.
fn desktop_screens() -> Option<(Desktop, Vec<Screen>)> {
    let conn = crate::platform::session_bus().ok()?;
    let mutter = "org.gnome.Mutter.DisplayConfig";
    if dbus_name_has_owner(&conn, mutter) {
        let reply = conn
            .call_method(
                Some(mutter),
                "/org/gnome/Mutter/DisplayConfig",
                Some(mutter),
                "GetCurrentState",
                &(),
            )
            .ok()?;
        let state = reply.body().deserialize::<MutterState>().ok()?;
        return Some((Desktop::Mutter, mutter_screens(&state)));
    }
    let kwin = "org.kde.KWin";
    if dbus_name_has_owner(&conn, kwin) {
        let reply = conn.call_method(Some(kwin), "/KWin", Some(kwin), "supportInformation", &()).ok()?;
        return Some((Desktop::KWin, kwin_screens(&reply.body().deserialize::<String>().ok()?)));
    }
    None
}

/// Connector, vendor, product and serial number.
type MonitorName = (String, String, String, String);
type Properties = HashMap<String, zbus::OwnedVariant>;
/// ID, width, height, refresh rate, preferred scale, scales, properties.
type MonitorMode = (String, i32, i32, f64, f64, Vec<f64>, Properties);
/// x, y, scale, transform, primary, monitors, properties.
type LogicalMonitor = (i32, i32, f64, u32, bool, Vec<MonitorName>, Properties);
/// What `GetCurrentState` of `org.gnome.Mutter.DisplayConfig` answers.
type MutterState = (u32, Vec<(MonitorName, Vec<MonitorMode>, Properties)>, Vec<LogicalMonitor>, Properties);

/// The screens in Mutter's coordinates, the main one first.
fn mutter_screens((_, monitors, logical, properties): &MutterState) -> Vec<Screen> {
    // 2: a screen is as large as its mode, whatever its scale.
    let physical = properties.get("layout-mode").and_then(|v| u32::try_from(v).ok()) == Some(2);
    let mut screens: Vec<(bool, Screen)> = logical
        .iter()
        .filter_map(|(x, y, scale, transform, primary, names, _)| {
            let (_, modes, _) = monitors.iter().find(|(name, ..)| names.contains(name))?;
            let current = |mode: &&MonitorMode| {
                mode.6.get("is-current").and_then(|v| bool::try_from(v).ok()).unwrap_or(false)
            };
            let &(_, width, height, ..) = modes.iter().find(current)?;
            // Odd ones are turned by a quarter.
            let (width, height) = if transform % 2 == 1 { (height, width) } else { (width, height) };
            let side = |pixels: i32| {
                if physical || *scale <= 0.0 { pixels } else { (f64::from(pixels) / scale).round() as i32 }
            };
            Some((*primary, Screen::new(*x, *y, side(width), side(height), 1.0)))
        })
        .collect();
    // Stable, as for X11's.
    screens.sort_by_key(|&(primary, _)| !primary);
    screens.into_iter().map(|(_, screen)| screen).collect()
}

/// The screens in KWin's coordinates, from what it says for a bug report. That
/// is in English whatever the language.
fn kwin_screens(information: &str) -> Vec<Screen> {
    let geometry = |line: &str| {
        let mut parts = line.trim().strip_prefix("Geometry: ")?.split([',', 'x']).map(str::parse::<i32>);
        let mut next = || parts.next()?.ok();
        Some(Screen::new(next()?, next()?, next()?, next()?, 1.0))
    };
    let mut screens: Vec<Screen> = Vec::new();
    for screen in information.lines().filter_map(geometry) {
        // Two that show the same are one place.
        if !screens.contains(&screen) {
            screens.push(screen);
        }
    }
    screens
}

/// `XIDeviceInfo`.
#[repr(C)]
#[allow(dead_code)]
struct DeviceInfo {
    id: c_int,
    name: *mut c_char,
    kind: c_int,
    attachment: c_int,
    enabled: c_int,
    class_count: c_int,
    classes: *mut *mut ValuatorInfo,
}

/// `XIValuatorClassInfo`. Every class starts with its type, and only one of
/// type [`VALUATOR`] is read further.
#[repr(C)]
#[allow(dead_code)]
struct ValuatorInfo {
    kind: c_int,
    source: c_int,
    number: c_int,
    label: c_ulong,
    min: f64,
    max: f64,
    value: f64,
    resolution: c_int,
    mode: c_int,
}

/// `XIValuatorClass`.
const VALUATOR: c_int = 2;
/// `XISlavePointer`.
const ATTACHED_POINTER: c_int = 3;

struct XiApi {
    query_device: unsafe extern "C" fn(*mut c_void, c_int, *mut c_int) -> *mut DeviceInfo,
    free_info: unsafe extern "C" fn(*mut DeviceInfo),
    vendor_release: unsafe extern "C" fn(*mut c_void) -> c_int,
}

fn xi_api() -> Option<&'static XiApi> {
    static API: OnceLock<Option<XiApi>> = OnceLock::new();
    // SAFETY: the libraries stay loaded, and each symbol has the type Xlib and
    // libXi declare for it.
    API.get_or_init(|| unsafe {
        let x11 = libc::dlopen(c"libX11.so.6".as_ptr(), libc::RTLD_LAZY | libc::RTLD_LOCAL);
        let xi = libc::dlopen(c"libXi.so.6".as_ptr(), libc::RTLD_LAZY | libc::RTLD_LOCAL);
        if x11.is_null() || xi.is_null() {
            return None;
        }
        Some(XiApi {
            query_device: load_sym(xi, c"XIQueryDevice")?,
            free_info: load_sym(xi, c"XIFreeDeviceInfo")?,
            vendor_release: load_sym(x11, c"XVendorRelease")?,
        })
    })
    .as_ref()
}

/// Where X11's test pointer is: the device XTest moves when the input stays in X11.
fn test_pointer(dpy: *mut c_void) -> Option<(f64, f64)> {
    let xi = xi_api()?;
    let mut found = None;
    // SAFETY: `dpy` is the open display `with_xtest` holds. The list has `count`
    // devices, each with a name and `class_count` classes, until it's freed here.
    unsafe {
        let mut count = 0;
        // 0: all devices.
        let devices = (xi.query_device)(dpy, 0, &mut count);
        if devices.is_null() {
            return None;
        }
        for device in std::slice::from_raw_parts(devices, usize::try_from(count).unwrap_or(0)) {
            if device.kind != ATTACHED_POINTER
                || device.name.is_null()
                || !CStr::from_ptr(device.name).to_bytes().ends_with(b"XTEST pointer")
                || device.classes.is_null()
            {
                continue;
            }
            let classes =
                std::slice::from_raw_parts(device.classes, usize::try_from(device.class_count).unwrap_or(0));
            let axis = |number| {
                classes.iter().find_map(|&class| {
                    // Only as far as the type before it's known.
                    let valuator = !class.is_null() && *class.cast::<c_int>() == VALUATOR;
                    (valuator && (*class).number == number).then(|| (*class).value)
                })
            };
            found = axis(0).zip(axis(1));
            break;
        }
        (xi.free_info)(devices);
    }
    found
}

/// Whether `dpy`'s XWayland and this desktop keep the first moves to
/// themselves after a yes ([`expected_moves`]).
fn expected_here(desktop: Desktop, dpy: *mut c_void) -> u8 {
    // SAFETY: reads what the open display's server said as it connected.
    let release = xi_api().map_or(0, |xi| unsafe { (xi.vendor_release)(dpy) });
    expected_moves(desktop, release)
}

/// Puts the desktop's pointer on (`x`, `y`) of [`screens`]. False once the user
/// said no.
pub(super) fn put(x: i32, y: i32) -> bool {
    let Some(taker) = last_taker() else { return false };
    let now = Instant::now();
    if taker.asks_itself && answers().watch_due(now) {
        let question = kwin_question();
        answers().see_question(question, now);
    }
    let mut sent = false;
    with_xtest(|api, dpy| {
        let Some(at) = test_pointer(dpy) else { return };
        {
            let mut answers = answers();
            if !answers.refused(now) {
                answers.see_test_pointer(at, expected_here(taker.desktop, dpy), now);
            }
            // Another move would have the desktop ask again.
            if answers.refused(now) {
                return;
            }
        }
        // SAFETY: `dpy` is the open display `with_xtest` holds.
        sent = unsafe { (api.fake_motion)(dpy, -1, x, y, 0) } != 0;
    });
    sent
}

/// Runs `f` for another PC's mouse: its buttons and wheel go the way its moves go.
pub fn with_its_buttons(f: impl FnOnce()) {
    struct Restore(bool);

    impl Drop for Restore {
        fn drop(&mut self) {
            TAKES_BUTTONS.set(self.0);
        }
    }

    let _restore = Restore(TAKES_BUTTONS.replace(in_use()));
    f();
}

pub(super) fn takes_buttons() -> bool {
    TAKES_BUTTONS.get()
}

/// Whether a press or the wheel goes where the pointer was put.
fn lets_press(dpy: *mut c_void) -> bool {
    last_taker().is_some_and(|taker| answers().lets_press(expected_here(taker.desktop, dpy), Instant::now()))
}

fn bit(button: MouseButton) -> u8 {
    match button {
        MouseButton::Left => 1,
        MouseButton::Right => 2,
        MouseButton::Middle => 4,
    }
}

/// Presses or lets go of `button`. A press that would land elsewhere is dropped.
pub(super) fn button(button: MouseButton, action: ButtonAction) {
    let number = x11_button_num(button);
    if action != ButtonAction::Up {
        with_xtest(|api, dpy| {
            if lets_press(dpy) {
                HELD.fetch_or(bit(button), Ordering::AcqRel);
                // SAFETY: `dpy` is the open display `with_xtest` holds.
                unsafe { (api.fake_button)(dpy, number, 1, 0) };
            }
        });
    }
    if action != ButtonAction::Down {
        let_go(button);
    }
}

/// Lets go of `button` if it was pressed this way.
pub(super) fn let_go(button: MouseButton) {
    if HELD.fetch_and(!bit(button), Ordering::AcqRel) & bit(button) != 0 {
        with_xtest(|api, dpy| {
            // SAFETY: `dpy` is the open display `with_xtest` holds.
            unsafe { (api.fake_button)(dpy, x11_button_num(button), 0, 0) };
        });
    }
}

/// Turns the wheel by notches, positive right and down.
pub(super) fn scroll(nx: i32, ny: i32) {
    with_xtest(|api, dpy| {
        if !lets_press(dpy) {
            return;
        }
        for (notches, back, forward) in [(ny, 4, 5), (nx, 6, 7)] {
            let button = if notches > 0 { forward } else { back };
            for _ in 0..notches.unsigned_abs() {
                // SAFETY: `dpy` is the open display `with_xtest` holds.
                unsafe {
                    (api.fake_button)(dpy, button, 1, 0);
                    (api.fake_button)(dpy, button, 0, 0);
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cmdline(args: &[&str]) -> Vec<u8> {
        args.iter().flat_map(|arg| arg.bytes().chain([0])).collect()
    }

    #[test]
    fn xwayland_says_whether_it_hands_input_on() {
        let none = || Vec::new();
        let never = || -> Vec<u8> { panic!("the command line already says") };
        // As Mutter 48 and KWin 6.3 start it.
        let gnome = cmdline(&["/usr/bin/Xwayland", ":0", "-rootless", "-auth", "a", "-enable-ei-portal"]);
        assert_eq!(hands_on(&gnome, ":0", never), Some(Way::Portal));
        assert_eq!(hands_on(&gnome, ":1", never), None, "another display");
        let nix = cmdline(&["/nix/store/x/bin/.Xwayland-wrapped", ":0", "-enable-ei-portal"]);
        assert_eq!(hands_on(&nix, ":0", never), Some(Way::Portal));
        // KWin 6.8, and Sway.
        let plain = cmdline(&["Xwayland", ":1", "-rootless", "-terminate", "10"]);
        let socket = || cmdline(&["HOME=/home/x", "LIBEI_SOCKET=/proc/self/fd/40"]);
        assert_eq!(hands_on(&plain, ":1", socket), Some(Way::Socket));
        assert_eq!(hands_on(&plain, ":1", none), None);
        assert_eq!(hands_on(&plain, ":1", || cmdline(&["LIBEI_SOCKET="])), None);
        let other = cmdline(&["/usr/bin/kwin_wayland", ":0", "-enable-ei-portal"]);
        assert_eq!(hands_on(&other, ":0", never), None);

        assert_eq!(own_display(":0").as_deref(), Some(":0"));
        assert_eq!(own_display("unix:1.0").as_deref(), Some(":1"));
        assert_eq!(own_display("localhost:10.0"), None);
        assert_eq!(own_display(""), None);
    }

    #[test]
    fn kwins_question_is_known_by_its_program_and_about_whom() {
        let asks = cmdline(&["/usr/libexec/kwin_eis_prompter", "--client", "nectarlink-desktop"]);
        assert!(asks_about(&asks, b"nectarlink-desktop"));
        assert!(!asks_about(&asks, b"xdotool"));
        assert!(!asks_about(&cmdline(&["nectarlink-desktop"]), b"nectarlink-desktop"));
    }

    #[test]
    fn mutters_screens_are_in_its_own_coordinates() {
        let name = |connector: &str| (connector.to_owned(), "V".into(), "P".into(), "S".into());
        let mode = |width, height, current: bool| -> MonitorMode {
            let properties = HashMap::from([(
                "is-current".to_owned(),
                zbus::OwnedVariant::try_from(zbus::Variant::from(current)).unwrap(),
            )]);
            (format!("{width}x{height}"), width, height, 60.0, 1.0, vec![1.0, 2.0], properties)
        };
        let state = |layout: u32| -> MutterState {
            let layout = zbus::OwnedVariant::try_from(zbus::Variant::from(layout)).unwrap();
            (
                7,
                vec![
                    (name("HDMI-1"), vec![mode(1920, 1080, true)], HashMap::new()),
                    (name("eDP-1"), vec![mode(1280, 800, false), mode(2880, 1800, true)], HashMap::new()),
                ],
                vec![
                    (1440, 0, 1.0, 1, false, vec![name("HDMI-1")], HashMap::new()),
                    (0, 0, 2.0, 0, true, vec![name("eDP-1")], HashMap::new()),
                ],
                HashMap::from([("layout-mode".to_owned(), layout)]),
            )
        };
        let screen = |x, y, w, h| Screen::new(x, y, w, h, 1.0);
        // The main one first; the other is turned by a quarter.
        assert_eq!(mutter_screens(&state(1)), [screen(0, 0, 1440, 900), screen(1440, 0, 1080, 1920)]);
        assert_eq!(mutter_screens(&state(2)), [screen(0, 0, 2880, 1800), screen(1440, 0, 1080, 1920)]);
        // As Mutter's own description of the answer has it.
        let message = zbus::message::Message::signal("/a", "a.b", "C").build(&state(1)).unwrap();
        assert_eq!(
            message.header().signature().to_string_no_parens(),
            "ua((ssss)a(siiddada{sv})a{sv})a(iiduba(ssss)a{sv})a{sv}"
        );
    }

    #[test]
    fn kwins_screens_come_from_what_it_says_for_a_bug_report() {
        let said = "KWin Support Information:\n\nScreens\n=======\nNumber of Screens: 3\n\n\
                    Screen 0:\n---------\nName: eDP-1\nEnabled: 1\nGeometry: 0,0,1536x960\nScale: 1.25\n\
                    Screen 1:\n---------\nName: DP-1\nEnabled: 1\nGeometry: -1920,-120,1920x1080\nScale: 1\n\
                    Screen 2:\n---------\nName: HDMI-A-1\nEnabled: 1\nGeometry: 0,0,1536x960\nScale: 1\n\
                    Compositing\n===========\nGeometry: unknown\n";
        assert_eq!(
            kwin_screens(said),
            [Screen::new(0, 0, 1536, 960, 1.0), Screen::new(-1920, -120, 1920, 1080, 1.0)]
        );
        assert!(kwin_screens("").is_empty());
    }

    #[test]
    fn a_no_in_the_portals_question_ends_it() {
        let now = Instant::now();
        let mut answers = Answers::new();
        // Asked, then allowed: X11's own test pointer never moves.
        for _ in 0..3 {
            answers.see_test_pointer((960.0, 540.0), 0, now);
        }
        assert!(answers.lets_press(0, now) && !answers.refused(now));
        // XWayland played what it kept there: the user said no.
        answers.see_test_pointer((0.0, 300.0), 0, now);
        assert!(answers.refused(now) && !answers.lets_press(0, now));
        // Later the user may be asked again.
        let later = now + REFUSED_FOR;
        assert!(!answers.refused(later));
        answers.see_test_pointer((5.0, 5.0), 0, later);
        assert!(!answers.refused(later));
    }

    #[test]
    fn an_old_xwayland_on_gnome_takes_no_press_before_the_answer() {
        assert_eq!(expected_moves(Desktop::Mutter, 12_302_006), 1);
        assert_eq!(expected_moves(Desktop::Mutter, 12_401_002), 0);
        assert_eq!(expected_moves(Desktop::KWin, 12_302_006), 0);
        let now = Instant::now();
        let mut answers = Answers::new();
        answers.see_test_pointer((960.0, 540.0), 1, now);
        assert!(!answers.lets_press(1, now), "a yes would hand the press on, and not the move before it");
        answers.see_test_pointer((0.0, 300.0), 1, now);
        assert!(answers.lets_press(1, now), "answered, with a yes as far as can be told");
        answers.see_test_pointer((0.0, 310.0), 1, now);
        assert!(answers.refused(now), "a second time is a no");
    }

    #[test]
    fn kwin_asking_again_means_no() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut answers = Answers::new();
        assert!(answers.watch_due(at(0)));
        assert!(!answers.watch_due(at(100)), "not with every move");
        answers.see_question(Some(41), at(300));
        assert!(!answers.lets_press(0, at(300)), "the question is open");
        answers.see_question(Some(41), at(600));
        answers.see_question(None, at(900));
        assert!(answers.lets_press(0, at(900)));
        // Allowed: no other comes, and it's no longer looked for.
        assert!(answers.watch_due(at(900)));
        for ms in (1_000..6_000).step_by(500) {
            answers.watch_due(at(ms));
        }
        assert!(!answers.watch_due(at(6_000)));
        // After a pause it is again, and a second question means no.
        assert!(answers.watch_due(at(9_000)));
        answers.see_question(Some(57), at(9_000));
        assert!(answers.refused(at(9_000)));
        assert!(!answers.refused(at(9_000) + ASKED_AGAIN_FOR));
    }
}
