// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Opening links, locking, sleeping and hibernating the PC.

#![allow(unsafe_code)]

use std::{path::Path, time::Duration};

use windows::{
    Win32::{
        Foundation::{LPARAM, WPARAM},
        System::{
            Power::{GetPwrCapabilities, SYSTEM_POWER_CAPABILITIES, SetSuspendState},
            Registry::{
                HKEY, HKEY_CLASSES_ROOT, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, RegCloseKey,
                RegOpenKeyExW, RegQueryValueExW,
            },
            Shutdown::LockWorkStation,
        },
        UI::{
            Shell::ShellExecuteW,
            WindowsAndMessaging::{
                HWND_BROADCAST, PostMessageW, SC_MONITORPOWER, SW_SHOWNORMAL, WM_SYSCOMMAND,
            },
        },
    },
    core::{HSTRING, w},
};

use super::limited::{Limited, Unanswered};

pub use super::recycle::recycle_file;

/// Looking for a folder's window asks every Explorer window, and one that hangs
/// (its network drive is gone) doesn't answer: a new window opens after this.
static LOOKUPS: Limited = Limited::new("find-folder", Duration::from_millis(500));
/// Explorer opens a folder and selects files in it. It can be busy with a slow
/// drive; what's opened after it waits no longer than this.
static SELECTIONS: Limited = Limited::new("select-files", Duration::from_secs(2));

/// Opens a link in the default browser.
pub fn open_url(url: &str) -> Result<(), String> {
    // SAFETY: plain ShellExecute with valid strings; the result is a
    // pseudo-handle that's only compared.
    let result = unsafe { ShellExecuteW(None, w!("open"), &HSTRING::from(url), None, None, SW_SHOWNORMAL) };
    // Values above 32 mean success.
    if result.0 as isize > 32 { Ok(()) } else { Err(format!("ShellExecute returned {}", result.0 as isize)) }
}

fn mailto_uri(email: &str) -> Result<String, String> {
    let trimmed = email.trim();
    if trimmed.is_empty() {
        return Err("empty email address".into());
    }
    let addr =
        trimmed.get(..7).filter(|p| p.eq_ignore_ascii_case("mailto:")).map_or(trimmed, |_| &trimmed[7..]);
    let lower = addr.to_ascii_lowercase();
    if addr.is_empty()
        || addr.starts_with('-')
        || !addr.contains('@')
        || addr.contains(['?', '&'])
        || addr.chars().any(|c| c.is_whitespace() || c.is_control())
        || lower.contains("%0a")
        || lower.contains("%0d")
    {
        return Err("invalid email address".into());
    }
    Ok(format!("mailto:{addr}"))
}

/// Opens a `mailto:` link in the default mail client.
pub fn open_mailto(email: &str) -> Result<(), String> {
    let uri = mailto_uri(email)?;
    open_url(&uri)
}

/// Opens a street address in the registered Windows maps handler if one is
/// installed, or in the default browser via a maps web URL otherwise
/// (Windows 11 deprecated the built-in Maps app, so `bingmaps:` / `ms-maps:`
/// are only used when an active handler is registered).
pub fn open_maps(address: &str) -> Result<(), String> {
    let trimmed = address.trim();
    if trimmed.is_empty() {
        return Err("empty address".into());
    }
    for scheme in ["bingmaps", "ms-maps"] {
        if is_url_scheme_registered(scheme) {
            let uri = format!("{scheme}:?where={}", nectarlink_core::clip_kind::percent_encode(trimmed));
            if open_url(&uri).is_ok() {
                return Ok(());
            }
        }
    }
    open_url(&nectarlink_core::maps_web_url(trimmed))
}

/// Returns `true` if `scheme` has an installed classic command handler or the
/// user's chosen `ProgId` (`UserChoiceLatest` or `UserChoice`) is registered
/// under `HKEY_CLASSES_ROOT`.
pub fn is_url_scheme_registered(scheme: &str) -> bool {
    let scheme = scheme.trim();
    if scheme.is_empty() || scheme.contains('\\') {
        return false;
    }
    // 1. Classic handler: HKCR\<scheme> has "URL Protocol" and shell\open\command exists.
    if key_has_value(HKEY_CLASSES_ROOT, scheme, "URL Protocol")
        && key_exists(HKEY_CLASSES_ROOT, &format!(r"{scheme}\shell\open\command"))
    {
        return true;
    }
    // 2. The user's chosen handler: its ProgId is registered in HKCR. Newer
    // Windows 11 builds keep the choice under UserChoiceLatest\ProgId and may
    // leave an old one in UserChoice, so both are read.
    let assoc = format!(r"Software\Microsoft\Windows\Shell\Associations\UrlAssociations\{scheme}");
    [
        format!(r"{assoc}\UserChoiceLatest\ProgId"),
        format!(r"{assoc}\UserChoiceLatest"),
        format!(r"{assoc}\UserChoice"),
    ]
    .iter()
    .filter_map(|path| read_reg_sz(HKEY_CURRENT_USER, path, "ProgId"))
    .any(|prog_id| !prog_id.is_empty() && key_exists(HKEY_CLASSES_ROOT, &prog_id))
}

pub(super) fn key_exists(root: HKEY, subkey: &str) -> bool {
    let mut key = HKEY::default();
    // SAFETY: read-only RegOpenKeyExW; closed immediately on success.
    let status = unsafe { RegOpenKeyExW(root, &HSTRING::from(subkey), None, KEY_READ, &mut key) };
    if status.is_ok() {
        unsafe {
            let _ = RegCloseKey(key);
        }
        true
    } else {
        false
    }
}

fn key_has_value(root: HKEY, subkey: &str, value_name: &str) -> bool {
    let mut key = HKEY::default();
    // SAFETY: read-only RegOpenKeyExW + RegQueryValueExW; key closed below.
    if unsafe { RegOpenKeyExW(root, &HSTRING::from(subkey), None, KEY_READ, &mut key) }.is_err() {
        return false;
    }
    let exists = unsafe { RegQueryValueExW(key, &HSTRING::from(value_name), None, None, None, None) }.is_ok();
    unsafe {
        let _ = RegCloseKey(key);
    }
    exists
}

pub(super) fn read_reg_sz(root: HKEY, subkey: &str, value_name: &str) -> Option<String> {
    let mut key = HKEY::default();
    // SAFETY: read-only RegOpenKeyExW + RegQueryValueExW; key closed below.
    if unsafe { RegOpenKeyExW(root, &HSTRING::from(subkey), None, KEY_READ, &mut key) }.is_err() {
        return None;
    }
    let val_h = HSTRING::from(value_name);
    let mut size: u32 = 0;
    let status = unsafe { RegQueryValueExW(key, &val_h, None, None, None, Some(&mut size)) };
    if status.is_err() || size < 2 {
        unsafe {
            let _ = RegCloseKey(key);
        }
        return None;
    }
    let mut buf = vec![0u16; (size as usize).div_ceil(2)];
    let mut byte_len = (buf.len() * 2) as u32;
    let status = unsafe {
        RegQueryValueExW(key, &val_h, None, None, Some(buf.as_mut_ptr().cast::<u8>()), Some(&mut byte_len))
    };
    unsafe {
        let _ = RegCloseKey(key);
    }
    if status.is_err() {
        return None;
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Some(String::from_utf16_lossy(&buf[..len]))
}

/// Starts a program with arguments (Windows asks for permission when it
/// needs administrator rights).
pub fn run(program: &std::path::Path, arguments: &str) -> Result<(), String> {
    // SAFETY: as in `open_url`.
    let result = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            &HSTRING::from(program.as_os_str()),
            &HSTRING::from(arguments),
            None,
            SW_SHOWNORMAL,
        )
    };
    if result.0 as isize > 32 { Ok(()) } else { Err(format!("ShellExecute returned {}", result.0 as isize)) }
}

/// Where Windows keeps "Remove Lock Computer" (`DisableLockWorkstation`),
/// for the user and for the whole PC.
const SYSTEM_POLICIES: &str = r"Software\Microsoft\Windows\CurrentVersion\Policies\System";

/// Locks the PC (shows the sign-in screen), and checks that it did (#1160).
///
/// `LockWorkStation` only starts the lock: it can succeed and leave the PC
/// unlocked, for a process that isn't on the interactive desktop or when
/// something refuses it. So the session's lock state is watched, and a lock
/// that doesn't happen is tried once more from a process of its own
/// (`rundll32`) before it's reported as failed. A policy that turns locking
/// off is respected, not worked around.
pub fn lock() -> Result<(), String> {
    if lock_turned_off(
        super::reg_dword(HKEY_CURRENT_USER, SYSTEM_POLICIES, "DisableLockWorkstation"),
        super::reg_dword(HKEY_LOCAL_MACHINE, SYSTEM_POLICIES, "DisableLockWorkstation"),
    ) {
        tracing::warn!("not locking: a policy turns locking off (DisableLockWorkstation)");
        return Err("locking is turned off on this PC".into());
    }
    let mut here = || {
        // SAFETY: no arguments.
        unsafe { LockWorkStation() }.map_err(|e| {
            tracing::warn!(code = %format!("{:#010x}", e.code().0), "LockWorkStation failed");
            e.to_string()
        })
    };
    let mut own_process = lock_in_own_process;
    let mut ways: [crate::lock_check::LockWay; 2] = [("in_app", &mut here), ("rundll32", &mut own_process)];
    crate::lock_check::lock_and_check(
        &mut ways,
        "Windows didn't lock",
        super::unlock::this_session_lock_state,
        std::thread::sleep,
    )
}

/// Whether "Remove Lock Computer" is on, for the user or for the PC.
fn lock_turned_off(user: Option<u32>, machine: Option<u32>) -> bool {
    user.is_some_and(|v| v != 0) || machine.is_some_and(|v| v != 0)
}

/// Windows' own programs' folder.
fn system32() -> std::path::PathBuf {
    super::admin_folder::windows_dir().unwrap_or_else(|| "C:\\Windows".into()).join("System32")
}

/// `LockWorkStation` from a new process on the interactive desktop.
fn lock_in_own_process() -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    match std::process::Command::new(system32().join("rundll32.exe"))
        .arg("user32.dll,LockWorkStation")
        .creation_flags(CREATE_NO_WINDOW)
        .status()
    {
        Ok(status) if status.success() => Ok(()),
        Ok(status) => {
            let code = status.code().unwrap_or(-1);
            tracing::warn!(code, "rundll32 couldn't lock");
            Err(format!("rundll32 exited with {code}"))
        }
        Err(error) => {
            tracing::warn!(%error, "couldn't run rundll32 to lock");
            Err(format!("rundll32: {error}"))
        }
    }
}

/// Puts the PC to sleep (not hibernate; wake events stay allowed).
///
/// Most laptops now sleep the Modern Standby way, without S3, where
/// `SetSuspendState` does nothing (#542). There, as with the power button,
/// the screen goes off and Windows takes the PC into standby.
pub fn sleep() -> Result<(), String> {
    if modern_standby() {
        return screen_off();
    }
    // SAFETY: plain arguments.
    if unsafe { SetSuspendState(0, 0, 0) } != 0 {
        Ok(())
    } else {
        tracing::warn!("SetSuspendState failed; turning the screen off instead");
        screen_off()
    }
}

/// Whether the PC sleeps as Modern Standby (S0 low power idle) and has no S3.
fn modern_standby() -> bool {
    let mut caps = SYSTEM_POWER_CAPABILITIES::default();
    // SAFETY: GetPwrCapabilities fills the struct it's given.
    let read = unsafe { GetPwrCapabilities(&mut caps) };
    read != 0 && caps.AoAc != 0 && caps.SystemS3 == 0
}

/// Turns the screens off (`SC_MONITORPOWER`); the mouse or keyboard turns
/// them back on. On a Modern Standby PC this starts standby, which is why
/// [`sleep`] uses it there and phones are offered it only elsewhere
/// ([`can_screen_off`]).
pub fn screen_off() -> Result<(), String> {
    // 2 is "off". Posted, not sent: a broadcast send waits on every window.
    // SAFETY: a plain message post.
    unsafe { PostMessageW(Some(HWND_BROADCAST), WM_SYSCOMMAND, WPARAM(SC_MONITORPOWER as usize), LPARAM(2)) }
        .map_err(|e| e.to_string())
}

/// Whether turning the screens off leaves the rest of the PC running: not on
/// a Modern Standby PC, where it starts standby.
pub fn can_screen_off() -> bool {
    !modern_standby()
}

/// Hibernates the PC (#355).
pub fn hibernate() -> Result<(), String> {
    // SAFETY: plain arguments.
    if unsafe { SetSuspendState(1, 0, 0) } != 0 { Ok(()) } else { Err("SetSuspendState failed".into()) }
}

/// Shuts the PC down the way Start's Shut down does (D372). Not forced: an
/// app with unsaved work can still stop it.
pub fn shutdown() -> Result<(), String> {
    request_shutdown("/s")
}

/// Restarts Windows without forcing apps to close.
pub fn restart() -> Result<(), String> {
    request_shutdown("/r")
}

fn request_shutdown(action: &str) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    std::process::Command::new(system32().join("shutdown.exe"))
        .args([action, "/t", "0"])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("shutdown.exe: {e}"))
}

/// Whether the PC can hibernate now: supported, and turned on (`powercfg /h`
/// leaves no hibernation file when it's off).
pub fn can_hibernate() -> bool {
    let mut caps = SYSTEM_POWER_CAPABILITIES::default();
    // SAFETY: GetPwrCapabilities fills the struct it's given.
    let read = unsafe { GetPwrCapabilities(&mut caps) };
    read != 0 && caps.SystemS4 != 0 && caps.HiberFilePresent != 0
}

/// Launches a `.exe` or `.lnk` file on the PC via `ShellExecuteW` with no
/// command-line arguments (`lpParameters = None`).
pub fn launch_app(path: &std::path::Path) -> Result<(), String> {
    let ext = path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).unwrap_or_default();
    if ext != "exe" && ext != "lnk" {
        return Err("only .exe and .lnk files can be launched".into());
    }
    let file = HSTRING::from(path.as_os_str());
    let dir = path.parent().map(|p| HSTRING::from(p.as_os_str()));
    // SAFETY: plain ShellExecuteW with `lpParameters = None` so no arguments are passed.
    let result = unsafe {
        match &dir {
            Some(d) => ShellExecuteW(None, w!("open"), &file, None, d, SW_SHOWNORMAL),
            None => ShellExecuteW(None, w!("open"), &file, None, None, SW_SHOWNORMAL),
        }
    };
    if result.0 as isize > 32 { Ok(()) } else { Err(format!("ShellExecute returned {}", result.0 as isize)) }
}

/// `path` as Explorer's command line takes it: in quotes, as it reads a comma
/// as the start of an option, and with no backslash before the closing one.
fn explorer_folder(path: &std::path::Path) -> std::ffi::OsString {
    let text = path.as_os_str().to_string_lossy();
    // A drive's root keeps its backslash: `D:` alone is another folder.
    if path.parent().is_none() {
        return path.into();
    }
    let mut quoted = std::ffi::OsString::from("\"");
    if text.ends_with(['\\', '/']) {
        quoted.push(text.trim_end_matches(['\\', '/']));
    } else {
        quoted.push(path);
    }
    quoted.push("\"");
    quoted
}

/// Converts a `file://` URL reported by Explorer's `IWebBrowserApp::LocationURL`
/// into a Windows path (`C:\...` or `\\server\share\...`).
fn file_url_to_path(url: &str) -> Option<std::path::PathBuf> {
    if !url.get(..7).is_some_and(|prefix| prefix.eq_ignore_ascii_case("file://")) {
        return None;
    }
    let rest = &url[7..];
    let decoded = percent_encoding::percent_decode_str(rest).decode_utf8().ok()?;
    let path = if let Some(after_slash) = decoded.strip_prefix('/') {
        let bytes = after_slash.as_bytes();
        if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
            after_slash.replace('/', "\\")
        } else {
            return None;
        }
    } else if let Some(after_local) =
        decoded.get(..10).filter(|prefix| prefix.eq_ignore_ascii_case("localhost/")).map(|_| &decoded[10..])
    {
        let bytes = after_local.as_bytes();
        if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
            after_local.replace('/', "\\")
        } else {
            return None;
        }
    } else if !decoded.is_empty() {
        format!(r"\\{}", decoded.replace('/', "\\"))
    } else {
        return None;
    };
    Some(std::path::PathBuf::from(path))
}

fn normalize_windows_folder(path: &std::path::Path) -> String {
    let raw = path.to_string_lossy().replace('/', "\\");
    let stripped = if let Some(unc) = raw.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{unc}")
    } else if let Some(local) = raw.strip_prefix(r"\\?\") {
        local.to_owned()
    } else {
        raw
    };
    let trimmed = stripped.trim_end_matches('\\');
    // Keep the root backslash for drive roots (`C:\`).
    if trimmed.len() == 2 && trimmed.as_bytes()[0].is_ascii_alphabetic() && trimmed.as_bytes()[1] == b':' {
        format!(r"{trimmed}\")
    } else {
        trimmed.to_owned()
    }
}

fn same_windows_folder(a: &std::path::Path, b: &std::path::Path) -> bool {
    normalize_windows_folder(a).to_lowercase() == normalize_windows_folder(b).to_lowercase()
}

/// Resolves `path` once when it lives on a local fixed or RAM drive, avoiding
/// network or removable-media probes on unrelated Explorer tabs.
fn canonical_local_folder(path: &std::path::Path) -> Option<std::path::PathBuf> {
    use windows::Win32::Storage::FileSystem::GetDriveTypeW;
    const DRIVE_FIXED: u32 = 3;
    const DRIVE_RAMDISK: u32 = 6;

    let normalized = normalize_windows_folder(path);
    let bytes = normalized.as_bytes();
    if bytes.len() < 3 || !bytes[0].is_ascii_alphabetic() || bytes[1] != b':' || bytes[2] != b'\\' {
        return None;
    }
    let root = format!("{}:\\", bytes[0] as char);
    // SAFETY: a null-terminated drive root path.
    let drive_type = unsafe { GetDriveTypeW(&HSTRING::from(&root)) };
    if !matches!(drive_type, DRIVE_FIXED | DRIVE_RAMDISK) {
        return None;
    }
    std::fs::canonicalize(path).ok()
}

/// The already-open File Explorer window that shows `path` in its active tab
/// (#1758), as its handle's number, which another thread may have. Waits for
/// every window it asks, so it runs in [`LOOKUPS`], and changes nothing: an
/// answer that comes too late is no window coming to the front.
fn find_open_folder(path: &Path) -> Option<isize> {
    use windows::{
        Win32::{
            Foundation::HWND,
            System::{
                Com::{CLSCTX_ALL, CoCreateInstance, IServiceProvider},
                Variant::VARIANT,
            },
            UI::{
                Shell::{IShellBrowser, IShellWindows, IWebBrowserApp, SID_STopLevelBrowser, ShellWindows},
                WindowsAndMessaging::FindWindowExW,
            },
        },
        core::{Interface, PCWSTR},
    };
    let canonical_target = canonical_local_folder(path);
    super::with_com(|| {
        // SAFETY: COM is initialized by `with_com`; standard ShellWindows query.
        let windows: IShellWindows = unsafe { CoCreateInstance(&ShellWindows, None, CLSCTX_ALL) }.ok()?;
        // SAFETY: valid COM pointer.
        let count = unsafe { windows.Count() }.ok()?;
        for index in 0..count {
            let key = VARIANT::from(index);
            // SAFETY: valid COM pointer with `index` in `0..count`.
            let Ok(dispatch) = (unsafe { windows.Item(&key) }) else {
                continue;
            };
            let Ok(browser) = dispatch.cast::<IWebBrowserApp>() else {
                continue;
            };
            // SAFETY: valid COM pointer.
            let Ok(url) = (unsafe { browser.LocationURL() }) else {
                continue;
            };
            let url_str = url.display().to_string();
            let Some(open_path) = file_url_to_path(&url_str) else {
                continue;
            };
            let matches = same_windows_folder(&open_path, path)
                || canonical_target.as_deref().is_some_and(|target| same_windows_folder(&open_path, target));
            if !matches {
                continue;
            }
            // SAFETY: valid COM pointer.
            let Ok(raw_hwnd) = (unsafe { browser.HWND() }) else {
                continue;
            };
            if raw_hwnd.0 == 0 {
                continue;
            }
            let hwnd = HWND(raw_hwnd.0 as *mut std::ffi::c_void);
            // On Windows 11 tabbed File Explorer, `IShellWindows` lists every open
            // tab under the same top-level `HWND`. Focusing the window when `path`
            // is in a background tab would surface a different folder, so check
            // that this browser owns the active `ShellTabWindowClass` child.
            // SAFETY: standard child-window lookup and Shell browser query.
            let active_tab =
                unsafe { FindWindowExW(Some(hwnd), None, w!("ShellTabWindowClass"), PCWSTR::null()) }.ok();
            if let Some(active) = active_tab
                && !active.0.is_null()
            {
                let tab = browser
                    .cast::<IServiceProvider>()
                    .ok()
                    .and_then(|sp| unsafe { sp.QueryService::<IShellBrowser>(&SID_STopLevelBrowser) }.ok())
                    .and_then(|sb| unsafe { sb.GetWindow() }.ok());
                if tab != Some(active) {
                    continue;
                }
            }
            return Some(raw_hwnd.0);
        }
        None
    })
}

/// Brings the Explorer window [`find_open_folder`] found to the foreground.
fn bring_to_front(window: isize) {
    use windows::Win32::{
        Foundation::HWND,
        UI::WindowsAndMessaging::{
            ASFW_ANY, AllowSetForegroundWindow, IsIconic, SW_RESTORE, SetForegroundWindow, ShowWindowAsync,
        },
    };
    let hwnd = HWND(window as *mut std::ffi::c_void);
    // SAFETY: restoring and focusing a top-level Explorer window; the calls
    // fail on one that's gone by now.
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        if IsIconic(hwnd).as_bool() {
            // Not waiting for that window's own thread.
            let _ = ShowWindowAsync(hwnd, SW_RESTORE);
        }
        let _ = SetForegroundWindow(hwnd);
    }
}

/// Starts Explorer with `argument`: it opens a new window, whatever the others do.
fn new_explorer(argument: std::ffi::OsString) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    let windows = super::admin_folder::windows_dir().ok_or("Windows didn't say where it is")?;
    // raw_arg: a normal argument with a space in it gets quoted whole, and
    // Explorer then ignores it and opens Documents.
    std::process::Command::new(windows.join("explorer.exe"))
        .raw_arg(argument)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// Opens a directory in File Explorer, focusing an already-open window
/// showing `path` instead of spawning a duplicate (#1758).
pub fn open_folder(path: &Path) -> Result<(), String> {
    let wanted = path.to_path_buf();
    focus_or_open(
        &LOOKUPS,
        move || find_open_folder(&wanted),
        bring_to_front,
        || new_explorer(explorer_folder(path)),
    )
}

/// Has the window that `find` finds in time brought to the front, else opens a new one.
fn focus_or_open(
    lookups: &'static Limited,
    find: impl FnOnce() -> Option<isize> + Send + 'static,
    to_front: impl FnOnce(isize),
    open_new: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    match lookups.run(find) {
        Ok(Some(window)) => {
            to_front(window);
            Ok(())
        }
        Ok(None) | Err(_) => open_new(),
    }
}

/// Opens `folder` in File Explorer with `files` (items inside it) selected, in
/// the window that already shows `folder` if there is one (#1342, #1758). While
/// an Explorer window hangs, a new one opens with the first file selected.
pub fn select_in_folder(folder: &Path, files: &[&Path]) -> Result<(), String> {
    let Some(first) = files.first().map(|file| file.to_path_buf()) else {
        return open_folder(folder);
    };
    let wanted = folder.to_path_buf();
    let folder = folder.to_path_buf();
    let files: Vec<_> = files.iter().map(|file| file.to_path_buf()).collect();
    select_or_open(
        (&LOOKUPS, &SELECTIONS),
        move || find_open_folder(&wanted),
        move || select_items(&folder, &files),
        move || new_explorer(crate::transfers::explorer_select_arg(&first)),
    )
}

/// Runs `select` when `find` says in time that the open windows answer, else
/// `open_new`. A `select` that takes long can't be called off and still shows
/// the folder in the end, so nothing opens next to it, unless it fails then.
fn select_or_open(
    (lookups, selections): (&'static Limited, &'static Limited),
    find: impl FnOnce() -> Option<isize> + Send + 'static,
    select: impl FnOnce() -> Result<(), String> + Send + 'static,
    open_new: impl Fn() -> Result<(), String> + Clone + Send + 'static,
) -> Result<(), String> {
    if lookups.run(find).is_err() {
        return open_new();
    }
    let instead = open_new.clone();
    let selected = selections.run(move || {
        select().or_else(|error| {
            tracing::info!(%error, "Explorer couldn't select files; opening a new window");
            instead()
        })
    });
    match selected {
        Ok(result) => result,
        Err(Unanswered::Late) => {
            tracing::info!("Explorer is slow to select files; going on without it");
            Ok(())
        }
        Err(Unanswered::NotRun) => open_new(),
    }
}

/// `SHOpenFolderAndSelectItems`, which waits for Explorer, so it runs in
/// [`SELECTIONS`]. Opens `folder` alone when none of `files` can be resolved.
fn select_items(folder: &Path, files: &[std::path::PathBuf]) -> Result<(), String> {
    use windows::Win32::UI::{
        Shell::{Common::ITEMIDLIST, ILCreateFromPathW, ILFindLastID, ILFree, SHOpenFolderAndSelectItems},
        WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow},
    };
    // Explorer's item lookup wants backslashes.
    let native = |path: &std::path::Path| HSTRING::from(path.to_string_lossy().replace('/', "\\"));
    super::with_com(|| {
        // SAFETY: a valid wide string; a path that can't be resolved gives null.
        let folder_id = unsafe { ILCreateFromPathW(&native(folder)) };
        if folder_id.is_null() {
            return open_folder(folder);
        }
        let items: Vec<*mut ITEMIDLIST> = files
            .iter()
            // SAFETY: as above.
            .map(|file| unsafe { ILCreateFromPathW(&native(file)) })
            .filter(|item| !item.is_null())
            .collect();
        if items.is_empty() {
            // Passing `cidl == 0` to `SHOpenFolderAndSelectItems` would open
            // `folder`'s parent and select `folder`; open `folder` directly instead.
            // SAFETY: came from ILCreateFromPathW and is freed once.
            unsafe { ILFree(Some(folder_id.cast_const())) };
            return open_folder(folder);
        }
        // `SHOpenFolderAndSelectItems` expects child PIDLs relative to `folder_id`;
        // `ILFindLastID` borrows inside each owning `items` entry freed below.
        let selected: Vec<*const ITEMIDLIST> =
            items.iter().map(|&item| unsafe { ILFindLastID(item.cast_const()).cast_const() }).collect();
        // SAFETY: every ID list is non-null and stays alive until freed below.
        let result = unsafe {
            let _ = AllowSetForegroundWindow(ASFW_ANY);
            SHOpenFolderAndSelectItems(folder_id, Some(&selected), 0)
        };
        for item in items {
            // SAFETY: each came from ILCreateFromPathW and is freed once.
            unsafe { ILFree(Some(item.cast_const())) };
        }
        // SAFETY: as above.
        unsafe { ILFree(Some(folder_id.cast_const())) };
        result.map_err(|e| e.to_string())
    })
}

/// Runs a PC-configured shell command (`cmd.exe /C <command>`) without flashing
/// a console window.
pub fn run_command(command: &str) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let trimmed = command.trim();
    if trimmed.is_empty() {
        return Err("empty command".into());
    }
    // Exactly as typed: Rust's usual argument quoting is for programs that
    // parse their command line like C programs do, which cmd.exe doesn't.
    let windows = super::admin_folder::windows_dir().ok_or("Windows didn't say where it is")?;
    std::process::Command::new(windows.join(r"System32\cmd.exe"))
        .raw_arg("/C ")
        .raw_arg(trimmed)
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("failed to run command: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_reach_explorer_whole() {
        let argument = |path: &str| explorer_folder(std::path::Path::new(path)).into_string().unwrap();
        assert_eq!(argument(r"D:\Photos,2024"), r#""D:\Photos,2024""#);
        assert_eq!(argument(r"D:\My photos\"), r#""D:\My photos""#);
        assert_eq!(argument(r"D:\"), r"D:\");
    }

    /// An Explorer window that hangs until the sender is dropped or sends.
    fn hanging() -> (std::sync::mpsc::Sender<()>, impl FnOnce() + Send + 'static) {
        let (release, hangs) = std::sync::mpsc::channel::<()>();
        (release, move || {
            let _ = hangs.recv();
        })
    }

    #[derive(Clone, Default)]
    struct Count(std::sync::Arc<std::sync::atomic::AtomicUsize>);

    impl Count {
        fn up(&self) -> Result<(), String> {
            self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Ok(())
        }

        fn get(&self) -> usize {
            self.0.load(std::sync::atomic::Ordering::SeqCst)
        }

        fn reaches(&self, count: usize) {
            let until = std::time::Instant::now() + Duration::from_secs(10);
            while self.get() < count {
                assert!(std::time::Instant::now() < until, "never happened");
                std::thread::sleep(Duration::from_millis(5));
            }
        }
    }

    #[test]
    fn a_window_that_hangs_doesnt_hold_up_a_folder_or_come_to_the_front_later() {
        static ASKS: Limited = Limited::new("test-find-folder", Duration::from_millis(50));
        let (opened, answered) = (Count::default(), Count::default());
        let (release, hangs) = hanging();
        let late = answered.clone();
        let find = move || {
            hangs();
            let _ = late.up();
            Some(1)
        };
        let not_shown = |_: isize| panic!("it came to the front");
        focus_or_open(&ASKS, find, not_shown, || opened.up()).unwrap();
        assert_eq!(opened.get(), 1);
        // The next click doesn't ask again while that one still waits.
        focus_or_open(&ASKS, || panic!("it asked again"), not_shown, || opened.up()).unwrap();
        assert_eq!(opened.get(), 2);
        drop(release);
        answered.reaches(1);
        assert_eq!(opened.get(), 2);
    }

    #[test]
    fn a_window_that_answers_comes_to_the_front_and_no_other_opens() {
        static ASKS: Limited = Limited::new("test-find-folder-open", Duration::from_secs(20));
        let shown = std::cell::Cell::new(0);
        focus_or_open(&ASKS, || Some(7), |window| shown.set(window), || panic!("a second window")).unwrap();
        assert_eq!(shown.get(), 7);
    }

    #[test]
    fn a_window_that_hangs_doesnt_hold_up_show_in_folder() {
        static ASKS: Limited = Limited::new("test-find-for-select", Duration::from_millis(50));
        static SELECTS: Limited = Limited::new("test-select-unused", Duration::from_millis(50));
        let opened = Count::default();
        let (_release, hangs) = hanging();
        let find = move || {
            hangs();
            None
        };
        let open_new = {
            let opened = opened.clone();
            move || opened.up()
        };
        // Never asked to select, so it can't open a second window later.
        select_or_open((&ASKS, &SELECTS), find, || panic!("it was asked to select"), open_new).unwrap();
        assert_eq!(opened.get(), 1);
    }

    #[test]
    fn a_slow_selection_is_left_to_finish_and_opens_no_second_window() {
        static ASKS: Limited = Limited::new("test-find-answers", Duration::from_secs(20));
        static SELECTS: Limited = Limited::new("test-select-slow", Duration::from_millis(50));
        let opened = Count::default();
        let open_new = {
            let opened = opened.clone();
            move || opened.up()
        };
        let (release, hangs) = hanging();
        let select = move || {
            hangs();
            Err("it failed in the end".to_owned())
        };
        select_or_open((&ASKS, &SELECTS), || None, select, open_new.clone()).unwrap();
        assert_eq!(opened.get(), 0, "it may still show the folder");
        // The next click isn't held up by it.
        select_or_open((&ASKS, &SELECTS), || None, || panic!("it was asked again"), open_new).unwrap();
        assert_eq!(opened.get(), 1);
        // It failed after all: now its folder opens too.
        drop(release);
        opened.reaches(2);
    }

    #[test]
    fn explorer_location_urls_match_windows_folders() {
        assert_eq!(
            file_url_to_path("file:///C:/Users/me/Downloads/Nectarlink"),
            Some(std::path::PathBuf::from(r"C:\Users\me\Downloads\Nectarlink"))
        );
        assert_eq!(
            file_url_to_path("file:///C:/Users/My%20User/Downloads/caf%C3%A9"),
            Some(std::path::PathBuf::from(r"C:\Users\My User\Downloads\café"))
        );
        assert_eq!(
            file_url_to_path("file://localhost/D:/Photos"),
            Some(std::path::PathBuf::from(r"D:\Photos"))
        );
        assert_eq!(
            file_url_to_path("file://fileserver/share/Folder%20A"),
            Some(std::path::PathBuf::from(r"\\fileserver\share\Folder A"))
        );
        assert_eq!(file_url_to_path("https://example.com"), None);
        assert_eq!(file_url_to_path(""), None);

        assert!(same_windows_folder(
            std::path::Path::new(r"C:\Users\me\Downloads\Nectarlink"),
            std::path::Path::new("c:/users/me/downloads/nectarlink/")
        ));
        assert!(same_windows_folder(
            std::path::Path::new(r"\\?\C:\Users\me\Downloads\Nectarlink"),
            std::path::Path::new(r"C:\Users\me\Downloads\Nectarlink")
        ));
        assert!(same_windows_folder(
            std::path::Path::new(r"\\?\UNC\server\share\dir"),
            std::path::Path::new(r"\\server\share\dir\")
        ));
        assert!(same_windows_folder(std::path::Path::new(r"C:\"), std::path::Path::new("c:/")));
        assert!(same_windows_folder(
            std::path::Path::new(r"C:\Users\me\Downloads\Café"),
            std::path::Path::new(r"c:\users\me\downloads\café")
        ));
        assert!(!same_windows_folder(
            std::path::Path::new(r"C:\Users\me\Downloads\Nectarlink"),
            std::path::Path::new(r"C:\Users\me\Downloads\Nectarlink2")
        ));
        assert!(!same_windows_folder(
            std::path::Path::new(r"\\offline-host.invalid\share\dir"),
            std::path::Path::new(r"C:\Users\me\Downloads\Nectarlink")
        ));
        assert_eq!(canonical_local_folder(std::path::Path::new(r"\\offline-host.invalid\share\dir")), None);
    }

    #[test]
    fn url_scheme_registration_distinguishes_registered_and_unregistered_schemes() {
        assert!(is_url_scheme_registered("http"));
        assert!(!is_url_scheme_registered("nectarlink-nonexistent-scheme"));
        assert!(!is_url_scheme_registered(""));
    }

    #[test]
    fn the_lock_policy_is_on_for_any_non_zero_value() {
        assert!(!lock_turned_off(None, None));
        assert!(!lock_turned_off(Some(0), Some(0)));
        assert!(lock_turned_off(Some(1), None));
        assert!(lock_turned_off(None, Some(1)));
    }

    #[test]
    fn mailto_uri_validates_address() {
        assert_eq!(mailto_uri("  alice@example.com  ").as_deref(), Ok("mailto:alice@example.com"));
        assert_eq!(mailto_uri("MAILTO:alice+tag@example.com").as_deref(), Ok("mailto:alice+tag@example.com"));
        for bad in [
            "",
            "   ",
            "mailto:",
            "not-an-email",
            "-alice@example.com",
            "alice@example.com?subject=hi",
            "alice@example.com&cc=bob@example.com",
            "alice @example.com",
            "alice@example.com\r\nbcc:bob@example.com",
            "alice@example.com%0Abcc:bob@example.com",
            "alice@example.com%0d%0a",
        ] {
            assert!(mailto_uri(bad).is_err(), "{bad:?}");
        }
    }
}
