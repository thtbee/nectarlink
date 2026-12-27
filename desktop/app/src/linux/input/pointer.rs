// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;
use crate::pointer_desk::Screen;

/// Moves the mouse cursor relatively by `(dx, dy)` pixels, keeping sub-pixel
/// fractions for the next move.
pub fn move_relative(dx: f32, dy: f32) {
    if !dx.is_finite() || !dy.is_finite() {
        return;
    }
    let (ix, iy) = {
        let mut s = STATE.lock().unwrap_or_else(|e| e.into_inner());
        s.accumulate_move(dx, dy)
    };
    if ix == 0 && iy == 0 {
        return;
    }
    if with_uinput(|u| u.move_relative(ix, iy)) {
        return;
    }
    if with_wayland_portal(|p| p.move_relative(f64::from(ix), f64::from(iy))) {
        return;
    }
    let sx = ix.to_string();
    let sy = iy.to_string();
    if has_wayland_display() && run_quiet("ydotool", &["mousemove", "-x", &sx, "-y", &sy]) {
        return;
    }
    if with_xtest(|api, dpy| unsafe {
        let _ = (api.fake_relative_motion)(dpy, ix, iy, 0);
    }) {
        return;
    }
    if !run_quiet("xdotool", &["mousemove_relative", "--", &sx, &sy]) {
        let _ = run_quiet("ydotool", &["mousemove", "-x", &sx, "-y", &sy]);
    }
}

/// Whether the cursor can be put anywhere on X11's one desktop. On Wayland
/// the Remote Desktop portal places it only on screens that are being shared,
/// and Gamescope shows one screen.
fn x11_desktop() -> bool {
    !has_wayland_display() && !gamescope_session()
}

/// The screens another PC's mouse moves over (D432, #1450), the main one
/// first: all of them on X11 in pixels of its desktop, else the main one.
pub fn pointer_screens() -> Vec<Screen> {
    if x11_desktop() {
        let screens = x11_screens();
        if !screens.is_empty() {
            return screens;
        }
    }
    let (w, h) = display_dimensions();
    vec![Screen::new(0, 0, w, h, 1.0)]
}

/// Puts the cursor on the pixel (`x`, `y`) of [`pointer_screens`] (D432).
pub fn put_pointer_at(x: i32, y: i32) {
    if !x11_desktop() {
        let (w, h) = display_dimensions();
        let along = |at: i32, size: i32| at as f32 / (size - 1).max(1) as f32;
        return move_absolute(along(x, w), along(y, h));
    }
    // SAFETY: `dpy` is the open display `with_xtest` holds.
    if with_xtest(|api, dpy| unsafe {
        let _ = (api.fake_motion)(dpy, -1, x, y, 0);
    }) {
        return;
    }
    let (sx, sy) = (x.to_string(), y.to_string());
    if !run_quiet("xdotool", &["mousemove", "--", &sx, &sy]) {
        let _ = run_quiet("ydotool", &["mousemove", "--absolute", "-x", &sx, "-y", &sy]);
    }
}

/// Moves the mouse cursor to normalized coordinates `(x, y)` on the primary
/// display (`0.0..=1.0`).
pub fn move_absolute(x: f32, y: f32) {
    if !x.is_finite() || !y.is_finite() {
        return;
    }
    let (w, h) = display_dimensions();
    let (px, py) = normalized_to_pixels(x, y, w, h);
    if gamescope_session() && with_uinput_pointer((w, h), |p| p.move_to(px, py)) {
        return;
    }
    if with_wayland_portal(|p| p.move_absolute(x, y, w, h)) {
        return;
    }
    let sx = px.to_string();
    let sy = py.to_string();
    if has_wayland_display() && run_quiet("ydotool", &["mousemove", "--absolute", "-x", &sx, "-y", &sy]) {
        return;
    }
    if with_xtest(|api, dpy| unsafe {
        let _ = (api.fake_motion)(dpy, -1, px, py, 0);
    }) {
        return;
    }
    if !run_quiet("xdotool", &["mousemove", "--", &sx, &sy]) {
        let _ = run_quiet("ydotool", &["mousemove", "--absolute", "-x", &sx, "-y", &sy]);
    }
}

/// Injects a normalized touch event (`0.0..=1.0`) from reverse PC mirroring as
/// absolute mouse movement + left button press/release.
pub fn mirror_touch(action: TouchAction, x: f32, y: f32) {
    if !x.is_finite() || !y.is_finite() {
        return;
    }
    let down = match action {
        TouchAction::Move => {
            move_absolute(x, y);
            return;
        }
        TouchAction::Down => true,
        TouchAction::Up => false,
    };
    if let Ok(mut s) = STATE.lock() {
        s.held_left = down;
    }
    let (w, h) = display_dimensions();
    let (px, py) = normalized_to_pixels(x, y, w, h);
    let sx = px.to_string();
    let sy = py.to_string();
    for path in touch_paths(gamescope_session(), has_wayland_display()) {
        let done = match path {
            TouchPath::UinputPointer => with_uinput_pointer((w, h), |p| p.press_at(px, py, BTN_LEFT, down)),
            TouchPath::XTest => with_xtest(|api, dpy| unsafe {
                let _ = (api.fake_motion)(dpy, -1, px, py, 0);
                let _ = (api.fake_button)(dpy, 1, c_int::from(down), 0);
            }),
            TouchPath::Xdotool => {
                let button = if down { "mousedown" } else { "mouseup" };
                run_quiet("xdotool", &["mousemove", "--", &sx, &sy, button, "1"])
            }
            TouchPath::MoveThenPress => {
                move_absolute(x, y);
                mouse_button(MouseButton::Left, if down { ButtonAction::Down } else { ButtonAction::Up });
                true
            }
        };
        if done {
            return;
        }
    }
}

fn x11_button_num(button: MouseButton) -> c_uint {
    match button {
        MouseButton::Left => 1,
        MouseButton::Middle => 2,
        MouseButton::Right => 3,
    }
}

fn xdotool_button_id(button: MouseButton) -> &'static str {
    match button {
        MouseButton::Left => "1",
        MouseButton::Middle => "2",
        MouseButton::Right => "3",
    }
}

/// Presses, releases or clicks a mouse button.
pub fn mouse_button(button: MouseButton, action: ButtonAction) {
    {
        let mut s = STATE.lock().unwrap_or_else(|e| e.into_inner());
        s.record_button(button, action);
    }
    let evdev_btn = evdev_button_code(button);
    if with_uinput(|u| match action {
        ButtonAction::Click => u.button(evdev_btn, true) && u.button(evdev_btn, false),
        ButtonAction::Down => u.button(evdev_btn, true),
        ButtonAction::Up => u.button(evdev_btn, false),
    }) {
        return;
    }
    if with_wayland_portal(|p| match action {
        ButtonAction::Click => p.button(i32::from(evdev_btn), true) && p.button(i32::from(evdev_btn), false),
        ButtonAction::Down => p.button(i32::from(evdev_btn), true),
        ButtonAction::Up => p.button(i32::from(evdev_btn), false),
    }) {
        return;
    }
    let ydo_code = match (button, action) {
        (MouseButton::Left, ButtonAction::Click) => "0xC0",
        (MouseButton::Left, ButtonAction::Down) => "0x40",
        (MouseButton::Left, ButtonAction::Up) => "0x80",
        (MouseButton::Right, ButtonAction::Click) => "0xC1",
        (MouseButton::Right, ButtonAction::Down) => "0x41",
        (MouseButton::Right, ButtonAction::Up) => "0x81",
        (MouseButton::Middle, ButtonAction::Click) => "0xC2",
        (MouseButton::Middle, ButtonAction::Down) => "0x42",
        (MouseButton::Middle, ButtonAction::Up) => "0x82",
    };
    if has_wayland_display() && run_quiet("ydotool", &["click", ydo_code]) {
        return;
    }
    let btn_num = x11_button_num(button);
    if with_xtest(|api, dpy| unsafe {
        match action {
            ButtonAction::Click => {
                let _ = (api.fake_button)(dpy, btn_num, 1, 0);
                let _ = (api.fake_button)(dpy, btn_num, 0, 0);
            }
            ButtonAction::Down => {
                let _ = (api.fake_button)(dpy, btn_num, 1, 0);
            }
            ButtonAction::Up => {
                let _ = (api.fake_button)(dpy, btn_num, 0, 0);
            }
        }
    }) {
        return;
    }
    let btn = xdotool_button_id(button);
    let subcmd = match action {
        ButtonAction::Click => "click",
        ButtonAction::Down => "mousedown",
        ButtonAction::Up => "mouseup",
    };
    if !run_quiet("xdotool", &[subcmd, btn]) {
        let _ = run_quiet("ydotool", &["click", ydo_code]);
    }
}

/// Releases a single held mouse button: releases Gamescope's `UINPUT_POINTER`
/// if active, never opens a Wayland portal consent prompt, and avoids XTest on
/// Wayland.
pub fn release_button(button: MouseButton) {
    {
        let mut s = STATE.lock().unwrap_or_else(|e| e.into_inner());
        match button {
            MouseButton::Left => s.held_left = false,
            MouseButton::Right => s.held_right = false,
            MouseButton::Middle => s.held_middle = false,
        }
    }
    release_buttons_os(
        button == MouseButton::Left,
        button == MouseButton::Right,
        button == MouseButton::Middle,
    );
}

/// Forgets the sub-pixel move and scroll of the device that drove the
/// pointer last, when another device takes over or it leaves.
pub fn reset_pointer_state() {
    STATE.lock().unwrap_or_else(|e| e.into_inner()).reset_remainders();
}

fn release_with_xtest(left: bool, right: bool, middle: bool) -> bool {
    // SAFETY: `dpy` is the open display `with_xtest` holds.
    with_xtest(|api, dpy| unsafe {
        for (down, button) in [(left, 1), (middle, 2), (right, 3)] {
            if down {
                let _ = (api.fake_button)(dpy, button, 0, 0);
            }
        }
    })
}

fn release_buttons_os(left: bool, right: bool, middle: bool) {
    if !left && !right && !middle {
        return;
    }
    // A tap in Gamescope's session presses the uinput pointer's button. The
    // kernel drops a release for a button that isn't down, so this is safe
    // whichever device pressed it, and the other backends still run.
    if let Some(pointer) = UINPUT_POINTER.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        let held = [(left, BTN_LEFT), (middle, BTN_MIDDLE), (right, BTN_RIGHT)];
        let mut events: Vec<_> =
            held.into_iter().filter(|&(down, _)| down).map(|(_, btn)| (EV_KEY, btn, 0)).collect();
        events.push((EV_SYN, SYN_REPORT, 0));
        let _ = pointer.write(&events);
    }
    // Nor does a tap from the phone's view of the screen go through uinput on X11: XTest
    // pressed it, and only XTest lets it go. The X server drops a release too for a button
    // its XTest pointer doesn't hold.
    let xtest_released = !has_wayland_display() && release_with_xtest(left, right, middle);
    if with_uinput(|u| {
        let mut ok = true;
        if left {
            ok &= u.button(BTN_LEFT, false);
        }
        if middle {
            ok &= u.button(BTN_MIDDLE, false);
        }
        if right {
            ok &= u.button(BTN_RIGHT, false);
        }
        ok
    }) {
        return;
    }
    if open_portal().is_some_and(|p| {
        super::non_tokio(|| {
            let mut ok = true;
            if left {
                ok &= p.button(i32::from(BTN_LEFT), false);
            }
            if middle {
                ok &= p.button(i32::from(BTN_MIDDLE), false);
            }
            if right {
                ok &= p.button(i32::from(BTN_RIGHT), false);
            }
            ok
        })
    }) {
        return;
    }
    if has_wayland_display() {
        let mut handled = true;
        if left {
            handled &= run_quiet("ydotool", &["click", "0x80"]);
        }
        if middle {
            handled &= run_quiet("ydotool", &["click", "0x82"]);
        }
        if right {
            handled &= run_quiet("ydotool", &["click", "0x81"]);
        }
        if handled {
            return;
        }
    }
    if xtest_released {
        return;
    }
    if left && !run_quiet("xdotool", &["mouseup", "1"]) {
        let _ = run_quiet("ydotool", &["click", "0x80"]);
    }
    if middle && !run_quiet("xdotool", &["mouseup", "2"]) {
        let _ = run_quiet("ydotool", &["click", "0x82"]);
    }
    if right && !run_quiet("xdotool", &["mouseup", "3"]) {
        let _ = run_quiet("ydotool", &["click", "0x81"]);
    }
}

/// Scrolls the mouse wheel smoothly (`dy > 0` scrolls down, `dx > 0` scrolls right).
pub fn scroll(dx: f32, dy: f32) {
    if !dx.is_finite() || !dy.is_finite() {
        return;
    }
    let (nx, ny) = {
        let mut s = STATE.lock().unwrap_or_else(|e| e.into_inner());
        s.accumulate_scroll(dx, dy)
    };
    if nx == 0 && ny == 0 {
        return;
    }
    if with_uinput(|u| u.scroll(nx, ny)) {
        return;
    }
    if with_wayland_portal(|p| p.scroll(nx, ny)) {
        return;
    }
    if has_wayland_display() {
        let mut ydo_ok = true;
        if ny != 0 {
            let wheel_y = (-ny).to_string();
            ydo_ok &= run_quiet("ydotool", &["mousemove", "--wheel", "-x", "0", "-y", &wheel_y]);
        }
        if nx != 0 {
            let wheel_x = nx.to_string();
            ydo_ok &= run_quiet("ydotool", &["mousemove", "--wheel", "-x", &wheel_x, "-y", "0"]);
        }
        if ydo_ok {
            return;
        }
    }
    if with_xtest(|api, dpy| unsafe {
        if ny != 0 {
            let btn: c_uint = if ny > 0 { 5 } else { 4 };
            for _ in 0..ny.unsigned_abs() {
                let _ = (api.fake_button)(dpy, btn, 1, 0);
                let _ = (api.fake_button)(dpy, btn, 0, 0);
            }
        }
        if nx != 0 {
            let btn: c_uint = if nx > 0 { 7 } else { 6 };
            for _ in 0..nx.unsigned_abs() {
                let _ = (api.fake_button)(dpy, btn, 1, 0);
                let _ = (api.fake_button)(dpy, btn, 0, 0);
            }
        }
    }) {
        return;
    }
    if ny != 0 {
        // X11 button 4 = wheel up, button 5 = wheel down.
        let btn = if ny > 0 { "5" } else { "4" };
        let count = ny.unsigned_abs().to_string();
        if !run_quiet("xdotool", &["click", "--repeat", &count, "--delay", "1", btn]) {
            let wheel_y = (-ny).to_string();
            let _ = run_quiet("ydotool", &["mousemove", "--wheel", "-x", "0", "-y", &wheel_y]);
        }
    }
    if nx != 0 {
        // X11 button 6 = wheel left, button 7 = wheel right.
        let btn = if nx > 0 { "7" } else { "6" };
        let count = nx.unsigned_abs().to_string();
        if !run_quiet("xdotool", &["click", "--repeat", &count, "--delay", "1", btn]) {
            let wheel_x = nx.to_string();
            let _ = run_quiet("ydotool", &["mousemove", "--wheel", "-x", &wheel_x, "-y", "0"]);
        }
    }
}
