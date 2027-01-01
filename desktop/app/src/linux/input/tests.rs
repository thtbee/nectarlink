// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

#[derive(Debug, PartialEq)]
enum PortalCall {
    Key(&'static str, i32, u32),
    Motion(u32, f64, f64),
    Button(i32, u32),
    Scroll(u32, i32),
}

#[derive(Clone)]
struct MockRemoteDesktop(Arc<Mutex<Vec<PortalCall>>>);

#[zbus::interface(name = "org.freedesktop.portal.RemoteDesktop")]
impl MockRemoteDesktop {
    fn notify_keyboard_keycode(
        &self,
        _session_handle: zbus::OwnedObjectPath,
        _options: HashMap<String, zbus::OwnedVariant>,
        keycode: i32,
        state: u32,
    ) {
        self.0.lock().unwrap().push(PortalCall::Key("keycode", keycode, state));
    }

    fn notify_keyboard_keysym(
        &self,
        _session_handle: zbus::OwnedObjectPath,
        _options: HashMap<String, zbus::OwnedVariant>,
        keysym: i32,
        state: u32,
    ) {
        self.0.lock().unwrap().push(PortalCall::Key("keysym", keysym, state));
    }

    fn notify_pointer_motion_absolute(
        &self,
        _session_handle: zbus::OwnedObjectPath,
        _options: HashMap<String, zbus::OwnedVariant>,
        stream: u32,
        x: f64,
        y: f64,
    ) -> zbus::fdo::Result<()> {
        self.0.lock().unwrap().push(PortalCall::Motion(stream, x, y));
        if x == 0.0 {
            return Err(zbus::fdo::Error::Failed("test motion failure".into()));
        }
        Ok(())
    }

    fn notify_pointer_button(
        &self,
        _session_handle: zbus::OwnedObjectPath,
        _options: HashMap<String, zbus::OwnedVariant>,
        button: i32,
        state: u32,
    ) {
        self.0.lock().unwrap().push(PortalCall::Button(button, state));
    }

    fn notify_pointer_axis_discrete(
        &self,
        _session_handle: zbus::OwnedObjectPath,
        _options: HashMap<String, zbus::OwnedVariant>,
        axis: u32,
        steps: i32,
    ) {
        self.0.lock().unwrap().push(PortalCall::Scroll(axis, steps));
    }
}

#[tokio::test]
async fn screencast_portal_scopes_pointer_but_not_keyboard_to_a_stream() {
    use std::io::BufRead;

    let calls = Arc::new(Mutex::new(Vec::new()));
    let mut daemon = match Command::new("dbus-daemon")
        .args(["--session", "--nofork", "--print-address=1"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(daemon) => daemon,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            eprintln!("skipped: dbus-daemon isn't installed");
            return;
        }
        Err(error) => panic!("can't start dbus-daemon: {error}"),
    };
    let mut address = String::new();
    std::io::BufReader::new(daemon.stdout.take().unwrap()).read_line(&mut address).unwrap();
    let address = address.trim().to_owned();
    struct PrivateBus(std::process::Child);
    impl Drop for PrivateBus {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
    let _private_bus = PrivateBus(daemon);

    let _server = zbus::connection::Builder::address(address.as_str())
        .name("org.freedesktop.portal.Desktop")
        .serve_at("/org/freedesktop/portal/desktop", MockRemoteDesktop(calls.clone()))
        .build()
        .await
        .unwrap();

    let calls_from_client = calls.clone();
    let client_address = address;
    tokio::task::spawn_blocking(move || {
        let builder = zbus::connection::Builder::address(client_address.as_str());
        let conn = crate::platform::dbus::Connection::open(builder).unwrap();
        let session_path = zbus::OwnedObjectPath::try_from("/org/freedesktop/portal/session/test").unwrap();
        let portal = |stream| RemoteDesktopPortal::for_screencast(conn.clone(), session_path.clone(), stream);

        let keyboard = portal(None);
        assert!(keyboard.keycode(28, true));
        assert!(keyboard.keysym(0xff0d, true));
        let touch = |action, x| MirrorInput::Touch { action, x, y: 0.5, pointer: 0 };
        keyboard.screencast_pointer(touch(TouchAction::Down, 0.5), || true);

        let first = portal(Some((41, (101, 201))));
        first.screencast_pointer(touch(TouchAction::Down, 0.5), || false);
        first.screencast_pointer(touch(TouchAction::Down, 0.5), || true);
        assert!(first.reset_screencast_pointer(false)); // Turning off remote input releases the press.
        first.screencast_pointer(touch(TouchAction::Up, 0.5), || true);
        first.screencast_pointer(touch(TouchAction::Down, 0.5), || true);
        assert!(first.reset_screencast_pointer(true));
        first.screencast_pointer(touch(TouchAction::Down, 0.5), || true);

        let second = portal(Some((42, (201, 401))));
        second.screencast_pointer(touch(TouchAction::Up, 0.5), || true);
        second.screencast_pointer(touch(TouchAction::Down, 0.0), || true);
        second.screencast_pointer(touch(TouchAction::Down, 0.5), || true);
        second.screencast_pointer(touch(TouchAction::Up, 0.0), || true);
        let scroll = |x| MirrorInput::Scroll { x, y: 0.5, dx: 0.0, dy: 1.0, page: false };
        second.screencast_pointer(scroll(0.0), || true);
        second.screencast_pointer(scroll(0.5), || true);

        use PortalCall::*;
        let left = i32::from(BTN_LEFT);
        assert_eq!(
            *calls_from_client.lock().unwrap(),
            [
                Key("keycode", 28, 1),
                Key("keysym", 0xff0d, 1),
                Motion(41, 50.0, 100.0),
                Button(left, 1),
                Button(left, 0),
                Motion(41, 50.0, 100.0),
                Button(left, 1),
                Button(left, 0),
                Motion(42, 0.0, 200.0),
                Motion(42, 100.0, 200.0),
                Button(left, 1),
                Motion(42, 0.0, 200.0),
                Button(left, 0),
                Motion(42, 0.0, 200.0),
                Motion(42, 100.0, 200.0),
                Scroll(0, 1),
            ]
        );
    })
    .await
    .unwrap();
}

/// A portal that notes in a file that it was asked for a session. It says no, or
/// nothing at all, as while the desktop's question is open.
struct RefusingPortal {
    asked: std::path::PathBuf,
    answers: bool,
}

#[zbus::interface(name = "org.freedesktop.portal.RemoteDesktop")]
impl RefusingPortal {
    async fn create_session(
        &self,
        _options: HashMap<String, zbus::OwnedVariant>,
    ) -> zbus::fdo::Result<zbus::OwnedObjectPath> {
        std::fs::write(&self.asked, "").unwrap();
        if !self.answers {
            std::future::pending::<()>().await;
        }
        Err(zbus::fdo::Error::Failed("no session in this test".into()))
    }
}

/// `ydotool` for [`a_wayland_desktop_without_control`]: it notes what it's asked, and moves the
/// pointer only while there's a file `moves` beside it.
const FAKE_YDOTOOL: &str = r#"#!/bin/sh
echo "$*" >> "${0%/*}/log"
[ "$1" != mousemove ] || [ -e "${0%/*}/moves" ]
"#;

#[test]
fn on_wayland_a_press_lands_only_where_the_pointer_was_put() {
    run_on_wayland("a_wayland_desktop_without_control", true);
}

#[test]
fn an_open_question_of_the_desktops_holds_nothing_up() {
    run_on_wayland("a_wayland_desktop_that_asks", false);
}

/// Runs the ignored test `name` on a Wayland desktop whose portal `answers`, or doesn't. The
/// environment decides which way input goes, so it runs in a process of its own.
fn run_on_wayland(name: &str, answers: bool) {
    use std::os::unix::fs::PermissionsExt;

    if uinput_writable() {
        eprintln!("skipped: the virtual mouse would take the presses");
        return;
    }
    let Some(bus) = super::super::test_bus::TestBus::start() else { return };
    let dir = tempfile::tempdir().unwrap();
    let _portal = bus.open(|b| {
        b.name("org.freedesktop.portal.Desktop").serve_at(
            "/org/freedesktop/portal/desktop",
            RefusingPortal { asked: dir.path().join("asked"), answers },
        )
    });
    let ydotool = dir.path().join("ydotool");
    std::fs::write(&ydotool, FAKE_YDOTOOL).unwrap();
    std::fs::set_permissions(&ydotool, std::fs::Permissions::from_mode(0o755)).unwrap();
    // No X server answers there: what XTest would get goes to `xdotool`.
    std::os::unix::fs::symlink(&ydotool, dir.path().join("xdotool")).unwrap();

    let (_, module) = module_path!().split_once("::").unwrap();
    let ran = Command::new(std::env::current_exe().unwrap())
        .args(["--ignored", "--exact", "--nocapture"])
        .arg(format!("{module}::{name}"))
        .env("NECTARLINK_TEST_WAYLAND", dir.path())
        .env("WAYLAND_DISPLAY", "wayland-test")
        .env("XDG_CURRENT_DESKTOP", "sway")
        .env("PATH", dir.path())
        .env("YDOTOOL_SOCKET", dir.path().join("socket"))
        .env("DBUS_SESSION_BUS_ADDRESS", &bus.address)
        .env("DISPLAY", ":77")
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&ran.stdout);
    assert!(ran.status.success(), "{said}{}", String::from_utf8_lossy(&ran.stderr));
    assert!(said.contains("1 passed"), "{said}");
}

#[test]
#[ignore = "on_wayland_a_press_lands_only_where_the_pointer_was_put runs it"]
fn a_wayland_desktop_without_control() {
    let Some(dir) = std::env::var_os("NECTARLINK_TEST_WAYLAND").map(std::path::PathBuf::from) else {
        return;
    };
    // What `ydotool` was told since the last look, but for the moves.
    let done = || -> Vec<String> {
        let log = std::fs::read_to_string(dir.join("log")).unwrap_or_default();
        let _ = std::fs::remove_file(dir.join("log"));
        log.lines().filter(|line| !line.starts_with("mousemove --absolute")).map(str::to_owned).collect()
    };
    let (press, release) = ("click 0x40", "click 0x80");
    let moves = dir.join("moves");

    // The screen is shared without control, and nothing else moves the pointer.
    with_screencast_input(None, || {
        assert!(!mirror_touch(TouchAction::Down, 0.5, 0.5));
        assert!(!mirror_touch(TouchAction::Move, 0.6, 0.5));
        assert_eq!(done(), [""; 0], "a tap that has nowhere to go");
        assert!(mirror_touch(TouchAction::Up, 0.6, 0.5));
        assert_eq!(done(), [release]);

        let peer = nectarlink_core::DeviceId([7; 32]);
        let mouse = |held| crate::remote::handle_mirror_mouse(peer, held, || move_absolute(0.5, 0.5));
        assert!(!mouse(1));
        assert_eq!(done(), [""; 0], "another PC's mouse");
        // Held on until the pointer can be moved: that's not where it was pressed.
        std::fs::write(&moves, "").unwrap();
        assert!(mouse(1));
        assert_eq!(done(), [""; 0]);
        assert!(mouse(0));
        assert!(mouse(1));
        assert_eq!(done(), [release, press]);
        std::fs::remove_file(&moves).unwrap();
        assert!(!mouse(0));
        assert_eq!(done(), [release], "what went down is let go");

        std::fs::write(&moves, "").unwrap();
        assert!(mirror_touch(TouchAction::Down, 0.5, 0.5));
        assert_eq!(done(), [press]);
        std::fs::remove_file(&moves).unwrap();
        assert!(mirror_touch(TouchAction::Up, 0.5, 0.5));
        assert_eq!(done(), [release]);
    });

    // Another PC's mouse isn't let in, and no session is asked for to place it.
    assert!(pointer_screens().is_empty());
    put_pointer_at(300, 200);
    assert_eq!(done(), [""; 0], "X11 input that stays in X11 programs");
    let asked = dir.join("asked");
    assert!(!asked.exists(), "a session without a screen can't place the pointer");
    // A touchpad's moves need no place: the same portal is asked for those.
    move_relative(5.0, 5.0);
    assert!(asked.exists());
    done();
    // With ydotool's daemon there, it's placed.
    std::fs::write(dir.join("socket"), "").unwrap();
    assert_eq!(pointer_screens().len(), 1);
    std::fs::remove_file(dir.join("socket")).unwrap();
    assert!(pointer_screens().is_empty());
}

#[test]
#[ignore = "an_open_question_of_the_desktops_holds_nothing_up runs it"]
fn a_wayland_desktop_that_asks() {
    use std::time::{Duration, Instant};

    let Some(dir) = std::env::var_os("NECTARLINK_TEST_WAYLAND").map(std::path::PathBuf::from) else {
        return;
    };
    let started = Instant::now();
    move_relative(5.0, 5.0);
    assert!(dir.join("asked").exists());
    assert!(started.elapsed() < Duration::from_secs(20), "it waited for the answer");
    // What comes while the question is open doesn't wait at all.
    let started = Instant::now();
    move_relative(5.0, 5.0);
    mouse_button(MouseButton::Left, ButtonAction::Click);
    assert!(held_key("ctrl").is_none());
    assert!(started.elapsed() < Duration::from_secs(1), "it waited behind the question");
    assert!(!dir.join("log").exists(), "nothing goes another way, which would ask again");
}

#[test]
fn resolves_named_keys_and_shortcuts() {
    for key in ["win", "meta"] {
        let (sym, mods) = resolve_key(key).unwrap();
        assert_eq!(sym, "Super_L");
        assert!(mods.is_empty());
        assert_eq!(evdev_key_for_sym(&sym), Some(125));
    }
    assert_eq!(resolve_key("enter"), Some(("Return".to_owned(), &[][..])));
    assert_eq!(resolve_key("up"), Some(("Up".to_owned(), &[][..])));
    assert_eq!(resolve_key("copy"), Some(("c".to_owned(), &[KeyMod::Ctrl][..])));
    assert_eq!(resolve_key("paste"), Some(("v".to_owned(), &[KeyMod::Ctrl][..])));
    assert_eq!(resolve_key("task_view"), Some(("Tab".to_owned(), &[KeyMod::Win][..])));
    assert_eq!(resolve_key("a"), Some(("a".to_owned(), &[][..])));
    assert_eq!(resolve_key("A"), Some(("a".to_owned(), &[][..])));
    assert_eq!(resolve_key("5"), Some(("5".to_owned(), &[][..])));
    assert_eq!(resolve_key("f5"), Some(("F5".to_owned(), &[][..])));
    assert_eq!(resolve_key("play_pause"), Some(("XF86AudioPlay".to_owned(), &[][..])));
    assert_eq!(resolve_key("volume_up"), Some(("XF86AudioRaiseVolume".to_owned(), &[][..])));
    assert_eq!(resolve_key("print"), Some(("Print".to_owned(), &[][..])));
    assert!(resolve_key("unknown_key").is_none());
}

#[test]
fn maps_evdev_keys_and_unicode_keysyms() {
    assert_eq!(evdev_key_for_sym("Return"), Some(28));
    assert_eq!(evdev_key_for_sym("Escape"), Some(1));
    assert_eq!(evdev_key_for_sym("F5"), Some(63));
    assert_eq!(evdev_key_for_sym("XF86AudioPlay"), Some(164));
    assert_eq!(evdev_key_for_mod(KeyMod::Win), 125);

    assert_eq!(char_to_x11_keysym('a'), 0x61);
    assert_eq!(char_to_x11_keysym('\n'), 0xff0d);
    assert_eq!(char_to_x11_keysym('é'), 0x00e9);
    assert_eq!(char_to_x11_keysym('€'), 0x0100_20ac);
}

#[test]
fn formats_xdotool_combos_with_preset_and_explicit_modifiers() {
    assert_eq!(format_xdotool_combo("copy", &[]), Some("ctrl+c".to_owned()));
    assert_eq!(format_xdotool_combo("k", &[KeyMod::Ctrl, KeyMod::Shift]), Some("ctrl+shift+k".to_owned()));
    assert_eq!(format_xdotool_combo("tab", &[KeyMod::Alt]), Some("alt+Tab".to_owned()));
    assert_eq!(format_xdotool_combo("d", &[KeyMod::Win]), Some("super+d".to_owned()));
    assert_eq!(format_xdotool_combo("f5", &[]), Some("F5".to_owned()));
}

#[test]
fn accumulates_subpixel_move_and_scroll_remainders() {
    let mut s = InputState::default();
    assert_eq!(s.accumulate_move(0.4, -0.4), (0, 0));
    assert_eq!(s.accumulate_move(0.4, -0.4), (1, -1));
    assert_eq!(s.accumulate_move(0.4, -0.4), (0, 0));

    assert_eq!(s.accumulate_scroll(0.3, 0.3), (0, 0));
    assert_eq!(s.accumulate_scroll(0.3, 0.3), (1, 1));
}

#[test]
fn tracks_held_mouse_buttons_and_resets_remainders_without_dropping_them() {
    let mut s = InputState::default();
    s.record_button(MouseButton::Left, ButtonAction::Down);
    s.record_button(MouseButton::Right, ButtonAction::Click);
    assert!(s.held_left);
    assert!(!s.held_right);

    assert_eq!(s.accumulate_move(0.4, -0.4), (0, 0));
    assert_eq!(s.accumulate_scroll(0.3, 0.3), (0, 0));
    s.reset_remainders();
    // The next device starts from whole pixels and notches.
    assert_eq!(s.accumulate_move(0.4, -0.4), (0, 0));
    assert_eq!(s.accumulate_scroll(0.3, 0.3), (0, 0));
    // A button another device holds stays held.
    assert!(s.held_left);
}

#[test]
fn maps_normalized_coordinates() {
    assert_eq!(normalized_to_pixels(0.0, 0.0, 1920, 1080), (0, 0));
    assert_eq!(normalized_to_pixels(1.0, 1.0, 1920, 1080), (1919, 1079));
    assert_eq!(normalized_to_pixels(0.5, 0.5, 1921, 1081), (960, 540));
}

#[test]
fn taps_in_gamescope_go_to_the_virtual_mouse_first() {
    use TouchPath::*;
    // Other desktops keep their order.
    assert_eq!(touch_paths(false, false), [XTest, Xdotool, MoveThenPress]);
    assert_eq!(touch_paths(false, true), [MoveThenPress]);
    // Gamescope tries the mouse first, then XTest, which its Xwayland hands on.
    assert_eq!(touch_paths(true, false), [UinputMouse, XTest, Xdotool, MoveThenPress]);
    assert_eq!(touch_paths(true, true), [UinputMouse, XTest, Xdotool, MoveThenPress]);
}

#[test]
fn the_mouse_goes_to_a_point_from_where_it_is_or_from_the_corner() {
    assert_eq!(moves_to((640, 360), Some((600, 400))), [(40, -40)]);
    assert!(moves_to((640, 360), Some((640, 360))).is_empty());
    // It could be anywhere: past the corner first, where Gamescope stops it at 0,0.
    let moves = moves_to((640, 360), None);
    assert_eq!(moves.last(), Some(&(640, 360)));
    assert!(moves[0].0 < -16_384 && moves[0].1 < -16_384);
}

/// Taps in a real Gamescope session, as the phone sends them. Needs to run in
/// one, with a window open, write access to `/dev/uinput` and `$DISPLAY`:
/// `cargo test -p nectarlink-desktop taps_land_in_gamescope -- --ignored --nocapture`.
#[test]
#[ignore = "needs a Gamescope session with a window"]
fn taps_land_in_gamescope() {
    use std::time::Duration;
    assert!(gamescope_session(), "not Gamescope's session");
    prepare_gamescope_input();
    let settle = |ms| std::thread::sleep(Duration::from_millis(ms));
    let here = || super::super::gamescope_pointer::pointer().expect("Gamescope's pointer");
    let (_, (w, h)) = here();
    let at = |x: f32, y: f32| normalized_to_pixels(x, y, w as i32, h as i32);
    settle(1000);
    for (x, y) in [(0.25, 0.25), (0.75, 0.6), (0.1, 0.9)] {
        mirror_touch(TouchAction::Down, x, y);
        mirror_touch(TouchAction::Up, x, y);
        settle(300);
        assert_eq!(here().0, at(x, y), "a tap at {x}, {y}");
        println!("tap {x},{y} -> {:?}", here().0);
    }
    // The touchpad moves it; the next tap still lands.
    move_relative(37.0, -21.0);
    settle(300);
    assert_eq!(here().0, (at(0.1, 0.9).0 + 37, at(0.1, 0.9).1 - 21), "the touchpad");
    // Gamescope hides the pointer, and says it's in the corner.
    settle(4500);
    println!("after a pause X has it at {:?}", here());
    mirror_touch(TouchAction::Down, 0.5, 0.5);
    settle(600);
    // Held still, then dragged: no way round by the corner.
    mirror_touch(TouchAction::Move, 0.55, 0.5);
    mirror_touch(TouchAction::Move, 0.6, 0.5);
    mirror_touch(TouchAction::Up, 0.6, 0.5);
    settle(300);
    assert_eq!(here().0, at(0.6, 0.5), "a drag");
}

#[test]
fn open_xtest_display_closes_connection_when_extension_query_fails() {
    let mut dummy = 0u8;
    let fake_dpy = (&raw mut dummy).cast::<c_void>();
    let mut closed: Vec<*mut c_void> = Vec::new();

    assert!(open_xtest_display(std::ptr::null_mut, |_| 1, |d| closed.push(d)).is_none());
    assert!(closed.is_empty());

    assert!(open_xtest_display(|| fake_dpy, |_| 0, |d| closed.push(d)).is_none());
    assert_eq!(closed, vec![fake_dpy]);

    let opened = open_xtest_display(|| fake_dpy, |_| 1, |d| closed.push(d));
    assert!(opened.is_some());
    assert_eq!(closed.len(), 1);
}

#[test]
fn another_pcs_keys_have_the_same_place_here() {
    // Q, Space, the key beside a European left Shift, Caps Lock: as the scan codes.
    for at in [0x10, 0x39, 0x56, 0x3A, 0x2A] {
        assert_eq!(evdev_key_at(at), Some(at));
    }
    assert_eq!(evdev_key_at(0xE035), Some(98));
    assert_eq!(evdev_key_at(key_positions::RIGHT_ALT), Some(super::super::keymap::KEY_RIGHTALT));
    assert_eq!(evdev_key_at(0xF2), evdev_key_at(0x72));
    // Every key another PC can press is one here, and one the uinput keyboard has.
    for at in (0..=0xFF).chain(key_positions::EXTENDED..=key_positions::EXTENDED | 0xFF) {
        let code = evdev_key_at(at);
        if key_positions::is_valid(at) {
            assert!(code.is_some_and(|c| (1..=248).contains(&c)), "{at:#x}: {code:?}");
        }
    }
}

#[test]
fn the_light_of_any_keyboard_says_whether_caps_lock_is_on() {
    let dir = tempfile::tempdir().unwrap();
    let led = |name: &str, brightness: &str| {
        let led = dir.path().join(name);
        std::fs::create_dir_all(&led).unwrap();
        std::fs::write(led.join("brightness"), brightness).unwrap();
    };
    assert_eq!(lit(dir.path(), "capslock"), None, "no keyboard with lights");
    led("input3::numlock", "1\n");
    led("mmc0::", "255\n");
    assert_eq!(lit(dir.path(), "capslock"), None);
    led("input3::capslock", "0\n");
    assert_eq!(lit(dir.path(), "capslock"), Some(false));
    led("input12::capslock", "1\n");
    assert_eq!(lit(dir.path(), "capslock"), Some(true));
    assert_eq!(lit(&dir.path().join("none"), "capslock"), None);
}

#[test]
fn each_desktop_has_its_own_keys_for_a_gesture() {
    use nectarlink_core::TouchGesture as G;
    let pressed = |desktop: &str, gesture| {
        let Chord { mods, name, .. } = KeysOf::of(desktop).gesture(gesture).expect("a chord");
        (mods.to_vec(), name)
    };
    // GNOME 46 to 49 and KDE Plasma 6, as they come.
    for (desktop, gesture, mods, name) in [
        ("ubuntu:GNOME", G::Search, vec![], "win"),
        ("ubuntu:GNOME", G::Notifications, vec![KeyMod::Win], "v"),
        ("GNOME", G::DesktopNext, vec![KeyMod::Ctrl, KeyMod::Alt], "right"),
        ("GNOME", G::TaskView, vec![], "win"),
        ("KDE", G::Search, vec![], "win"),
        ("KDE", G::Notifications, vec![KeyMod::Win], "n"),
        ("KDE", G::DesktopPrevious, vec![KeyMod::Win, KeyMod::Ctrl], "left"),
        ("KDE", G::TaskView, vec![KeyMod::Win], "w"),
    ] {
        assert_eq!(pressed(desktop, gesture), (mods, name), "{desktop} {gesture:?}");
        // `wtype` gets it by this name.
        assert!(resolve_key(name).is_some(), "{name}");
    }
    assert_eq!(KeysOf::of("Budgie:GNOME"), KeysOf::Other);
    assert!(KeysOf::of("GNOME").task_view().is_some() && KeysOf::of("KDE").task_view().is_some());
    for desktop in ["Hyprland", "sway", "niri", "X-Cinnamon", ""] {
        assert_eq!(KeysOf::of(desktop).task_view(), None, "{desktop}: Super+Tab, as before");
    }
}
