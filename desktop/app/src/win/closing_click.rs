// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Real clicks on the X of a window with Windows' own title bar, like a
//! mirror's, with the app's own kind of window (`cpp/native_window.cpp`) and
//! its X right underneath (#1653). For a desktop nobody uses meanwhile: it
//! moves the mouse. Alone, since Qt runs once in a process:
//!
//! `cargo test -p nectarlink-desktop -- --ignored --exact --nocapture
//! platform::closing_click::one_click_closes_one_window`
//!
//! Nothing here asks `GetAsyncKeyState`: it forgets that the button was
//! pressed once it has answered, which is part of what is tested.

#![allow(unsafe_code)]

use std::{
    thread::sleep,
    time::{Duration, Instant},
};

use cxx_qt_lib::{QGuiApplication, QQmlApplicationEngine, QString, QUrl};
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, POINT, RECT, WPARAM},
        Graphics::Gdi::ClientToScreen,
        System::Threading::GetCurrentThreadId,
        UI::{
            HiDpi::GetDpiForWindow,
            Input::KeyboardAndMouse::{
                INPUT, INPUT_0, INPUT_MOUSE, MOUSE_EVENT_FLAGS, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP,
                MOUSEEVENTF_MOVE, MOUSEINPUT, SendInput,
            },
            WindowsAndMessaging::{
                FindWindowW, GA_ROOT, GetAncestor, GetClientRect, GetWindowRect, GetWindowTextW, HTBOTTOM,
                HTCAPTION, HTCLIENT, HTCLOSE, HTRIGHT, HTTOP, HWND_TOPMOST, IsWindowVisible,
                PostThreadMessageW, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SendMessageW, SetCursorPos,
                SetWindowPos, WM_NCHITTEST, WM_QUIT, WindowFromPoint,
            },
        },
    },
    core::{HSTRING, PCWSTR},
};

use crate::bridge::native::ffi;

const CLICKS: u32 = 90;
/// How long the button is held, in turn.
const HOLDS_MS: [u64; 7] = [20, 60, 120, 200, 350, 480, 600];
const UPPER: &str = "nl-click-upper";
/// The lower window's title before anything was clicked: how often it was asked
/// to close, its X tapped, and one of its other two buttons tapped.
const LOWER: &str = "nl-click-lower 0 0 0";

/// The lower window is built as `MainWindow.qml` and `CaptionButtons.qml` are,
/// the upper one opened and destroyed as `App.qml` does a `MirrorWindow`.
const WINDOWS: &str = r##"
import QtQuick
import app.nectarlink

QtObject {
    id: app
    property int closes: 0
    property int taps: 0
    property int others: 0
    property var upper: null

    readonly property NativeWindow lower: NativeWindow {
        id: lower
        x: 120; y: 100; width: 640; height: 320
        visible: true
        color: "#204060"
        backdrop: false
        captionHeight: 68
        closeGuard: true
        title: systemBackdropSupported ? ["nl-click-lower", app.closes, app.taps, app.others].join(" ")
                                       : "nl-click-lower unsupported"
        onCloseBlocked: app.closes++

        Item {
            id: closeButton
            anchors.right: parent.right
            width: 46; height: 68
            TapHandler { onTapped: { app.taps++; lower.close() } }
            Component.onCompleted: lower.addCaptionHole(closeButton)
        }
        Item {
            id: barButton
            x: 20; y: 12; width: 60; height: 44
            TapHandler { onTapped: app.others++ }
            Component.onCompleted: lower.addCaptionHole(barButton)
        }
        Item {
            x: 20; y: 200; width: 60; height: 60
            TapHandler { onTapped: app.others++ }
        }
    }
    readonly property Component upperWindow: Component {
        Window {
            x: 120; y: 480; width: 360; height: 200
            visible: true
            color: "black"
            title: "nl-click-upper"
            flags: Qt.Window | Qt.WindowTitleHint | Qt.WindowSystemMenuHint
                | Qt.WindowMinMaxButtonsHint | Qt.WindowCloseButtonHint
            onClosing: {
                app.upper = null
                reopen.restart()
                destroy()
            }
        }
    }
    readonly property Timer reopen: Timer {
        id: reopen
        interval: 1000
        onTriggered: app.upper = app.upperWindow.createObject(app)
    }
    Component.onCompleted: app.upper = app.upperWindow.createObject(app)
}
"##;

/// Points of the lower window's client area, at 100%.
const BAR_BUTTON: (i32, i32) = (50, 34);
const PAGE_BUTTON: (i32, i32) = (50, 230);
const BAR: (i32, i32) = (300, 34);

#[derive(Debug, Clone, Copy, PartialEq)]
struct Counts {
    closes: u32,
    taps: u32,
    others: u32,
}

#[test]
#[ignore = "moves the mouse and clicks; needs a desktop nobody uses, on Windows 11 22H2 or later"]
fn one_click_closes_one_window() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("Windows.qml");
    std::fs::write(&file, WINDOWS).unwrap();

    ffi::prepare_qt_for_ui_check();
    let mut app = QGuiApplication::new();
    ffi::keep_running_without_windows();
    ffi::watch_app_quit();
    ffi::guard_closing_clicks();
    let mut engine = QQmlApplicationEngine::new();
    engine
        .as_mut()
        .expect("a QML engine")
        .load(&QUrl::from_local_file(&QString::from(file.to_str().expect("a plain temp folder"))));

    // SAFETY: a plain query.
    let qt_thread = unsafe { GetCurrentThreadId() };
    let hand = std::thread::spawn(move || {
        let _quit = QuitAtEnd(qt_thread);
        click_through_them();
    });
    app.as_mut().expect("a Qt application").exec();
    drop(engine);
    drop(app);
    if let Err(panic) = hand.join() {
        std::panic::resume_unwind(panic);
    }
}

/// Ends Qt's event loop, also when the clicking thread panics.
struct QuitAtEnd(u32);

impl Drop for QuitAtEnd {
    fn drop(&mut self) {
        // SAFETY: a plain message to a thread of this process.
        let _ = unsafe { PostThreadMessageW(self.0, WM_QUIT, WPARAM(0), LPARAM(0)) };
    }
}

fn click_through_them() {
    let lower = wait_for_window(LOWER);
    // SAFETY: a plain call on a window of this process.
    unsafe {
        SetWindowPos(lower, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE)
            .unwrap();
    }

    // The upper one's X, closed at every speed. Nothing may reach the lower one.
    let mut reached = Vec::new();
    for (round, hold) in (0..CLICKS).zip(HOLDS_MS.into_iter().cycle()) {
        // The lower one's X, then the button in its bar, then the one in its page.
        let (what, target) = match round % 3 {
            0 => ("its X", close_button(lower)),
            1 => ("bar button", point(lower, BAR_BUTTON)),
            _ => ("page button", point(lower, PAGE_BUTTON)),
        };
        // In the second half the lower one was the last one used, as an app's
        // main window mostly was.
        let used = round >= CLICKS / 2;
        if used {
            click(point(lower, PAGE_BUTTON), 30);
            sleep(Duration::from_millis(300));
        }
        let before = counts(lower);
        close_the_upper(lower, target, hold);
        jitter(400);
        let now = counts(lower);
        if now != before {
            println!("click {round} over {what}, held {hold} ms, used {used}: {before:?} -> {now:?}");
            reached.push(round);
        }
    }
    println!("{} of {CLICKS} clicks reached the window underneath: {reached:?}", reached.len());

    // A click of its own right after, elsewhere in the lower one, counts once.
    let mut lost_or_doubled = Vec::new();
    for round in 0..10 {
        let before = counts(lower);
        close_the_upper(lower, close_button(lower), 40);
        click(point(lower, if round % 2 == 0 { BAR_BUTTON } else { PAGE_BUTTON }), 30);
        sleep(Duration::from_millis(300));
        let now = counts(lower);
        if now != (Counts { others: before.others + 1, ..before }) {
            println!("quick click {round}: {before:?} -> {now:?}");
            lost_or_doubled.push(round);
        }
    }
    println!("quick clicks that didn't count exactly once: {lost_or_doubled:?}");

    assert!(reached.is_empty(), "{} of {CLICKS} clicks reached the window underneath", reached.len());
    assert!(lost_or_doubled.is_empty(), "quick clicks lost or doubled: {lost_or_doubled:?}");
    the_lower_works_by_itself(lower);
}

fn the_lower_works_by_itself(lower: HWND) {
    // Open again, further down: it stays out of the way.
    wait_for_window(UPPER);
    let close = close_button(lower);
    let mut client = RECT::default();
    // SAFETY: writes one RECT.
    unsafe { GetClientRect(lower, &mut client).unwrap() };
    let edge = |x: i32, y: i32| on_screen(lower, x, y);
    let middle = client.bottom / 2;
    assert_eq!(hit(lower, close), HTCLIENT, "the X is QML's");
    assert_eq!(hit(lower, point(lower, PAGE_BUTTON)), HTCLIENT);
    assert_eq!(hit(lower, point(lower, BAR)), HTCAPTION, "the bar drags");
    assert_eq!(hit(lower, edge(client.right / 2, 1)), HTTOP);
    assert_eq!(hit(lower, edge(client.right - 2, middle)), HTRIGHT);
    assert_eq!(hit(lower, edge(client.right / 2, client.bottom - 2)), HTBOTTOM);

    let before = counts(lower);
    click(close, 80);
    sleep(Duration::from_millis(400));
    let closed = Counts { closes: before.closes + 1, taps: before.taps + 1, ..before };
    assert_eq!(counts(lower), closed, "its own X closes it, once");

    let page = point(lower, PAGE_BUTTON);
    click(page, 30);
    sleep(Duration::from_millis(60));
    click(page, 30);
    sleep(Duration::from_millis(300));
    assert_eq!(counts(lower), Counts { others: closed.others + 2, ..closed }, "a double click is two");

    let was = rect(lower);
    let bar = point(lower, BAR);
    move_to(bar);
    mouse(MOUSEEVENTF_LEFTDOWN, 0);
    for step in 1..=15 {
        sleep(Duration::from_millis(30));
        move_to(POINT { x: bar.x + step * 4, y: bar.y + step * 2 });
    }
    sleep(Duration::from_millis(100));
    mouse(MOUSEEVENTF_LEFTUP, 0);
    sleep(Duration::from_millis(300));
    let is = rect(lower);
    assert!(is.left - was.left > 20 && is.top - was.top > 10, "dragged from {was:?} to {is:?}");
}

/// Puts the upper window's X right over the lower one's and clicks it. Returns
/// once the upper one is gone.
fn close_the_upper(lower: HWND, target: POINT, hold_ms: u64) {
    let upper = wait_for_window(UPPER);
    // Until it has drawn itself.
    sleep(Duration::from_millis(200));
    let from = title_bar_x(upper);
    let at = rect(upper);
    // SAFETY: a plain call on a window of this process.
    unsafe {
        SetWindowPos(
            upper,
            Some(HWND_TOPMOST),
            at.left + target.x - from.x,
            at.top + target.y - from.y,
            0,
            0,
            SWP_NOSIZE | SWP_NOACTIVATE,
        )
        .unwrap();
    }
    move_to(target);
    sleep(Duration::from_millis(60));
    assert!(window_at(target) == upper, "another window is over the upper one's X");
    assert_eq!(hit(upper, target), HTCLOSE);
    mouse(MOUSEEVENTF_LEFTDOWN, 0);
    jitter(hold_ms);
    // SAFETY: a plain query.
    assert!(unsafe { IsWindowVisible(upper) }.as_bool(), "it closed before the button was let go");
    mouse(MOUSEEVENTF_LEFTUP, 0);
    let until = Instant::now() + Duration::from_secs(5);
    // SAFETY: a plain query; a handle that's gone isn't visible.
    while unsafe { IsWindowVisible(upper) }.as_bool() {
        assert!(Instant::now() < until, "the X didn't close the upper window");
        jitter(8);
    }
    assert!(window_at(target) == lower, "another window is over the lower one's X");
}

/// A hand never keeps the mouse quite still: a pixel there and back, for about
/// this long.
fn jitter(ms: u64) {
    let until = Instant::now() + Duration::from_millis(ms);
    while Instant::now() < until {
        for by in [1, -1] {
            mouse(MOUSEEVENTF_MOVE, by);
            sleep(Duration::from_millis(4));
        }
    }
}

fn wait_for_window(title: &str) -> HWND {
    let name = HSTRING::from(title);
    let until = Instant::now() + Duration::from_secs(30);
    loop {
        // SAFETY: a title that outlives the call, and a plain query.
        unsafe {
            if let Ok(window) = FindWindowW(PCWSTR::null(), &name)
                && IsWindowVisible(window).as_bool()
            {
                return window;
            }
        }
        assert!(Instant::now() < until, "no window \"{title}\" (this needs Windows 11 22H2 or later)");
        sleep(Duration::from_millis(20));
    }
}

fn counts(lower: HWND) -> Counts {
    let mut title = [0u16; 128];
    // SAFETY: writes at most the buffer it's given.
    let length = unsafe { GetWindowTextW(lower, &mut title) };
    let title = String::from_utf16_lossy(&title[..length as usize]);
    let numbers: Vec<u32> = title.split(' ').filter_map(|word| word.parse().ok()).collect();
    match numbers[..] {
        [closes, taps, others] => Counts { closes, taps, others },
        _ => panic!("the lower window's title is \"{title}\""),
    }
}

fn rect(window: HWND) -> RECT {
    let mut rect = RECT::default();
    // SAFETY: writes one RECT.
    unsafe { GetWindowRect(window, &mut rect).unwrap() };
    rect
}

fn scaled(window: HWND, length: i32) -> i32 {
    // SAFETY: a plain query.
    length * unsafe { GetDpiForWindow(window) } as i32 / 96
}

/// A point of the client area, in pixels, on the screen.
fn on_screen(window: HWND, x: i32, y: i32) -> POINT {
    let mut at = POINT { x, y };
    // SAFETY: changes one POINT.
    assert!(unsafe { ClientToScreen(window, &mut at) }.as_bool());
    at
}

/// A point of the client area at 100%, on the screen.
fn point(window: HWND, (x, y): (i32, i32)) -> POINT {
    on_screen(window, scaled(window, x), scaled(window, y))
}

/// The middle of the lower window's X, as high as Windows' own title bars are.
fn close_button(lower: HWND) -> POINT {
    let mut client = RECT::default();
    // SAFETY: writes one RECT.
    unsafe { GetClientRect(lower, &mut client).unwrap() };
    on_screen(lower, client.right - scaled(lower, 23), scaled(lower, 18))
}

/// The middle of the X in Windows' own title bar.
fn title_bar_x(window: HWND) -> POINT {
    let at = rect(window);
    let y = at.top + scaled(window, 16);
    let over: Vec<i32> = (at.left..at.right).filter(|&x| hit(window, POINT { x, y }) == HTCLOSE).collect();
    assert!(!over.is_empty(), "the upper window has no X");
    POINT { x: over[over.len() / 2], y }
}

/// What `window` says is at this point of the screen.
fn hit(window: HWND, at: POINT) -> u32 {
    let packed = ((at.y & 0xFFFF) << 16) | (at.x & 0xFFFF);
    // SAFETY: a message without pointers, to a window of this process.
    unsafe { SendMessageW(window, WM_NCHITTEST, None, Some(LPARAM(packed as isize))) }.0 as u32
}

fn window_at(at: POINT) -> HWND {
    // SAFETY: plain queries.
    unsafe { GetAncestor(WindowFromPoint(at), GA_ROOT) }
}

fn move_to(at: POINT) {
    // SAFETY: a plain call.
    unsafe { SetCursorPos(at.x, at.y).unwrap() };
}

fn click(at: POINT, hold_ms: u64) {
    move_to(at);
    mouse(MOUSEEVENTF_LEFTDOWN, 0);
    sleep(Duration::from_millis(hold_ms));
    mouse(MOUSEEVENTF_LEFTUP, 0);
}

/// What the mouse does, `dx` along when it moves.
fn mouse(flags: MOUSE_EVENT_FLAGS, dx: i32) {
    let input = INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 { mi: MOUSEINPUT { dx, dwFlags: flags, ..Default::default() } },
    };
    // SAFETY: one INPUT, of the size given.
    let sent = unsafe { SendInput(&[input], std::mem::size_of::<INPUT>() as i32) };
    assert_eq!(sent, 1, "Windows didn't take the input: is there a desktop?");
}
