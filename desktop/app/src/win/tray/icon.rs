// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

pub(super) fn icon_data(hwnd: HWND) -> NOTIFYICONDATAW {
    let mut flags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    if !HOVER_FLYOUT.load(Ordering::Acquire) {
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
    TOOLTIP.with(|t| {
        let wide: Vec<u16> = t.borrow().encode_utf16().take(data.szTip.len() - 1).collect();
        data.szTip[..wide.len()].copy_from_slice(&wide);
    });
    data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
    data
}

pub(super) fn add_icon(hwnd: HWND) {
    let data = icon_data(hwnd);
    // SAFETY: data is fully initialized for this window's icon.
    unsafe {
        if !Shell_NotifyIconW(NIM_ADD, &data).as_bool() {
            tracing::warn!("can't add the tray icon");
            ICON_ADDED.with(|a| a.set(false));
            return;
        }
        let _ = Shell_NotifyIconW(NIM_SETVERSION, &data);
    }
    ICON_ADDED.with(|a| a.set(true));
}

pub(super) fn remove_icon(hwnd: HWND) {
    let data = icon_data(hwnd);
    // SAFETY: removing our own icon and stopping icon-specific timers.
    unsafe {
        let _ = Shell_NotifyIconW(NIM_DELETE, &data);
        let _ = KillTimer(Some(hwnd), TIMER_CLICK);
        let _ = KillTimer(Some(hwnd), TIMER_MIDDLE_LOOK);
        let _ = KillTimer(Some(hwnd), TIMER_MOUSE_HOOK);
    }
    ICON_ADDED.with(|a| a.set(false));
    ICON_RECT.with(|r| r.set(RECT::default()));
    LAST_ANCHOR_PT.with(|p| p.set(None));
    WATCH_WHEEL.with(|w| w.set(false));
    WHEEL_ACCUM.with(|a| a.set(0));
    CLICKS.with(|c| *c.borrow_mut() = tray_clicks::Dispatcher::default());
    MIDDLE_LOOK.with(|l| l.set(None));
    maybe_unhook_mouse(hwnd);
}

/// Whether the user chose to hide NectarLink's system tray icon (#1514).
static HIDDEN: AtomicBool = AtomicBool::new(false);

/// Serializes unit tests that mutate the process-wide [`HIDDEN`] flag.
#[cfg(test)]
pub(crate) static HIDDEN_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Whether the main tray icon is hidden by preference (#1514).
pub fn is_hidden() -> bool {
    HIDDEN.load(Ordering::Acquire)
}

/// Shows or hides the tray icon on the tray thread without tearing down the
/// hidden message window (which still owns hotkeys, power/session/theme
/// broadcasts and foreground tracking).
pub fn set_hidden(hidden: bool) {
    HIDDEN.store(hidden, Ordering::Release);
    let raw = TRAY_HWND.load(Ordering::Acquire);
    if raw != 0 {
        // SAFETY: posting to the tray window wakes the tray thread, which owns
        // `ICON`, `ICON_ADDED` and `Shell_NotifyIconW`.
        unsafe {
            let _ = PostMessageW(Some(HWND(raw as *mut _)), WM_SYNC_TRAY_VISIBILITY, WPARAM(0), LPARAM(0));
        }
    }
}

/// What [`sync_visibility`] does given the preference (`hidden`) and whether
/// the icon is currently registered with the taskbar (`added`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum VisibilityAction {
    Add,
    Remove,
    Keep,
}

pub(super) fn visibility_action(hidden: bool, added: bool) -> VisibilityAction {
    match (hidden, added) {
        (true, true) => VisibilityAction::Remove,
        (false, false) => VisibilityAction::Add,
        _ => VisibilityAction::Keep,
    }
}

/// Reconciles the taskbar icon with [`HIDDEN`], adding or removing it on the
/// GUI thread.
pub(super) fn sync_visibility(hwnd: HWND) {
    match visibility_action(is_hidden(), ICON_ADDED.with(Cell::get)) {
        VisibilityAction::Remove => remove_icon(hwnd),
        VisibilityAction::Add => {
            ensure_current_icon();
            add_icon(hwnd);
        }
        VisibilityAction::Keep => {}
    }
}

/// Whether the tray shows the mark in one colour (#479) instead of the
/// coloured tile.
static ONE_COLOUR: AtomicBool = AtomicBool::new(false);

/// Picks the coloured or the one-colour icon, and redraws it on the tray
/// thread if the tray is up.
pub fn set_one_colour(on: bool) {
    ONE_COLOUR.store(on, Ordering::Release);
    let raw = TRAY_HWND.load(Ordering::Acquire);
    if raw != 0 {
        // SAFETY: posting to the tray window wakes the tray thread, which owns
        // `ICON`, `ICON_LOOK` and `Shell_NotifyIconW`.
        unsafe {
            let _ = PostMessageW(Some(HWND(raw as *mut _)), WM_REFRESH_ICON, WPARAM(0), LPARAM(0));
        }
    }
}

/// Whether something is waiting on the phones: the tray icon wears a dot.
static BADGE: AtomicBool = AtomicBool::new(false);

/// Puts the unread dot on the tray icon, or takes it off, and redraws the icon
/// on the tray thread if the tray is up, along with the taskbar button's badge.
pub(crate) fn set_badge(waiting: bool) {
    BADGE.store(waiting, Ordering::Release);
    let raw = TRAY_HWND.load(Ordering::Acquire);
    if raw != 0 {
        // SAFETY: as in `set_one_colour`.
        unsafe {
            let _ = PostMessageW(Some(HWND(raw as *mut _)), WM_REFRESH_ICON, WPARAM(0), LPARAM(0));
        }
    }
}

/// The menu's Stop sharing, while a phone views this PC: the icon wears the live mark.
static SHARING: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// Marks the tray icon and offers `stop` in its menu while a phone views this
/// PC; `None` when none does.
pub(crate) fn set_sharing(stop: Option<String>) {
    *SHARING.lock().unwrap_or_else(|e| e.into_inner()) = stop;
    let raw = TRAY_HWND.load(Ordering::Acquire);
    if raw != 0 {
        // SAFETY: as in `set_one_colour`.
        unsafe {
            let _ = PostMessageW(Some(HWND(raw as *mut _)), WM_REFRESH_ICON, WPARAM(0), LPARAM(0));
        }
    }
}

/// The menu's text for Stop sharing, while it's offered.
pub(super) fn sharing() -> Option<String> {
    SHARING.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// The tray's hidden window, which is there whether or not the icon shows.
pub(crate) fn window() -> Option<HWND> {
    let raw = TRAY_HWND.load(Ordering::Acquire);
    (raw != 0).then_some(HWND(raw as *mut _))
}

/// The main window, when it's up: the one the taskbar button is for.
pub(crate) fn main_window() -> Option<HWND> {
    find_own_window_by_title("NectarLink")
}

/// What the tray icon looks like: its size in pixels, the ink of the
/// one-colour glyph (`None`: the coloured tile), and whether it wears the
/// unread dot and the live mark.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct IconLook {
    pub(super) size: usize,
    ink: Option<[u8; 3]>,
    badge: bool,
    live: bool,
}

impl IconLook {
    /// The look for the taskbar as it is now. A high contrast theme gets the
    /// glyph in the theme's text colour, whichever style is picked.
    pub(super) fn current() -> Self {
        let ink = super::high_contrast_ink().or_else(|| ONE_COLOUR.load(Ordering::Acquire).then(taskbar_ink));
        IconLook {
            size: tray_icon_size(),
            ink,
            badge: BADGE.load(Ordering::Acquire),
            live: sharing().is_some(),
        }
    }
}

/// The small icon size at the scale of the monitor the taskbar is on. The
/// notification area draws icons at that monitor's scale, which isn't the
/// system scale the app started with once the user changes it or the
/// taskbar sits on another monitor; a bitmap of the wrong size is stretched
/// and comes out soft.
fn tray_icon_size() -> usize {
    // SAFETY: these only read window and monitor state; without a taskbar
    // window the primary monitor is used, and without its DPI, 96 (100%).
    let size = unsafe {
        let taskbar = FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null()).unwrap_or_default();
        let monitor = MonitorFromWindow(taskbar, MONITOR_DEFAULTTOPRIMARY);
        let (mut dpi_x, mut dpi_y) = (0u32, 0u32);
        let dpi = if GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y).is_ok() && dpi_x > 0
        {
            dpi_x
        } else {
            96
        };
        GetSystemMetricsForDpi(SM_CXSMICON, dpi)
    };
    size.clamp(16, 64) as usize
}

/// Rebuilds `ICON` if it would look different now or hasn't been created yet,
/// returning the previous `HICON` for the caller to destroy once unused.
fn replace_icon_if_needed() -> Option<HICON> {
    let look = IconLook::current();
    if ICON_LOOK.with(Cell::get) == Some(look) && !ICON.with(Cell::get).is_invalid() {
        return None;
    }
    Some(ICON.with(|i| i.replace(create_icon(look).unwrap_or_default())))
}

/// Ensures `ICON` is created and up to date before registering with the taskbar.
pub(super) fn ensure_current_icon() {
    if let Some(old) = replace_icon_if_needed()
        && !old.is_invalid()
    {
        // SAFETY: the icon is not currently registered with the taskbar.
        unsafe {
            let _ = DestroyIcon(old);
        }
    }
}

/// Redraws the icon if it would look different now: its style changed, the
/// taskbar went light or dark or into high contrast, or the scale changed.
pub(super) fn refresh_icon() {
    let raw = TRAY_HWND.load(Ordering::Acquire);
    if raw == 0 || !ICON_ADDED.with(Cell::get) {
        return;
    }
    let Some(old) = replace_icon_if_needed() else {
        return;
    };
    let hwnd = HWND(raw as *mut _);
    let mut data = icon_data(hwnd);
    data.uFlags = NIF_ICON;
    // SAFETY: data is fully initialized for this window's icon; the old icon
    // is ours and no longer shown once the new one is in.
    unsafe {
        let _ = Shell_NotifyIconW(NIM_MODIFY, &data);
        if !old.is_invalid() {
            let _ = DestroyIcon(old);
        }
    }
}

/// Builds an HICON from the mark rendered for `look`, and remembers the look.
pub(super) fn create_icon(look: IconLook) -> windows::core::Result<HICON> {
    let size = look.size;
    let mut rgba = match look.ink {
        Some(ink) => crate::mark::render_glyph(size, ink),
        None => crate::mark::render(size),
    };
    if look.badge {
        crate::mark::draw_badge_dot(&mut rgba, size);
    }
    if look.live {
        crate::mark::draw_live_mark(&mut rgba, size);
    }
    ICON_LOOK.with(|l| l.set(Some(look)));
    icon_from_rgba(&rgba, size)
}

/// The tray's icon size in pixels (16 to 64), at the scale of the monitor the
/// taskbar is on.
pub(crate) fn small_icon_size() -> usize {
    tray_icon_size()
}

/// The ink for a one-colour tray icon: black on a light taskbar, white on a dark one.
pub(crate) fn taskbar_ink() -> [u8; 3] {
    if super::taskbar_light() { [0x1c, 0x1b, 0x1f] } else { [0xff, 0xff, 0xff] }
}

/// An HICON from straight-alpha RGBA, `size`×`size`, row by row. The caller
/// destroys it.
pub(crate) fn icon_from_rgba(rgba: &[u8], size: usize) -> windows::core::Result<HICON> {
    debug_assert_eq!(rgba.len(), size * size * 4);
    // SAFETY: a top-down 32-bit DIB of `size`×`size`; we write exactly
    // size*size*4 bytes into its pixel buffer, then hand both bitmaps to
    // CreateIconIndirect, which copies them, and delete ours.
    unsafe {
        let header = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: size as i32,
            biHeight: -(size as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        };
        let info = BITMAPINFO { bmiHeader: header, ..Default::default() };
        let mut bits = std::ptr::null_mut();
        let color: HBITMAP = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0)?;
        let pixels = std::slice::from_raw_parts_mut(bits.cast::<u8>(), size * size * 4);
        for (dst, src) in pixels.as_chunks_mut::<4>().0.iter_mut().zip(rgba.as_chunks::<4>().0) {
            // RGBA → BGRA, straight alpha (what icons expect).
            *dst = [src[2], src[1], src[0], src[3]];
        }
        let mask = CreateBitmap(size as i32, size as i32, 1, 1, None);
        let icon = CreateIconIndirect(&ICONINFO {
            fIcon: true.into(),
            hbmMask: mask,
            hbmColor: color,
            ..Default::default()
        });
        let _ = DeleteObject(color.into());
        let _ = DeleteObject(mask.into());
        icon
    }
}
