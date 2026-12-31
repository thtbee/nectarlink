// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

pub(super) fn emit(event: TrayEvent) {
    HANDLER.with(|h| {
        if let Some(handler) = h.borrow().as_ref() {
            handler(event);
        }
    });
}

/// The system's double-click time. Also for the media tray icon (#911).
pub(crate) fn double_click_time() -> Duration {
    // SAFETY: GetDoubleClickTime has no preconditions.
    Duration::from_millis(u64::from(unsafe { GetDoubleClickTime() }).max(1))
}

/// Runs what the dispatcher decided, and arms the timer for a waiting click.
pub(super) fn finish_click(hwnd: HWND, outcome: tray_clicks::Outcome) {
    // SAFETY: `hwnd` is our tray window on this thread.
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

/// Feeds a click on the icon to the dispatcher.
pub(super) fn on_click(hwnd: HWND, click: Click) {
    dispatch_click(hwnd, click, click.name());
}

pub(super) fn dispatch_click(hwnd: HWND, click: Click, name: &'static str) {
    let actions = tray_clicks::Actions::current();
    let (outcome, middle_waits) = CLICKS.with(|c| {
        let mut clicks = c.borrow_mut();
        let outcome = clicks.click(click, actions, double_click_time(), Instant::now());
        (outcome, clicks.middle_waiting())
    });
    tray_clicks::log("main", name, &outcome);
    if click == Click::Middle && middle_waits {
        start_middle_look(hwnd, TIMER_MIDDLE_LOOK, &MIDDLE_LOOK);
    }
    finish_click(hwnd, outcome);
}

/// The icon selected with the keyboard: runs at once, never waits for a second.
pub(super) fn on_key(hwnd: HWND) {
    let action = tray_clicks::Actions::current().keyboard();
    let outcome = CLICKS.with(|c| c.borrow_mut().key(action, double_click_time(), Instant::now()));
    tray_clicks::log("main", "key", &outcome);
    finish_click(hwnd, outcome);
}

/// The middle button and the pointer now, for a look for a middle
/// double-click's second press (#1157). Also for the media icon.
fn middle_mouse() -> tray_clicks::Mouse {
    // SAFETY: plain queries; `at` is a live POINT on the stack.
    unsafe {
        let state = GetAsyncKeyState(i32::from(VK_MBUTTON.0));
        let mut at = POINT::default();
        let _ = GetCursorPos(&mut at);
        tray_clicks::Mouse { down: state < 0, pressed: state & 1 != 0, at: (at.x, at.y) }
    }
}

/// The system's double-click rectangle: how far apart two presses can be
/// and still be a double-click.
fn double_click_slop() -> (i32, i32) {
    // SAFETY: GetSystemMetrics has no preconditions.
    unsafe { (GetSystemMetrics(SM_CXDOUBLECLK), GetSystemMetrics(SM_CYDOUBLECLK)) }
}

/// Where a tray window keeps its look for a middle double-click's second press.
pub(crate) type MiddleLook = std::thread::LocalKey<Cell<Option<tray_clicks::SecondPress>>>;

/// Starts looking at the middle button for a middle double-click's second
/// press, which Windows 11's tray may not report (#1157), every
/// [`MIDDLE_LOOK_MS`] on `hwnd`'s timer `timer` until the middle-click
/// stops waiting. Also for the media icon.
pub(crate) fn start_middle_look(hwnd: HWND, timer: usize, look: &'static MiddleLook) {
    look.with(|l| l.set(Some(tray_clicks::SecondPress::start(middle_mouse(), Instant::now()))));
    // SAFETY: `hwnd` is one of our tray windows on this thread.
    unsafe {
        let _ = SetTimer(Some(hwnd), timer, MIDDLE_LOOK_MS, None);
    }
}

/// One look at the middle button, on `timer`: true when the second press
/// came. The look ends then, when the double-click time is up, or once the
/// middle-click no longer `waiting` (the tray reported the second press
/// itself, or the click ran).
pub(crate) fn middle_look_tick(hwnd: HWND, timer: usize, look: &'static MiddleLook, waiting: bool) -> bool {
    let found = if waiting {
        look.with(|l| {
            let mut second = l.get()?;
            let found = second.look(middle_mouse(), Instant::now(), double_click_time(), double_click_slop());
            l.set(Some(second));
            Some(found)
        })
    } else {
        None
    };
    if found == Some(tray_clicks::Look::Waiting) {
        return false;
    }
    look.with(|l| l.set(None));
    // SAFETY: `hwnd` is one of our tray windows on this thread.
    unsafe {
        let _ = KillTimer(Some(hwnd), timer);
    }
    found == Some(tray_clicks::Look::Pressed)
}

fn run_click(hwnd: HWND, action: TrayClickAction) {
    match action {
        TrayClickAction::None => {}
        TrayClickAction::Menu => {
            let at = LAST_ANCHOR_PT.with(Cell::get).or_else(|| {
                let mut cur = POINT::default();
                // SAFETY: `cur` is a live POINT on the stack.
                unsafe { GetCursorPos(&mut cur) }.ok().map(|()| cur)
            });
            if let Some(at) = at {
                open_menu(hwnd, at);
            }
        }
        TrayClickAction::CommandPalette => {
            // As from the menu or the shortcut: the palette acts on the window that was in front.
            record_foreground_window();
            emit(TrayEvent::Click(TrayClickAction::CommandPalette));
        }
        action => emit(TrayEvent::Click(action)),
    }
}

/// Closes the media flyout if it's open without focus (opened on hover or
/// over a full-screen app), as a tray menu opens in its place. Also for the
/// media icon's menu (#1067).
pub(crate) fn dismiss_unfocused_flyout() {
    if WATCH_FLYOUT_OUTSIDE.with(Cell::get) {
        WATCH_FLYOUT_OUTSIDE.with(|w| w.set(false));
        maybe_unhook_mouse(HWND(TRAY_HWND.load(Ordering::Acquire) as *mut _));
        emit(TrayEvent::FlyoutDismiss);
    }
}

/// The icon's menu at `at`, closing an unactivated flyout first.
pub(super) fn open_menu(hwnd: HWND, at: POINT) {
    dismiss_unfocused_flyout();
    let _ = refresh_icon_rect(hwnd, Some(at));
    show_menu(hwnd, at.x, at.y);
}

fn show_menu(hwnd: HWND, x: i32, y: i32) {
    let Some(labels) = LABELS.with(|l| l.borrow().clone()) else { return };
    record_foreground_window();
    let to_wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
    let (open, find, quit) = (to_wide(&labels.open), to_wide(&labels.find_phone), to_wide(&labels.quit));
    let now_playing = to_wide(&labels.now_playing);
    let palette = to_wide(&labels.command_palette);
    let shelf = to_wide(&labels.shelf);
    let show_island = to_wide(&labels.show_island);
    let take_photo = to_wide(&labels.take_photo);
    let scan_doc = to_wide(&labels.scan_document);
    let link = to_wide(&labels.open_link);
    let stop_sharing = super::icon::sharing().map(|label| to_wide(&label));
    let pause = to_wide(if crate::notifications::paused() {
        &labels.resume_notifications
    } else {
        &labels.pause_notifications
    });
    let clear = to_wide(&labels.clear_notifications);
    menus_follow_dark_mode();
    // SAFETY: the menu and strings outlive TrackPopupMenuEx; the menu is
    // destroyed afterwards. SetForegroundWindow/WM_NULL are the documented
    // way to make the menu close when clicking elsewhere.
    let command = unsafe {
        let Ok(menu): windows::core::Result<HMENU> = CreatePopupMenu() else { return };
        let find_flags = if CAN_FIND_PHONE.with(Cell::get) { MF_STRING } else { MF_STRING | MF_GRAYED };
        if let Some(stop) = &stop_sharing {
            let _ = AppendMenuW(menu, MF_STRING, CMD_STOP_SHARING as usize, PCWSTR(stop.as_ptr()));
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        }
        BATTERY_ROWS.with(|rows| {
            let rows = rows.borrow();
            for row in rows.iter() {
                let text = to_wide(row);
                let _ = AppendMenuW(menu, MF_STRING | MF_GRAYED, 0, PCWSTR(text.as_ptr()));
            }
            if !rows.is_empty() {
                let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            }
        });
        let _ = AppendMenuW(menu, MF_STRING, CMD_OPEN as usize, PCWSTR(open.as_ptr()));
        // In bold: what the menu is for most often.
        let _ = SetMenuDefaultItem(menu, CMD_OPEN, 0);
        let _ = AppendMenuW(menu, MF_STRING, CMD_NOW_PLAYING as usize, PCWSTR(now_playing.as_ptr()));
        let _ = AppendMenuW(menu, MF_STRING, CMD_COMMAND_PALETTE as usize, PCWSTR(palette.as_ptr()));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(menu, find_flags, CMD_FIND_PHONE as usize, PCWSTR(find.as_ptr()));
        let _ = AppendMenuW(menu, MF_STRING, CMD_PAUSE_NOTIFICATIONS as usize, PCWSTR(pause.as_ptr()));
        let clear_flags = if CAN_CLEAR.with(Cell::get) { MF_STRING } else { MF_STRING | MF_GRAYED };
        let _ = AppendMenuW(menu, clear_flags, CMD_CLEAR_NOTIFICATIONS as usize, PCWSTR(clear.as_ptr()));
        let _ = AppendMenuW(menu, find_flags, CMD_OPEN_LINK as usize, PCWSTR(link.as_ptr()));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(menu, find_flags, CMD_TAKE_PHOTO as usize, PCWSTR(take_photo.as_ptr()));
        let _ = AppendMenuW(menu, find_flags, CMD_SCAN_DOCUMENT as usize, PCWSTR(scan_doc.as_ptr()));
        let _ = AppendMenuW(menu, MF_STRING, CMD_SHELF as usize, PCWSTR(shelf.as_ptr()));
        if ISLAND_HIDDEN.with(Cell::get) {
            let _ = AppendMenuW(menu, MF_STRING, CMD_SHOW_ISLAND as usize, PCWSTR(show_island.as_ptr()));
        }
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(menu, MF_STRING, CMD_QUIT as usize, PCWSTR(quit.as_ptr()));
        let _ = SetForegroundWindow(hwnd);
        let command =
            TrackPopupMenuEx(menu, (TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN).0, x, y, hwnd, None);
        let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
        command.0 as u32
    };
    match command {
        CMD_STOP_SHARING => emit(TrayEvent::StopSharing),
        CMD_TAKE_PHOTO => emit(TrayEvent::TakePhoto),
        CMD_SCAN_DOCUMENT => emit(TrayEvent::ScanDocument),
        CMD_OPEN => emit(TrayEvent::Open),
        CMD_NOW_PLAYING => emit(TrayEvent::NowPlaying),
        CMD_COMMAND_PALETTE => emit(TrayEvent::CommandPalette),
        CMD_SHELF => emit(TrayEvent::Shelf),
        CMD_SHOW_ISLAND => emit(TrayEvent::ShowIsland),
        CMD_FIND_PHONE => emit(TrayEvent::FindPhone),
        CMD_OPEN_LINK => emit(TrayEvent::OpenLinkOnPhone),
        CMD_PAUSE_NOTIFICATIONS => emit(TrayEvent::ToggleNotificationsPause),
        CMD_CLEAR_NOTIFICATIONS => emit(TrayEvent::ClearNotifications),
        CMD_QUIT => emit(TrayEvent::Quit),
        _ => {}
    }
}

/// A menu at the pointer, owned by the tray's hidden window (the Nectar
/// Island's right-click menu): the index of the item picked, if any. `None`
/// items are separators. On the GUI thread, which owns that window. The app
/// that was in front gets the focus back afterwards: the Island never takes it.
pub fn popup_menu_at_cursor(items: &[Option<String>]) -> Option<usize> {
    let raw = TRAY_HWND.load(Ordering::Acquire);
    if raw == 0 {
        return None;
    }
    let hwnd = HWND(raw as *mut _);
    let to_wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
    let labels: Vec<Option<Vec<u16>>> = items.iter().map(|i| i.as_deref().map(to_wide)).collect();
    menus_follow_dark_mode();
    // SAFETY: the menu and strings outlive TrackPopupMenuEx; the menu is
    // destroyed afterwards. The app just took the user's click, so it may
    // bring its window to the front, which is what makes the menu close when
    // clicking elsewhere (as in `show_menu`).
    let command = unsafe {
        let mut at = POINT::default();
        if GetCursorPos(&mut at).is_err() {
            return None;
        }
        let Ok(menu): windows::core::Result<HMENU> = CreatePopupMenu() else { return None };
        for (i, label) in labels.iter().enumerate() {
            let _ = match label {
                Some(text) => AppendMenuW(menu, MF_STRING, i + 1, PCWSTR(text.as_ptr())),
                None => AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null()),
            };
        }
        let before = GetForegroundWindow();
        let _ = SetForegroundWindow(hwnd);
        let command = TrackPopupMenuEx(menu, (TPM_RETURNCMD | TPM_RIGHTBUTTON).0, at.x, at.y, hwnd, None);
        let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
        if !before.0.is_null() && before != hwnd && GetForegroundWindow() == hwnd {
            let _ = SetForegroundWindow(before);
        }
        command.0
    };
    usize::try_from(command).ok().and_then(|c| c.checked_sub(1))
}
