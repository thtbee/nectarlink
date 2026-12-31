// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The media tray icon on Windows (#911): a second notification-area icon,
//! with its own hidden window, beside NectarLink's own (`tray`). It shows
//! what `crate::media_tray::view` works out; clicks and menu picks go to the
//! handler as `crate::media_tray::Event`s. It shares the main icon's icon
//! builder, dark menus, anchor maths and double-click time, and tells one
//! click from two with a `tray_clicks::Dispatcher` of its own (#914), with
//! the media icon's choices of what each click does (#1100). A click set to
//! the tray menu opens this icon's menu.
//!
//! While there's a player and its hover setting is on (`View::hover`,
//! #1241), the icon leaves out the standard tooltip and Windows tells it
//! when the pointer has rested on it and when it leaves (`NIN_POPUPOPEN`,
//! `NIN_POPUPCLOSE`), which open and close Now playing beside it (#1067), as
//! the main icon's hover setting does.
//!
//! With its wheel setting on (#1854), the main icon's mouse hook (`tray_hook`)
//! also looks for the wheel over this icon while the pointer is on it.
//!
//! Everything runs on the Qt GUI thread, which creates the window, so Qt's
//! event loop dispatches its messages.

#![allow(unsafe_code)]

use std::{
    cell::{Cell, RefCell},
    sync::atomic::{AtomicIsize, Ordering},
    time::Instant,
};

use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            Shell::{
                NIF_ICON, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NIM_SETVERSION,
                NIN_POPUPCLOSE, NIN_POPUPOPEN, NIN_SELECT, NOTIFYICON_VERSION_4, NOTIFYICONDATAW,
                NOTIFYICONIDENTIFIER, Shell_NotifyIconGetRect, Shell_NotifyIconW,
            },
            WindowsAndMessaging::{
                AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyIcon, DestroyMenu,
                DestroyWindow, GetCursorPos, HICON, HMENU, KillTimer, MF_GRAYED, MF_SEPARATOR, MF_STRING,
                PostMessageW, RegisterClassExW, RegisterWindowMessageW, SetForegroundWindow, SetTimer,
                TPM_BOTTOMALIGN, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenuEx, WINDOW_EX_STYLE, WM_APP,
                WM_CONTEXTMENU, WM_LBUTTONDBLCLK, WM_MBUTTONDBLCLK, WM_MBUTTONUP, WM_MOUSEMOVE, WM_NULL,
                WM_SETTINGCHANGE, WM_TIMER, WNDCLASSEXW, WS_EX_TOOLWINDOW, WS_POPUP,
            },
        },
    },
    core::{GUID, PCWSTR, w},
};

use super::{
    tray::{self, TrayAnchor},
    tray_hook,
};
use crate::{
    media_tray::{self, Event, Glyph, MenuCommand, View, glyph},
    settings::{MediaTrayWheelAction, TrayClickAction},
    tray_clicks::{self, Actions, Click, Dispatcher, Outcome, SecondPress},
};

const CALLBACK_MESSAGE: u32 = WM_APP + 1;
/// Not the main icon's ID (1): Windows keeps each icon's place in the
/// taskbar by the app and this ID.
const ICON_ID: u32 = 2;
const CMD_PREVIOUS: u32 = 1;
const CMD_PLAY_PAUSE: u32 = 2;
const CMD_NEXT: u32 = 3;
const CMD_OPEN: u32 = 4;
/// NIN_SELECT | NINF_KEY (shellapi.h): the icon was activated with the keyboard.
const NIN_KEYSELECT: u32 = NIN_SELECT | 0x1;
/// Runs a click that waited to see if a second one followed.
const TIMER_CLICK: usize = 1;
/// Looks at the middle button for a middle double-click's second press (#1157).
const TIMER_MIDDLE_LOOK: usize = 2;
/// Looks whether the pointer is still on the icon while the wheel is watched.
const TIMER_WHEEL: usize = 3;
const WHEEL_LOOK_MS: u32 = 200;

type Handler = Box<dyn Fn(Event)>;

/// The media icon's window, for its anchor.
static MEDIA_HWND: AtomicIsize = AtomicIsize::new(0);

thread_local! {
    static HANDLER: RefCell<Option<Handler>> = RefCell::new(None);
    /// What the icon shows now; `None` until the first `show`.
    static VIEW: RefCell<Option<View>> = const { RefCell::new(None) };
    static ICON: Cell<HICON> = Cell::new(HICON::default());
    /// The glyph `ICON` was drawn with.
    static ICON_GLYPH: Cell<Option<Glyph>> = const { Cell::new(None) };
    /// The icon is in the notification area.
    static ADDED: Cell<bool> = const { Cell::new(false) };
    static TASKBAR_CREATED: Cell<u32> = const { Cell::new(0) };
    static CLICKS: RefCell<Dispatcher> = RefCell::new(Dispatcher::default());
    /// The look for a middle double-click's second press, while a middle-click waits.
    static MIDDLE_LOOK: Cell<Option<SecondPress>> = const { Cell::new(None) };
    /// The wheel over the icon is watched, and what's left of its last notch.
    static WHEEL_WATCHED: Cell<bool> = const { Cell::new(false) };
    static WHEEL_LEFT: Cell<i32> = const { Cell::new(0) };
}

/// The media tray icon. Removed when dropped. Create, use and drop on the
/// GUI thread.
#[derive(Debug)]
pub struct MediaTray {
    hwnd: HWND,
}

impl MediaTray {
    /// Makes the icon's window; the icon shows from the first [`show`](Self::show)
    /// that makes it visible.
    pub fn create(handler: impl Fn(Event) + 'static) -> windows::core::Result<MediaTray> {
        // SAFETY: standard window class registration and creation; the
        // window procedure only touches this thread's thread-locals.
        let hwnd = unsafe {
            let instance = GetModuleHandleW(None)?;
            let class = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(window_proc),
                hInstance: instance.into(),
                lpszClassName: w!("Nectarlink.MediaTrayWindow"),
                ..Default::default()
            };
            // Registering again (the icon turned off and on) fails harmlessly.
            RegisterClassExW(&class);
            TASKBAR_CREATED.with(|t| t.set(RegisterWindowMessageW(w!("TaskbarCreated"))));
            // A hidden top-level window (not message-only), so it hears that
            // Explorer restarted and that the taskbar went light or dark.
            CreateWindowExW(
                WS_EX_TOOLWINDOW | WINDOW_EX_STYLE(0),
                w!("Nectarlink.MediaTrayWindow"),
                w!("Nectarlink media"),
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                Some(instance.into()),
                None,
            )?
        };
        HANDLER.with(|h| *h.borrow_mut() = Some(Box::new(handler)));
        MEDIA_HWND.store(hwnd.0 as isize, Ordering::Release);
        Ok(MediaTray { hwnd })
    }

    /// Shows `view`: adds, updates or removes the icon.
    pub fn show(&self, view: &View) {
        // The same again, unless Explorer turned the icon away last time.
        if VIEW.with(|v| v.borrow().as_ref() == Some(view)) && ADDED.with(Cell::get) == view.visible {
            return;
        }
        VIEW.with(|v| *v.borrow_mut() = Some(view.clone()));
        let old_icon = (ICON_GLYPH.with(Cell::get) != Some(view.glyph)).then(|| replace_icon(view.glyph));
        if view.visible {
            if ADDED.with(Cell::get) {
                let data = icon_data(self.hwnd);
                // SAFETY: `data` is fully initialized for this window's icon.
                unsafe {
                    let _ = Shell_NotifyIconW(NIM_MODIFY, &data);
                }
            } else {
                add_icon(self.hwnd);
            }
        } else if ADDED.with(Cell::get) {
            remove_icon(self.hwnd);
        }
        // The old picture goes once the new one is in.
        if let Some(old) = old_icon.filter(|i| !i.is_invalid()) {
            // SAFETY: the icon is ours and no longer shown.
            unsafe {
                let _ = DestroyIcon(old);
            }
        }
    }
}

impl Drop for MediaTray {
    fn drop(&mut self) {
        stop_wheel(self.hwnd);
        MEDIA_HWND.store(0, Ordering::Release);
        if ADDED.with(Cell::get) {
            remove_icon(self.hwnd);
        }
        // SAFETY: destroying our own timer, window and icon.
        unsafe {
            let _ = KillTimer(Some(self.hwnd), TIMER_CLICK);
            let _ = KillTimer(Some(self.hwnd), TIMER_MIDDLE_LOOK);
            let _ = DestroyWindow(self.hwnd);
            let icon = ICON.with(|i| i.replace(HICON::default()));
            if !icon.is_invalid() {
                let _ = DestroyIcon(icon);
            }
        }
        ICON_GLYPH.with(|g| g.set(None));
        VIEW.with(|v| *v.borrow_mut() = None);
        HANDLER.with(|h| *h.borrow_mut() = None);
        CLICKS.with(|c| *c.borrow_mut() = Dispatcher::default());
        MIDDLE_LOOK.with(|l| l.set(None));
    }
}

/// The media icon's screen rectangle, monitor, work area and scale factor,
/// while it's in the notification area.
pub fn anchor() -> Option<TrayAnchor> {
    tray::anchor_for_rect(icon_rect()?)
}

/// The media icon's screen rectangle in physical pixels, while it's in the
/// notification area. A click there doesn't close an unfocused Now playing
/// (`tray`'s mouse hook): it plays or pauses what the flyout shows.
pub(super) fn icon_rect() -> Option<RECT> {
    let raw = MEDIA_HWND.load(Ordering::Acquire);
    if raw == 0 || !ADDED.with(Cell::get) {
        return None;
    }
    let id = NOTIFYICONIDENTIFIER {
        cbSize: std::mem::size_of::<NOTIFYICONIDENTIFIER>() as u32,
        hWnd: HWND(raw as *mut _),
        uID: ICON_ID,
        guidItem: GUID::zeroed(),
    };
    // SAFETY: `id` is initialized for our media icon.
    let rect = unsafe { Shell_NotifyIconGetRect(&id) }.ok()?;
    (rect.right > rect.left && rect.bottom > rect.top).then_some(rect)
}

/// Whether the icon opens Now playing on hover now (`View::hover`).
fn hover_opens() -> bool {
    VIEW.with(|v| v.borrow().as_ref().is_some_and(|view| view.hover))
}

/// Draws `glyph` in the taskbar's ink and makes it the icon; returns the old
/// one for the caller to destroy once it's no longer shown.
fn replace_icon(glyph: Glyph) -> HICON {
    let size = tray::small_icon_size();
    let rgba = glyph::render(glyph, size, tray::taskbar_ink());
    let icon = tray::icon_from_rgba(&rgba, size).unwrap_or_default();
    ICON_GLYPH.with(|g| g.set(Some(glyph)));
    ICON.with(|i| i.replace(icon))
}

/// The tooltip as UTF-16 that fits `NOTIFYICONDATAW::szTip` with its
/// terminator, never ending in half a surrogate pair.
fn tooltip_wide(text: &str, room: usize) -> Vec<u16> {
    let mut wide: Vec<u16> = text.encode_utf16().take(room).collect();
    if wide.last().is_some_and(|&u| (0xD800..0xDC00).contains(&u)) {
        wide.pop();
    }
    wide
}

fn icon_data(hwnd: HWND) -> NOTIFYICONDATAW {
    // The tooltip text is always set (Narrator reads it); Windows shows it
    // only when Now playing doesn't open on hover in its place.
    let mut flags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    if !hover_opens() {
        flags |= NIF_SHOWTIP;
    }
    let mut data = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: ICON_ID,
        uFlags: flags,
        uCallbackMessage: CALLBACK_MESSAGE,
        hIcon: ICON.with(Cell::get),
        ..Default::default()
    };
    VIEW.with(|v| {
        if let Some(view) = v.borrow().as_ref() {
            let wide = tooltip_wide(&view.tooltip, data.szTip.len() - 1);
            data.szTip[..wide.len()].copy_from_slice(&wide);
        }
    });
    data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
    data
}

fn add_icon(hwnd: HWND) {
    let data = icon_data(hwnd);
    // SAFETY: `data` is fully initialized for this window's icon.
    unsafe {
        if !Shell_NotifyIconW(NIM_ADD, &data).as_bool() {
            tracing::debug!("can't add the media tray icon");
            ADDED.with(|a| a.set(false));
            return;
        }
        let _ = Shell_NotifyIconW(NIM_SETVERSION, &data);
    }
    ADDED.with(|a| a.set(true));
}

fn remove_icon(hwnd: HWND) {
    let data = icon_data(hwnd);
    // SAFETY: removing our own icon.
    unsafe {
        let _ = Shell_NotifyIconW(NIM_DELETE, &data);
    }
    ADDED.with(|a| a.set(false));
}

fn emit(event: Event) {
    HANDLER.with(|h| {
        if let Some(handler) = h.borrow().as_ref() {
            handler(event);
        }
    });
}

/// Runs the clicks the dispatcher let through, and arms the timer for a
/// click waiting to see if a second one follows (a middle-click, while a
/// middle double-click goes back a track).
fn finish_click(hwnd: HWND, outcome: Outcome) {
    // SAFETY: `hwnd` is the media icon's window on this thread.
    unsafe {
        let _ = KillTimer(Some(hwnd), TIMER_CLICK);
        if let Some(wait) = outcome.wait {
            let ms = u32::try_from(wait.as_millis()).unwrap_or(u32::MAX).max(1);
            let _ = SetTimer(Some(hwnd), TIMER_CLICK, ms, None);
        }
    }
    for action in outcome.run {
        run_click(hwnd, action);
    }
}

/// A click set to the tray menu opens this icon's menu, where the pointer is;
/// the rest go to the handler.
fn run_click(hwnd: HWND, action: TrayClickAction) {
    if action != TrayClickAction::Menu {
        emit(Event::Click(action));
        return;
    }
    let mut at = POINT::default();
    // SAFETY: `at` is a live POINT on the stack.
    if unsafe { GetCursorPos(&mut at) }.is_ok() {
        tray::dismiss_unfocused_flyout();
        show_menu(hwnd, at.x, at.y);
    }
}

/// A click on the icon.
fn on_click(hwnd: HWND, click: Click) {
    dispatch_click(hwnd, click, click.name());
}

/// A click on the icon, by the name the log gives it. A middle-click that
/// waits starts the look for the second press Windows 11 may not report
/// (#1157).
fn dispatch_click(hwnd: HWND, click: Click, name: &'static str) {
    let actions = Actions::media();
    let (outcome, middle_waits) = CLICKS.with(|c| {
        let mut clicks = c.borrow_mut();
        let outcome = clicks.click(click, actions, tray::double_click_time(), Instant::now());
        (outcome, clicks.middle_waiting())
    });
    tray_clicks::log("media", name, &outcome);
    if click == Click::Middle && middle_waits {
        tray::start_middle_look(hwnd, TIMER_MIDDLE_LOOK, &MIDDLE_LOOK);
    }
    finish_click(hwnd, outcome);
}

/// The icon selected with the keyboard: runs at once, once per press of Enter.
fn on_key(hwnd: HWND) {
    let action = Actions::media().keyboard_or(media_tray::KEYBOARD_FALLBACK);
    let outcome = CLICKS.with(|c| c.borrow_mut().key(action, tray::double_click_time(), Instant::now()));
    tray_clicks::log("media", "key", &outcome);
    finish_click(hwnd, outcome);
}

fn wheel_on() -> bool {
    crate::settings::media_tray_wheel() != MediaTrayWheelAction::None
}

/// The pointer moved on the icon: Windows doesn't send the wheel to tray icons,
/// so while it's there the tray's mouse hook looks for it.
fn start_wheel(hwnd: HWND) {
    if !wheel_on() || WHEEL_WATCHED.with(|w| w.replace(true)) {
        return;
    }
    tray::watch_media_wheel(true);
    // SAFETY: `hwnd` is the media icon's window on this thread.
    unsafe {
        let _ = SetTimer(Some(hwnd), TIMER_WHEEL, WHEEL_LOOK_MS, None);
    }
}

fn stop_wheel(hwnd: HWND) {
    if !WHEEL_WATCHED.with(|w| w.replace(false)) {
        return;
    }
    WHEEL_LEFT.with(|l| l.set(0));
    // SAFETY: `hwnd` is the media icon's window on this thread.
    unsafe {
        let _ = KillTimer(Some(hwnd), TIMER_WHEEL);
    }
    tray::watch_media_wheel(false);
}

/// Goes on watching the wheel while the pointer is on the icon.
fn look_after_wheel(hwnd: HWND) {
    let mut at = POINT::default();
    // SAFETY: `at` is a live POINT on the stack.
    let here = unsafe { GetCursorPos(&mut at) }.is_ok()
        && icon_rect().is_some_and(|rect| tray_hook::point_in_rect(at, rect));
    if here && wheel_on() {
        // The icon may have moved.
        tray::watch_media_wheel(true);
    } else {
        stop_wheel(hwnd);
    }
}

/// The wheel turned over the icon, by `delta` (120 a notch).
pub(super) fn on_wheel(delta: i32) {
    if !WHEEL_WATCHED.with(Cell::get) || !wheel_on() {
        return;
    }
    let mut left = WHEEL_LEFT.with(Cell::get);
    let notches = media_tray::wheel_notches(&mut left, delta);
    WHEEL_LEFT.with(|l| l.set(left));
    if notches != 0 {
        emit(Event::Wheel(notches));
    }
}

fn show_menu(hwnd: HWND, x: i32, y: i32) {
    let Some(menu) = VIEW.with(|v| v.borrow().as_ref().map(|view| view.menu.clone())) else { return };
    let to_wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
    let previous = to_wide(&menu.previous.label);
    let play_pause = to_wide(&menu.play_pause.label);
    let next = to_wide(&menu.next.label);
    let open = to_wide(&menu.open.label);
    let flags = |enabled: bool| if enabled { MF_STRING } else { MF_STRING | MF_GRAYED };
    tray::menus_follow_dark_mode();
    // SAFETY: the menu and strings outlive TrackPopupMenuEx; the menu is
    // destroyed afterwards. SetForegroundWindow/WM_NULL are the documented
    // way to make the menu close when clicking elsewhere.
    let command = unsafe {
        let Ok(popup): windows::core::Result<HMENU> = CreatePopupMenu() else { return };
        let _ = AppendMenuW(
            popup,
            flags(menu.previous.enabled),
            CMD_PREVIOUS as usize,
            PCWSTR(previous.as_ptr()),
        );
        let _ = AppendMenuW(
            popup,
            flags(menu.play_pause.enabled),
            CMD_PLAY_PAUSE as usize,
            PCWSTR(play_pause.as_ptr()),
        );
        let _ = AppendMenuW(popup, flags(menu.next.enabled), CMD_NEXT as usize, PCWSTR(next.as_ptr()));
        let _ = AppendMenuW(popup, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(popup, flags(menu.open.enabled), CMD_OPEN as usize, PCWSTR(open.as_ptr()));
        let _ = SetForegroundWindow(hwnd);
        let command =
            TrackPopupMenuEx(popup, (TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN).0, x, y, hwnd, None);
        let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(popup);
        command.0 as u32
    };
    match command {
        CMD_PREVIOUS => emit(Event::Menu(MenuCommand::Previous)),
        CMD_PLAY_PAUSE => emit(Event::Menu(MenuCommand::PlayPause)),
        CMD_NEXT => emit(Event::Menu(MenuCommand::Next)),
        CMD_OPEN => emit(Event::OpenNowPlaying),
        _ => {}
    }
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        CALLBACK_MESSAGE => {
            // NOTIFYICON_VERSION_4: the event is in LOWORD(lParam) and the
            // anchor point in wParam.
            let event = (lparam.0 & 0xFFFF) as u32;
            let x = i32::from((wparam.0 & 0xFFFF) as i16);
            let y = i32::from(((wparam.0 >> 16) & 0xFFFF) as i16);
            match event {
                NIN_SELECT => on_click(hwnd, Click::Left),
                NIN_KEYSELECT => on_key(hwnd),
                WM_LBUTTONDBLCLK => on_click(hwnd, Click::Double),
                WM_MBUTTONUP => on_click(hwnd, Click::Middle),
                WM_MBUTTONDBLCLK => on_click(hwnd, Click::MiddleDouble),
                // After Windows' hover time, so a pointer passing by opens nothing.
                NIN_POPUPOPEN if hover_opens() => emit(Event::HoverOpen),
                // Always passed on: Now playing may have opened on hover
                // before the player went away.
                NIN_POPUPCLOSE => emit(Event::HoverClose),
                WM_MOUSEMOVE => start_wheel(hwnd),
                WM_CONTEXTMENU => {
                    // The menu takes the place of a Now playing opened on hover.
                    tray::dismiss_unfocused_flyout();
                    show_menu(hwnd, x, y);
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == TIMER_CLICK => {
            let outcome = CLICKS
                .with(|c| c.borrow_mut().timer(Actions::media(), tray::double_click_time(), Instant::now()));
            if !outcome.run.is_empty() {
                tray_clicks::log("media", "timer", &outcome);
            }
            finish_click(hwnd, outcome);
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == TIMER_MIDDLE_LOOK => {
            let waiting = CLICKS.with(|c| c.borrow().middle_waiting());
            if tray::middle_look_tick(hwnd, TIMER_MIDDLE_LOOK, &MIDDLE_LOOK, waiting) {
                dispatch_click(hwnd, Click::MiddleDouble, "second_press");
            }
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == TIMER_WHEEL => {
            look_after_wheel(hwnd);
            LRESULT(0)
        }
        WM_SETTINGCHANGE => {
            // SAFETY: for WM_SETTINGCHANGE, lParam is null or a valid
            // null-terminated string for the duration of the message.
            let area =
                if lparam.0 == 0 { None } else { unsafe { PCWSTR(lparam.0 as *const u16).to_string().ok() } };
            // The taskbar may have gone light or dark: redraw in its ink.
            if area.as_deref() == Some("ImmersiveColorSet")
                && let Some(glyph) = ICON_GLYPH.with(Cell::get)
            {
                let old = replace_icon(glyph);
                if ADDED.with(Cell::get) {
                    let mut data = icon_data(hwnd);
                    data.uFlags = NIF_ICON;
                    // SAFETY: `data` is initialized for our media icon.
                    unsafe {
                        let _ = Shell_NotifyIconW(NIM_MODIFY, &data);
                    }
                }
                if !old.is_invalid() {
                    // SAFETY: the old icon is ours and no longer shown.
                    unsafe {
                        let _ = DestroyIcon(old);
                    }
                }
            }
            LRESULT(0)
        }
        // Explorer restarted: the tray is new and a shown icon must be re-added.
        m if m != 0 && m == TASKBAR_CREATED.with(Cell::get) => {
            if VIEW.with(|v| v.borrow().as_ref().is_some_and(|view| view.visible)) {
                add_icon(hwnd);
            }
            LRESULT(0)
        }
        // SAFETY: default handling for everything else.
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tooltip_fits_and_never_splits_a_character() {
        assert_eq!(tooltip_wide("Clair de lune", 127), "Clair de lune".encode_utf16().collect::<Vec<_>>());
        // An emoji is two UTF-16 units; cutting between them drops it whole.
        let text = format!("{}🎵", "a".repeat(126));
        let wide = tooltip_wide(&text, 127);
        assert_eq!(wide.len(), 126);
        assert!(String::from_utf16(&wide).is_ok());
        assert_eq!(tooltip_wide(&"b".repeat(300), 127).len(), 127);
    }
}
