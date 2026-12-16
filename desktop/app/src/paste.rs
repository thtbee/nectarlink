// SPDX-License-Identifier: GPL-3.0-or-later
//! Focusing the previous external window and pasting into it, shared by
//! Continuity Camera and double-clicking a clip on the Shelf (#1414).
//!
//! On Windows and Linux X11, the target window is captured before the Shelf
//! takes focus (or while it stays open without focus), then focused and sent
//! `Ctrl+V` (or `Shift+Insert` for terminal windows). On macOS, `Cmd+V` is
//! posted with CoreGraphics only when Accessibility permission is already
//! granted. Wayland falls back to copy-only.

use std::{
    sync::{
        Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use nectarlink_core::KeyMod;

/// Text clipboard snapshot captured before a Shelf paste so it can be restored
/// afterwards if nothing else touched the clipboard.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestorableClip {
    pub text: String,
    pub html: Option<String>,
    pub rtf: Option<String>,
}

/// Keyboard shortcut synthesized into the target window to paste.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PasteShortcut {
    CtrlV,
    ShiftInsert,
    CmdV,
}

/// Pure decision for whether a Shelf double-click can auto-paste into the
/// previously active window or should fall back to copy-only.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PasteDecision {
    Paste,
    CopyOnlyDisabled,
    CopyOnlyWayland,
    CopyOnlyNoAccessibility,
    CopyOnlyNoTarget,
}

/// Brief delay before focusing the target window so an unpinned Shelf finishes
/// dismissing first without racing activation.
const DISMISS_SETTLE: Duration = Duration::from_millis(25);

/// How long to wait after activating the target window before sending the
/// paste shortcut, matching Continuity Camera's proven settle delay.
const FOCUS_SETTLE: Duration = Duration::from_millis(65);

/// How long to wait after sending the paste shortcut before restoring the
/// previous clipboard, so asynchronous targets (browsers, editors) finish
/// reading our clip first.
const RESTORE_DELAY: Duration = Duration::from_millis(300);

/// Maximum time to wait for held modifier keys to be released before sending
/// a synthetic paste shortcut on Windows.
#[cfg(windows)]
const MODIFIER_RELEASE_WAIT: Duration = Duration::from_millis(500);

/// Last external window remembered when the Shelf opened or lost focus.
static SHELF_TARGET: Mutex<Option<(isize, String)>> = Mutex::new(None);

/// Monotonic generation for Shelf paste operations; prevents an older restore
/// timer from overwriting a newer paste.
static PASTE_GEN: AtomicU64 = AtomicU64::new(0);

/// Known Windows and Linux terminal window classes (matched case-insensitively).
const TERMINAL_CLASSES: &[&str] = &[
    "consolewindowclass",
    "cascadia_hosting_window_class",
    "mintty",
    "putty",
    "virtualconsoleclass",
    "xterm",
    "uxterm",
    "urxvt",
    "rxvt",
    "gnome-terminal",
    "gnome-terminal-server",
    "konsole",
    "alacritty",
    "kitty",
    "org.wezfurlong.wezterm",
    "wezterm",
    "foot",
    "tilix",
    "terminator",
    "xfce4-terminal",
    "mate-terminal",
    "lxterminal",
    "st-256color",
    "com.mitchellh.ghostty",
    "ghostty",
];

/// Known Windows and Linux terminal executables (base filename, case-insensitive,
/// with or without `.exe`).
const TERMINAL_EXES: &[&str] = &[
    "conhost",
    "cmd",
    "powershell",
    "pwsh",
    "windowsterminal",
    "mintty",
    "putty",
    "conemu",
    "conemu64",
    "alacritty",
    "wezterm-gui",
    "rio",
    "kitty",
    "tabby",
    "hyper",
    "xterm",
    "urxvt",
    "rxvt",
    "gnome-terminal",
    "gnome-terminal-server",
    "konsole",
    "foot",
    "tilix",
    "terminator",
    "xfce4-terminal",
    "mate-terminal",
    "lxterminal",
    "st",
    "ghostty",
];

fn normalize_exe_stem(raw: &str) -> String {
    let trimmed = raw.trim().trim_matches('"');
    let file_name = trimmed.rsplit(['\\', '/']).next().unwrap_or(trimmed);
    let lower = file_name.to_ascii_lowercase();
    lower.strip_suffix(".exe").unwrap_or(&lower).to_owned()
}

/// Whether `window_class` or `process_exe` belongs to a known terminal
/// emulator where `Shift+Insert` is safer than `Ctrl+V`.
#[must_use]
pub fn is_terminal_window(window_class: Option<&str>, process_exe: Option<&str>) -> bool {
    if let Some(class) = window_class {
        let lower = class.trim().to_ascii_lowercase();
        if !lower.is_empty() && TERMINAL_CLASSES.contains(&lower.as_str()) {
            return true;
        }
    }
    if let Some(exe) = process_exe {
        let stem = normalize_exe_stem(exe);
        if !stem.is_empty() && TERMINAL_EXES.contains(&stem.as_str()) {
            return true;
        }
    }
    false
}

/// Chooses the paste keystroke for `os` (`std::env::consts::OS`) and target
/// window identity.
#[must_use]
pub fn paste_shortcut_for_target(
    os: &str,
    window_class: Option<&str>,
    process_exe: Option<&str>,
) -> PasteShortcut {
    if os == "macos" {
        return PasteShortcut::CmdV;
    }
    if is_terminal_window(window_class, process_exe) {
        PasteShortcut::ShiftInsert
    } else {
        PasteShortcut::CtrlV
    }
}

/// Decides whether a Shelf double-click can auto-paste on `os` given the
/// current setting, display server, macOS Accessibility permission, and target
/// window availability.
#[must_use]
pub fn decide_shelf_paste(
    enabled: bool,
    os: &str,
    is_wayland: bool,
    mac_accessible: bool,
    has_target: bool,
) -> PasteDecision {
    if !enabled {
        return PasteDecision::CopyOnlyDisabled;
    }
    if os == "linux" && is_wayland {
        return PasteDecision::CopyOnlyWayland;
    }
    if os == "macos" && !mac_accessible {
        return PasteDecision::CopyOnlyNoAccessibility;
    }
    if !has_target {
        return PasteDecision::CopyOnlyNoTarget;
    }
    PasteDecision::Paste
}

/// Whether the previous clipboard should be restored after a Shelf paste.
/// Restores only when the paste actually ran, a safe previous snapshot exists,
/// no newer Shelf paste started meanwhile, and the clipboard sequence number
/// still matches our copy.
#[must_use]
pub fn should_restore_clipboard(
    pasted: bool,
    has_previous: bool,
    generation_matches: bool,
    sequence_matches: bool,
) -> bool {
    pasted && has_previous && generation_matches && sequence_matches
}

/// Records the currently active external window as the Shelf's paste target.
/// Call right before the Shelf opens (before it takes focus) and whenever a
/// pinned Shelf loses focus to another window.
pub fn capture_shelf_target() {
    if let Some(target) = crate::platform::tray::snapshot_target_window() {
        *SHELF_TARGET.lock().unwrap_or_else(|e| e.into_inner()) = Some(target);
    }
}

/// Clears any remembered Shelf paste target when the Shelf closes.
pub fn clear_shelf_target() {
    *SHELF_TARGET.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// Returns the best live external target window for a Shelf paste: prefers a
/// fresh external foreground window (e.g., when the Shelf is open without
/// focus), falling back to the remembered target if it is still alive.
pub fn resolve_shelf_target() -> Option<(isize, String)> {
    if let Some(live) = crate::platform::tray::snapshot_target_window()
        && crate::platform::tray::is_window_alive_and_visible(live.0)
    {
        return Some(live);
    }
    let remembered = SHELF_TARGET.lock().unwrap_or_else(|e| e.into_inner()).clone()?;
    if crate::platform::tray::is_window_alive_and_visible(remembered.0) { Some(remembered) } else { None }
}

fn is_wayland_session() -> bool {
    #[cfg(target_os = "linux")]
    {
        crate::platform::tray::is_wayland_session()
    }
    #[cfg(not(target_os = "linux"))]
    {
        false
    }
}

fn mac_accessibility_granted() -> bool {
    #[cfg(target_os = "macos")]
    {
        crate::platform::input::accessibility_granted()
    }
    #[cfg(not(target_os = "macos"))]
    {
        true
    }
}

/// Sends the chosen paste shortcut to the currently focused window.
fn send_paste_shortcut(hwnd: isize, shortcut: PasteShortcut) -> bool {
    match shortcut {
        PasteShortcut::CtrlV => {
            crate::platform::input::press_key("paste", &[]);
            crate::platform::tray::send_paste_fallback_if_not_foreground(hwnd);
            true
        }
        PasteShortcut::ShiftInsert => {
            crate::platform::input::press_key("insert", &[KeyMod::Shift]);
            true
        }
        PasteShortcut::CmdV => {
            #[cfg(target_os = "macos")]
            {
                crate::platform::input::send_cmd_v()
            }
            #[cfg(not(target_os = "macos"))]
            {
                let _ = hwnd;
                false
            }
        }
    }
}

/// Focuses `hwnd` and pastes into it on a background thread. Shared by
/// Continuity Camera (`continuity_camera.rs`).
pub fn spawn_focus_and_paste(hwnd: isize) {
    let _ = std::thread::Builder::new().name("continuity-paste".into()).spawn(move || {
        if crate::platform::tray::focus_window(hwnd) {
            std::thread::sleep(FOCUS_SETTLE);
            if crate::platform::tray::is_window_alive_and_visible(hwnd) {
                let (class, exe) = crate::platform::tray::target_window_identity(hwnd);
                let shortcut =
                    paste_shortcut_for_target(std::env::consts::OS, class.as_deref(), exe.as_deref());
                let _ = send_paste_shortcut(hwnd, shortcut);
            }
        }
    });
}

/// Attempts to focus the Shelf's target window and paste the clip that was
/// just copied to the clipboard, then safely restores `previous` after a short
/// delay if the clipboard still holds our copy (`copied_mark`).
///
/// Returns `true` if the paste was scheduled, or `false` if this platform or
/// current state falls back to copy-only (in which case `previous` is not
/// restored so the user can paste manually).
pub fn spawn_shelf_paste(enabled: bool, previous: Option<RestorableClip>, copied_mark: Option<u64>) -> bool {
    let target = resolve_shelf_target();
    let decision = decide_shelf_paste(
        enabled,
        std::env::consts::OS,
        is_wayland_session(),
        mac_accessibility_granted(),
        target.is_some(),
    );
    if decision != PasteDecision::Paste {
        return false;
    }
    let Some((hwnd, _title)) = target else { return false };
    let my_gen = PASTE_GEN.fetch_add(1, Ordering::AcqRel) + 1;
    let spawned = std::thread::Builder::new().name("shelf-paste".into()).spawn(move || {
        std::thread::sleep(DISMISS_SETTLE);
        #[cfg(windows)]
        {
            let _ = crate::platform::input::wait_for_modifiers_released(MODIFIER_RELEASE_WAIT);
        }
        if !crate::platform::tray::focus_window(hwnd) {
            return;
        }
        std::thread::sleep(FOCUS_SETTLE);
        if !crate::platform::tray::is_window_alive_and_visible(hwnd) {
            return;
        }
        let (class, exe) = crate::platform::tray::target_window_identity(hwnd);
        let shortcut = paste_shortcut_for_target(std::env::consts::OS, class.as_deref(), exe.as_deref());
        let pasted = send_paste_shortcut(hwnd, shortcut);

        let (Some(prev), Some(mark)) = (previous, copied_mark) else {
            return;
        };
        if !pasted {
            return;
        }
        std::thread::sleep(RESTORE_DELAY);
        let same_gen = PASTE_GEN.load(Ordering::Acquire) == my_gen;
        let current_seq = crate::platform::clipboard::sequence_number();
        let seq_matches = current_seq == Some(mark);
        if should_restore_clipboard(pasted, true, same_gen, seq_matches) {
            let _ = crate::platform::clipboard::restore_if_unchanged(&prev, mark);
        }
    });
    spawned.is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terminal_detection_identifies_windows_and_linux_terminals() {
        assert!(is_terminal_window(Some("ConsoleWindowClass"), None));
        assert!(is_terminal_window(Some("CASCADIA_HOSTING_WINDOW_CLASS"), None));
        assert!(is_terminal_window(Some("mintty"), None));
        assert!(is_terminal_window(Some("PuTTY"), None));
        assert!(is_terminal_window(None, Some(r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe")));
        assert!(is_terminal_window(None, Some("WindowsTerminal.exe")));
        assert!(is_terminal_window(None, Some("pwsh.exe")));
        assert!(is_terminal_window(None, Some("alacritty")));
        assert!(is_terminal_window(Some("org.wezfurlong.wezterm"), None));
        assert!(is_terminal_window(Some("konsole"), None));
        assert!(is_terminal_window(Some("kitty"), None));

        assert!(!is_terminal_window(Some("Notepad"), Some("notepad.exe")));
        assert!(!is_terminal_window(Some("Chrome_WidgetWin_1"), Some("chrome.exe")));
        assert!(!is_terminal_window(None, None));
        assert!(!is_terminal_window(Some(""), Some("")));
    }

    #[test]
    fn paste_shortcut_picks_platform_and_terminal_combo() {
        assert_eq!(
            paste_shortcut_for_target("windows", Some("Notepad"), Some("notepad.exe")),
            PasteShortcut::CtrlV
        );
        assert_eq!(
            paste_shortcut_for_target("windows", Some("ConsoleWindowClass"), Some("cmd.exe")),
            PasteShortcut::ShiftInsert
        );
        assert_eq!(
            paste_shortcut_for_target("windows", Some("Chrome_WidgetWin_1"), Some("WindowsTerminal.exe")),
            PasteShortcut::ShiftInsert
        );
        assert_eq!(
            paste_shortcut_for_target("linux", Some("firefox"), Some("firefox")),
            PasteShortcut::CtrlV
        );
        assert_eq!(paste_shortcut_for_target("linux", Some("Alacritty"), None), PasteShortcut::ShiftInsert);
        assert_eq!(
            paste_shortcut_for_target("macos", Some("Terminal"), Some("Terminal")),
            PasteShortcut::CmdV
        );
    }

    #[test]
    fn shelf_paste_decision_respects_setting_platform_and_target() {
        assert_eq!(decide_shelf_paste(false, "windows", false, true, true), PasteDecision::CopyOnlyDisabled);
        assert_eq!(decide_shelf_paste(true, "linux", true, true, true), PasteDecision::CopyOnlyWayland);
        assert_eq!(
            decide_shelf_paste(true, "macos", false, false, true),
            PasteDecision::CopyOnlyNoAccessibility
        );
        assert_eq!(decide_shelf_paste(true, "windows", false, true, false), PasteDecision::CopyOnlyNoTarget);
        assert_eq!(decide_shelf_paste(true, "windows", false, true, true), PasteDecision::Paste);
        assert_eq!(decide_shelf_paste(true, "linux", false, true, true), PasteDecision::Paste);
        assert_eq!(decide_shelf_paste(true, "macos", false, true, true), PasteDecision::Paste);
    }

    #[test]
    fn restore_clipboard_requires_paste_snapshot_generation_and_sequence_match() {
        assert!(should_restore_clipboard(true, true, true, true));
        assert!(!should_restore_clipboard(false, true, true, true));
        assert!(!should_restore_clipboard(true, false, true, true));
        assert!(!should_restore_clipboard(true, true, false, true));
        assert!(!should_restore_clipboard(true, true, true, false));
    }
}
