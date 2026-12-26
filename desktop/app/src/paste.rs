// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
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

use crate::i18n::tr;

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

/// Monotonic generation for Shelf paste operations; prevents an older paste or
/// restore thread from racing or overwriting a newer paste.
static PASTE_GEN: AtomicU64 = AtomicU64::new(0);

/// Original clipboard snapshot waiting to be restored by the active Shelf paste.
/// Preserved across rapid back-to-back Shelf pastes so the second paste doesn't
/// snapshot the first paste's temporary clip as the "original" clipboard.
#[derive(Debug, Clone, PartialEq, Eq)]
struct PendingRestore {
    generation: u64,
    copied_mark: u64,
    original: RestorableClip,
}

static PENDING_RESTORE: Mutex<Option<PendingRestore>> = Mutex::new(None);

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

/// Whether an in-flight Shelf paste thread is still the latest paste request.
#[must_use]
fn is_current_generation(current_gen: u64, my_gen: u64) -> bool {
    current_gen == my_gen
}

/// Whether an in-flight Shelf paste thread should proceed to focus or send its
/// paste shortcut. Aborts if a newer paste superseded it or if the clipboard
/// sequence number already moved off `copied_mark` (for example while a second
/// `copy_clipboard_history` is still writing a new clip before bumping
/// `PASTE_GEN`).
#[must_use]
fn should_send_paste(generation_matches: bool, copied_mark: Option<u64>, current_seq: Option<u64>) -> bool {
    generation_matches && copied_mark.is_none_or(|mark| current_seq == Some(mark))
}

/// Whether the clip copied for a Shelf paste is still on the clipboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Held {
    /// It is, with the clipboard's mark from now on.
    Ours(Option<u64>),
    /// A newer paste took over: it pastes instead.
    Superseded,
    /// The clipboard changed, and it can't be told to still hold the clip.
    Changed,
}

/// Like [`should_send_paste`], but a clipboard that changed since the copy
/// still counts as ours when it holds the same text (`copied`): a clipboard
/// manager may take the clipboard over, or write it again, right after a copy.
/// `now` reads the clipboard, and only when it changed.
fn still_held(
    generation_matches: bool,
    mark: Option<u64>,
    current_seq: Option<u64>,
    copied: Option<&RestorableClip>,
    now: impl FnOnce() -> Option<RestorableClip>,
) -> Held {
    if !generation_matches {
        return Held::Superseded;
    }
    if should_send_paste(true, mark, current_seq) {
        return Held::Ours(mark);
    }
    match (copied, current_seq) {
        (Some(copied), Some(seq)) if now().is_some_and(|clip| clip.text == copied.text) => {
            Held::Ours(Some(seq))
        }
        _ => Held::Changed,
    }
}

fn resolve_previous_clip_from(
    pending: Option<&PendingRestore>,
    current_seq: Option<u64>,
    snapshot: impl FnOnce() -> Option<RestorableClip>,
) -> Option<RestorableClip> {
    if let (Some(entry), Some(seq)) = (pending, current_seq)
        && entry.copied_mark == seq
    {
        return Some(entry.original.clone());
    }
    snapshot()
}

/// Returns the original clipboard to restore after a Shelf paste. If a prior
/// Shelf paste's temporary clip is still on the clipboard (`current_seq`
/// matches its mark), reuses the preserved original snapshot instead of
/// snapshotting the temporary clip.
pub fn resolve_previous_clip(
    current_seq: Option<u64>,
    snapshot: impl FnOnce() -> Option<RestorableClip>,
) -> Option<RestorableClip> {
    let pending = PENDING_RESTORE.lock().unwrap_or_else(|e| e.into_inner()).clone();
    resolve_previous_clip_from(pending.as_ref(), current_seq, snapshot)
}

fn set_pending_restore(slot: &mut Option<PendingRestore>, entry: Option<PendingRestore>) {
    *slot = entry;
}

/// Moves the pending restore's mark to `mark` while paste `my_gen` still owns
/// it, so a quick second paste still finds the clipboard from before the first.
fn move_pending_mark(my_gen: u64, mark: Option<u64>) {
    let mut slot = PENDING_RESTORE.lock().unwrap_or_else(|e| e.into_inner());
    if let (Some(entry), Some(mark)) = (slot.as_mut(), mark)
        && entry.generation == my_gen
    {
        entry.copied_mark = mark;
    }
}

fn clear_pending_restore_if_gen(slot: &mut Option<PendingRestore>, my_gen: u64) {
    if slot.as_ref().is_some_and(|entry| entry.generation == my_gen) {
        *slot = None;
    }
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

/// Sends the chosen paste shortcut to `hwnd`, which was just brought to the
/// front. False when it couldn't be: the clip would land in another app.
fn send_paste_shortcut(hwnd: isize, shortcut: PasteShortcut) -> bool {
    // Windows doesn't always let another window be put in front.
    #[cfg(windows)]
    if !crate::platform::tray::is_in_front(hwnd) {
        tracing::info!("the window to paste into didn't come to the front");
        return false;
    }
    match shortcut {
        PasteShortcut::CtrlV => {
            crate::platform::input::press_key("paste", &[]);
            #[cfg(not(windows))]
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

/// Focuses `hwnd` and pastes into it on a background thread, then tells `done`
/// whether it did. For Take photo with phone (`continuity_camera.rs`).
pub fn spawn_focus_and_paste(hwnd: isize, done: impl FnOnce(bool) + Send + 'static) {
    nectarlink_core::threads::spawn("photo-paste", move || {
        if !crate::platform::tray::focus_window(hwnd) {
            return done(false);
        }
        std::thread::sleep(FOCUS_SETTLE);
        if !crate::platform::tray::is_window_alive_and_visible(hwnd) {
            return done(false);
        }
        let (class, exe) = crate::platform::tray::target_window_identity(hwnd);
        let shortcut = paste_shortcut_for_target(std::env::consts::OS, class.as_deref(), exe.as_deref());
        done(send_paste_shortcut(hwnd, shortcut));
    });
}

/// Attempts to focus the Shelf's target window and paste the clip that was
/// just copied to the clipboard, then safely restores `previous` after a short
/// delay if the clipboard still holds our copy (`copied_mark`).
///
/// `copied` is the text that was copied, when it is text: a clipboard that
/// changed since but still holds it is pasted from all the same. When the
/// paste can't go ahead because the clipboard changed, the app says it was
/// copied, since the Shelf was told it pasted.
///
/// Returns `true` if the paste was scheduled, or `false` if this platform or
/// current state falls back to copy-only (in which case `previous` is not
/// restored so the user can paste manually).
pub fn spawn_shelf_paste(
    enabled: bool,
    previous: Option<RestorableClip>,
    copied_mark: Option<u64>,
    copied: Option<RestorableClip>,
) -> bool {
    let target = resolve_shelf_target();
    let decision = decide_shelf_paste(
        enabled,
        std::env::consts::OS,
        is_wayland_session(),
        mac_accessibility_granted(),
        target.is_some(),
    );
    if decision != PasteDecision::Paste {
        let mut slot = PENDING_RESTORE.lock().unwrap_or_else(|e| e.into_inner());
        PASTE_GEN.fetch_add(1, Ordering::AcqRel);
        set_pending_restore(&mut slot, None);
        return false;
    }
    let Some((hwnd, _title)) = target else { return false };
    let my_gen = {
        let mut slot = PENDING_RESTORE.lock().unwrap_or_else(|e| e.into_inner());
        let next_gen = PASTE_GEN.fetch_add(1, Ordering::AcqRel) + 1;
        let pending = match (previous.as_ref(), copied_mark) {
            (Some(prev), Some(mark)) => {
                Some(PendingRestore { generation: next_gen, copied_mark: mark, original: prev.clone() })
            }
            _ => None,
        };
        set_pending_restore(&mut slot, pending);
        next_gen
    };

    struct ClearPendingOnDrop(u64);
    impl Drop for ClearPendingOnDrop {
        fn drop(&mut self) {
            clear_pending_restore_if_gen(
                &mut PENDING_RESTORE.lock().unwrap_or_else(|e| e.into_inner()),
                self.0,
            );
        }
    }

    let spawned = std::thread::Builder::new().name("shelf-paste".into()).spawn(move || {
        let _clear = ClearPendingOnDrop(my_gen);
        std::thread::sleep(DISMISS_SETTLE);
        #[cfg(windows)]
        {
            let _ = crate::platform::input::wait_for_modifiers_released(MODIFIER_RELEASE_WAIT);
        }
        let mut copied_mark = copied_mark;
        // Whether the clip is still on the clipboard; the mark follows it when
        // something touched the clipboard without changing it.
        let mut held = || {
            let held = still_held(
                is_current_generation(PASTE_GEN.load(Ordering::Acquire), my_gen),
                copied_mark,
                crate::platform::clipboard::sequence_number(),
                copied.as_ref(),
                crate::platform::clipboard::snapshot_for_restore,
            );
            match held {
                Held::Ours(mark) => {
                    if mark != copied_mark {
                        copied_mark = mark;
                        move_pending_mark(my_gen, mark);
                    }
                    true
                }
                Held::Superseded => false,
                Held::Changed => {
                    crate::bridge::app::show_message(tr!("Clipboard", "Copied to clipboard"));
                    false
                }
            }
        };
        if !held() {
            return;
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
        if !held() {
            return;
        }
        let pasted = send_paste_shortcut(hwnd, shortcut);
        // The Shelf was told it pasted: the clip stays for Ctrl+V.
        #[cfg(windows)]
        if !pasted {
            crate::bridge::app::show_message(tr!("Clipboard", "Copied to clipboard"));
        }

        let (Some(prev), Some(mark)) = (previous, copied_mark) else {
            return;
        };
        if !pasted {
            return;
        }
        std::thread::sleep(RESTORE_DELAY);
        let same_gen = is_current_generation(PASTE_GEN.load(Ordering::Acquire), my_gen);
        let current_seq = crate::platform::clipboard::sequence_number();
        let seq_matches = current_seq == Some(mark);
        if should_restore_clipboard(pasted, true, same_gen, seq_matches) {
            let _ = crate::platform::clipboard::restore_if_unchanged(&prev, mark);
        }
    });
    if spawned.is_err() {
        clear_pending_restore_if_gen(&mut PENDING_RESTORE.lock().unwrap_or_else(|e| e.into_inner()), my_gen);
    }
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

    #[test]
    fn rapid_shelf_paste_preserves_original_clipboard_and_supersedes_older_generation() {
        let original = RestorableClip { text: "original".into(), html: None, rtf: None };
        let external = RestorableClip { text: "external".into(), html: None, rtf: None };
        let pending = PendingRestore { generation: 1, copied_mark: 11, original: original.clone() };

        // While the temporary paste clip (seq 11) is still on the clipboard, a second
        // paste carries forward the original snapshot instead of reading the temporary clip.
        let mut snapshotted = false;
        let carried = resolve_previous_clip_from(Some(&pending), Some(11), || {
            snapshotted = true;
            Some(external.clone())
        });
        assert_eq!(carried, Some(original.clone()));
        assert!(!snapshotted);

        // If an external copy changed the clipboard (seq 12 != 11), take a fresh snapshot.
        let fresh = resolve_previous_clip_from(Some(&pending), Some(12), || {
            snapshotted = true;
            Some(external.clone())
        });
        assert_eq!(fresh, Some(external));
        assert!(snapshotted);

        // Double-clicking the live clip while a temporary clip is still pending
        // restore carries the original clipboard forward without taking a new snapshot.
        assert_eq!(resolve_previous_clip_from(Some(&pending), Some(11), || None), Some(original.clone()));
        assert_eq!(resolve_previous_clip_from(Some(&pending), Some(12), || None), None);

        // Generation and sequence checks stop superseded or stale paste threads before
        // focusing or sending the paste shortcut, and older threads cannot clear a newer slot.
        assert!(is_current_generation(2, 2));
        assert!(!is_current_generation(2, 1));
        assert!(should_send_paste(true, Some(11), Some(11)));
        assert!(!should_send_paste(true, Some(11), Some(12)));
        assert!(!should_send_paste(false, Some(11), Some(11)));
        assert!(should_send_paste(true, None, None));
        let mut slot = Some(PendingRestore { generation: 2, copied_mark: 12, original });
        clear_pending_restore_if_gen(&mut slot, 1);
        assert!(slot.is_some());
        clear_pending_restore_if_gen(&mut slot, 2);
        assert!(slot.is_none());
    }

    #[test]
    fn a_clipboard_touched_but_still_holding_the_clip_still_pastes() {
        let clip = |text: &str| RestorableClip { text: text.to_owned(), html: None, rtf: None };
        let copied = clip("from the Shelf");
        let never = || -> Option<RestorableClip> { panic!("the clipboard is only read when it changed") };
        // Unchanged: pasted, no read.
        assert_eq!(still_held(true, Some(11), Some(11), Some(&copied), never), Held::Ours(Some(11)));
        assert_eq!(still_held(true, None, None, None, never), Held::Ours(None));
        // A newer paste took over: it pastes, this one says nothing.
        assert_eq!(still_held(false, Some(11), Some(11), Some(&copied), never), Held::Superseded);
        // A clipboard manager wrote the same text again: pasted, from its new mark.
        let same = || Some(clip("from the Shelf"));
        assert_eq!(still_held(true, Some(11), Some(12), Some(&copied), same), Held::Ours(Some(12)));
        // Something else is on it now, or an image whose text can't be compared.
        assert_eq!(
            still_held(true, Some(11), Some(12), Some(&copied), || Some(clip("other"))),
            Held::Changed
        );
        assert_eq!(still_held(true, Some(11), Some(12), Some(&copied), || None), Held::Changed);
        assert_eq!(still_held(true, Some(11), Some(12), None, same), Held::Changed);
        assert_eq!(still_held(true, Some(11), None, Some(&copied), same), Held::Changed);
    }
}
