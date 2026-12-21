// SPDX-License-Identifier: GPL-3.0-or-later
//! Opening links, locking, sleeping and hibernating the PC.

#![allow(unsafe_code)]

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

fn key_exists(root: HKEY, subkey: &str) -> bool {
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

fn read_reg_sz(root: HKEY, subkey: &str, value_name: &str) -> Option<String> {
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
/// How long a started lock may take to show before it counts as not done.
const LOCK_CHECK_FOR: std::time::Duration = std::time::Duration::from_secs(2);
/// How often the session is looked at meanwhile.
const LOCK_CHECK_EVERY: std::time::Duration = std::time::Duration::from_millis(100);

/// One way to start a lock: its name for the log, and the attempt.
type LockWay<'a> = (&'static str, &'a mut dyn FnMut() -> Result<(), String>);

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
    let mut ways: [LockWay; 2] = [("in_app", &mut here), ("rundll32", &mut own_process)];
    lock_and_check(&mut ways, super::unlock::this_session_lock_state, std::thread::sleep)
}

/// Whether "Remove Lock Computer" is on, for the user or for the PC.
fn lock_turned_off(user: Option<u32>, machine: Option<u32>) -> bool {
    user.is_some_and(|v| v != 0) || machine.is_some_and(|v| v != 0)
}

/// `LockWorkStation` from a new process on the interactive desktop.
fn lock_in_own_process() -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let system =
        std::env::var_os("SystemRoot").map_or_else(|| "C:\\Windows".into(), std::path::PathBuf::from);
    match std::process::Command::new(system.join("System32").join("rundll32.exe"))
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

/// Starts the lock each way in turn until the session shows it locked.
/// `locked` reads the session: `Some(true)` locked, `Some(false)` not,
/// `None` when Windows doesn't say. An already locked PC is left as it is.
fn lock_and_check(
    ways: &mut [LockWay],
    mut locked: impl FnMut() -> Option<bool>,
    mut pause: impl FnMut(std::time::Duration),
) -> Result<(), String> {
    if locked() == Some(true) {
        return Ok(());
    }
    let mut failure = String::from("Windows didn't lock");
    for (way, start) in ways.iter_mut() {
        if let Err(error) = (**start)() {
            failure = error;
            continue;
        }
        match wait_for_lock(&mut locked, &mut pause) {
            Some(true) => {
                tracing::info!(kind = *way, "locked");
                return Ok(());
            }
            // Started, and Windows can't show more: take it as done, as before.
            None => {
                tracing::info!(kind = *way, "lock started; Windows doesn't say whether it's locked");
                return Ok(());
            }
            Some(false) => {
                tracing::warn!(kind = *way, "lock started but the PC stayed unlocked");
                failure = "Windows didn't lock".into();
            }
        }
    }
    Err(failure)
}

/// Watches the session for [`LOCK_CHECK_FOR`]: `Some(true)` once it's
/// locked, `Some(false)` if Windows said it's still unlocked, `None` if
/// Windows never said.
fn wait_for_lock(
    locked: &mut impl FnMut() -> Option<bool>,
    pause: &mut impl FnMut(std::time::Duration),
) -> Option<bool> {
    let mut seen = None;
    let looks = LOCK_CHECK_FOR.as_millis() / LOCK_CHECK_EVERY.as_millis();
    for _ in 0..looks {
        pause(LOCK_CHECK_EVERY);
        match locked() {
            Some(true) => return Some(true),
            Some(false) => seen = Some(false),
            None => {}
        }
    }
    seen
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
    let system =
        std::env::var_os("SystemRoot").map_or_else(|| "C:\\Windows".into(), std::path::PathBuf::from);
    std::process::Command::new(system.join("System32").join("shutdown.exe"))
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

/// Opens a directory in File Explorer.
pub fn open_folder(path: &std::path::Path) -> Result<(), String> {
    let windows = super::admin_folder::windows_dir().ok_or("Windows didn't say where it is")?;
    std::process::Command::new(windows.join("explorer.exe"))
        .arg(path)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// Opens `folder` in File Explorer with `files` (items inside it) selected,
/// through `SHOpenFolderAndSelectItems`, or just opens it when none of them
/// can be resolved (#1342).
pub fn select_in_folder(folder: &std::path::Path, files: &[&std::path::Path]) -> Result<(), String> {
    use windows::Win32::UI::Shell::{
        Common::ITEMIDLIST, ILCreateFromPathW, ILFree, SHOpenFolderAndSelectItems,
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
        let selected: Vec<*const ITEMIDLIST> = items.iter().map(|item| item.cast_const()).collect();
        // SAFETY: every ID list is non-null and stays alive until freed below;
        // an empty selection just opens the folder.
        let result = unsafe { SHOpenFolderAndSelectItems(folder_id, Some(&selected), 0) };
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

/// Moves `path` to the Recycle Bin. On a drive without one, such as a network
/// share, Windows deletes it instead.
pub fn recycle_file(path: &std::path::Path) -> Result<(), String> {
    use windows::Win32::UI::Shell::{
        FO_DELETE, FOF_ALLOWUNDO, FOF_NO_UI, FOF_SILENT, SHFILEOPSTRUCTW, SHFileOperationW,
    };
    // It wants backslashes, and a list ending in two NULs.
    let mut from: Vec<u16> = path.to_string_lossy().replace('/', "\\").encode_utf16().collect();
    from.extend([0, 0]);
    let mut operation = SHFILEOPSTRUCTW {
        wFunc: FO_DELETE,
        pFrom: windows::core::PCWSTR(from.as_ptr()),
        fFlags: (FOF_ALLOWUNDO.0 | FOF_NO_UI.0 | FOF_SILENT.0) as u16,
        ..Default::default()
    };
    // SAFETY: `from` is double-NUL terminated and outlives the call.
    let code = unsafe { SHFileOperationW(&raw mut operation) };
    if code != 0 {
        return Err(format!("the Recycle Bin refused {}: {code:#x}", path.display()));
    }
    if operation.fAnyOperationsAborted.as_bool() {
        return Err(format!("moving {} to the Recycle Bin was cancelled", path.display()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_scheme_registration_distinguishes_registered_and_unregistered_schemes() {
        assert!(is_url_scheme_registered("http"));
        assert!(!is_url_scheme_registered("nectarlink-nonexistent-scheme"));
        assert!(!is_url_scheme_registered(""));
    }

    type Way = Box<dyn FnMut() -> Result<(), String>>;

    /// How many times [`wait_for_lock`] looks at the session.
    fn looks() -> usize {
        (LOCK_CHECK_FOR.as_millis() / LOCK_CHECK_EVERY.as_millis()) as usize
    }

    /// Runs [`lock_and_check`] with ways that succeed or fail as given, and a
    /// session that reads `states` in turn (then the last one forever).
    /// Returns the result, which ways ran, and how many pauses it took.
    fn run_lock(
        outcomes: &[Result<(), &str>],
        states: &[Option<bool>],
    ) -> (Result<(), String>, Vec<usize>, usize) {
        let ran = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let mut starts: Vec<Way> = outcomes
            .iter()
            .enumerate()
            .map(|(i, outcome)| {
                let outcome = outcome.map_err(str::to_owned);
                let ran = ran.clone();
                Box::new(move || {
                    ran.borrow_mut().push(i);
                    outcome.clone()
                }) as Way
            })
            .collect();
        let mut ways: Vec<LockWay> = starts
            .iter_mut()
            .map(|start| ("test", &mut **start as &mut dyn FnMut() -> Result<(), String>))
            .collect();
        let mut read = 0;
        let mut pauses = 0;
        let result = lock_and_check(
            &mut ways,
            || {
                let state = states[read.min(states.len() - 1)];
                read += 1;
                state
            },
            |_| pauses += 1,
        );
        let ran = ran.borrow().clone();
        (result, ran, pauses)
    }

    #[test]
    fn a_lock_that_shows_is_done_without_the_fallback() {
        let (result, ran, pauses) = run_lock(&[Ok(()), Ok(())], &[Some(false), Some(false), Some(true)]);
        assert_eq!(result, Ok(()));
        assert_eq!(ran, [0]);
        assert_eq!(pauses, 2, "it stops looking once locked");
    }

    #[test]
    fn a_lock_that_never_shows_tries_its_own_process_then_fails() {
        // #1160: LockWorkStation said yes, and the PC stayed unlocked.
        let (result, ran, pauses) = run_lock(&[Ok(()), Ok(())], &[Some(false)]);
        assert_eq!(result, Err("Windows didn't lock".to_owned()));
        assert_eq!(ran, [0, 1]);
        assert_eq!(pauses, looks() * 2, "each way gets the full time");
    }

    #[test]
    fn the_fallback_can_succeed_where_the_app_cannot() {
        // Unlocked at the start and through the first way's whole wait.
        let mut states = vec![Some(false); looks() + 1];
        states.push(Some(true));
        let (result, ran, _) = run_lock(&[Ok(()), Ok(())], &states);
        assert_eq!(result, Ok(()));
        assert_eq!(ran, [0, 1]);
    }

    #[test]
    fn a_refused_lock_reports_the_last_error() {
        let (result, ran, pauses) =
            run_lock(&[Err("Access is denied."), Err("rundll32 exited with 1")], &[Some(false)]);
        assert_eq!(result, Err("rundll32 exited with 1".to_owned()));
        assert_eq!(ran, [0, 1]);
        assert_eq!(pauses, 0, "nothing started, nothing to watch");
        let (result, ran, _) = run_lock(&[Err("Access is denied."), Ok(())], &[Some(false), Some(true)]);
        assert_eq!(result, Ok(()), "the fallback locked");
        assert_eq!(ran, [0, 1]);
    }

    #[test]
    fn an_already_locked_pc_or_an_unknown_state_counts_as_locked() {
        let (result, ran, _) = run_lock(&[Ok(()), Ok(())], &[Some(true)]);
        assert_eq!(result, Ok(()));
        assert!(ran.is_empty(), "nothing to do");
        // Windows doesn't say: the lock started, as before this check.
        let (result, ran, _) = run_lock(&[Ok(()), Ok(())], &[None]);
        assert_eq!(result, Ok(()));
        assert_eq!(ran, [0]);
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
