// SPDX-License-Identifier: GPL-3.0-or-later
//! Opening links, maps, email, locking, and sleeping the Mac.

use std::{path::Path, time::Duration};

/// Opens a link in the default browser using macOS `open`.
pub fn open_url(url: &str) -> Result<(), String> {
    let mut cmd = std::process::Command::new("open");
    cmd.arg(url);
    super::spawn_and_reap(cmd).map_err(|e| e.to_string())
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

/// Opens a street address in Apple Maps or web maps.
pub fn open_maps(address: &str) -> Result<(), String> {
    let trimmed = address.trim();
    if trimmed.is_empty() {
        return Err("empty address".into());
    }
    let url = format!("https://maps.apple.com/?q={}", urlencoding::encode(trimmed));
    open_url(&url)
}

/// Starts a program with arguments via `open` or direct process spawn.
#[allow(dead_code)]
pub fn run(program: &Path, arguments: &str) -> Result<(), String> {
    let mut cmd = std::process::Command::new(program);
    if !arguments.is_empty() {
        cmd.args(arguments.split_whitespace());
    }
    super::spawn_and_reap(cmd).map_err(|e| e.to_string())
}

/// How long to watch for the lock after asking for it, and how often.
const LOCK_CHECK_FOR: Duration = Duration::from_secs(2);
const LOCK_CHECK_EVERY: Duration = Duration::from_millis(100);

/// Locks the Mac's screen, and says so only once it's locked.
pub fn lock() -> Result<(), String> {
    lock_and_check(press_lock_shortcut, super::session_lock_state, std::thread::sleep)
}

/// Presses Control-Command-Q, the shortcut that locks a Mac. By letter:
/// AppleScript finds the key on the current keyboard layout.
fn press_lock_shortcut() -> Result<(), String> {
    let output = std::process::Command::new("osascript")
        .args([
            "-e",
            r#"tell application "System Events" to keystroke "q" using {control down, command down}"#,
        ])
        .output()
        .map_err(|e| e.to_string())?;
    if output.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&output.stderr).trim().to_string())
    }
}

/// Runs `start`, then watches `locked` until the Mac is locked. An error when
/// it's still unlocked after [`LOCK_CHECK_FOR`]; a Mac that never says either
/// way counts as locked.
fn lock_and_check(
    start: impl FnOnce() -> Result<(), String>,
    mut locked: impl FnMut() -> Option<bool>,
    mut pause: impl FnMut(Duration),
) -> Result<(), String> {
    if locked() == Some(true) {
        return Ok(());
    }
    start()?;
    let mut unlocked = false;
    for _ in 0..LOCK_CHECK_FOR.as_millis() / LOCK_CHECK_EVERY.as_millis() {
        pause(LOCK_CHECK_EVERY);
        match locked() {
            Some(true) => return Ok(()),
            Some(false) => unlocked = true,
            None => {}
        }
    }
    if unlocked {
        tracing::warn!("asked macOS to lock, but the Mac stayed unlocked");
        return Err("the Mac didn't lock".into());
    }
    Ok(())
}

/// Puts the Mac to sleep.
pub fn sleep() -> Result<(), String> {
    let mut cmd = std::process::Command::new("pmset");
    cmd.arg("sleepnow");
    super::spawn_and_reap(cmd).map_err(|e| e.to_string())
}

/// Turns the displays off and leaves the Mac running (`pmset displaysleepnow`).
pub fn screen_off() -> Result<(), String> {
    let status = std::process::Command::new("pmset")
        .arg("displaysleepnow")
        .status()
        .map_err(|e| format!("pmset: {e}"))?;
    if status.success() { Ok(()) } else { Err(format!("pmset exited with {status}")) }
}

/// Every supported macOS has `pmset displaysleepnow`.
pub fn can_screen_off() -> bool {
    true
}

/// Macs aren't shut down on request; they don't offer `pc.power.shutdown`.
pub fn shutdown() -> Result<(), String> {
    Err("not on macOS".into())
}

/// Macs aren't restarted on request either.
pub fn restart() -> Result<(), String> {
    Err("not on macOS".into())
}

/// Macs aren't hibernated on request (#355).
pub fn hibernate() -> Result<(), String> {
    Err("not on macOS".into())
}

/// Opens a directory in Finder.
pub fn open_folder(path: &Path) -> Result<(), String> {
    let mut cmd = std::process::Command::new("open");
    cmd.arg(path);
    super::spawn_and_reap(cmd).map_err(|e| e.to_string())
}

/// Reveals `files` in Finder, selected, or opens `folder` when there are
/// none (#1342).
pub fn select_in_folder(folder: &Path, files: &[&Path]) -> Result<(), String> {
    if files.is_empty() {
        return open_folder(folder);
    }
    let mut cmd = std::process::Command::new("open");
    cmd.arg("-R").args(files);
    super::spawn_and_reap(cmd).map_err(|e| e.to_string())
}

/// Launches an application bundle or executable.
pub fn launch_app(path: &Path) -> Result<(), String> {
    let mut cmd = std::process::Command::new("open");
    cmd.arg(path);
    super::spawn_and_reap(cmd).map_err(|e| e.to_string())
}

/// Runs a shell command.
pub fn run_command(command: &str) -> Result<(), String> {
    let trimmed = command.trim();
    if trimmed.is_empty() {
        return Err("empty command".into());
    }
    let mut cmd = std::process::Command::new("/bin/sh");
    cmd.arg("-c").arg(trimmed);
    super::spawn_and_reap(cmd).map_err(|e| format!("failed to run command: {e}"))
}

mod urlencoding {
    pub fn encode(s: &str) -> String {
        let mut out = String::new();
        for b in s.bytes() {
            if b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.' || b == b'~' {
                out.push(b as char);
            } else {
                out.push_str(&format!("%{:02X}", b));
            }
        }
        out
    }
}

/// Moves `path` to the Trash: the one of its own drive, with Put Back. Where
/// the drive has none (a network share, say) the file stays.
#[allow(unsafe_code)]
pub fn recycle_file(path: &Path) -> Result<(), crate::folder_sync::NotRecycled> {
    use std::os::unix::ffi::OsStrExt;

    use crate::folder_sync::NotRecycled;

    unsafe extern "C" {
        /// 0 when it's in the Trash, 1 when its drive has none, -1 otherwise.
        fn nl_mac_trash_file(path: *const std::ffi::c_char) -> i32;
    }

    let path = std::ffi::CString::new(path.as_os_str().as_bytes())
        .map_err(|_| NotRecycled::Failed("a file name with a NUL in it".into()))?;
    // SAFETY: a NUL-terminated path that outlives the call.
    match unsafe { nl_mac_trash_file(path.as_ptr()) } {
        0 => Ok(()),
        1 => Err(NotRecycled::NoBin),
        _ => Err(NotRecycled::Failed("the Trash refused a file".into())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lock_answers_only_once_the_mac_is_locked() {
        let run = |start: Result<(), String>, states: &[Option<bool>]| {
            let mut states = states.iter().copied();
            let mut last = None;
            lock_and_check(
                || start,
                || {
                    last = states.next().unwrap_or(last);
                    last
                },
                |_| {},
            )
        };
        assert!(run(Ok(()), &[Some(false), Some(false), Some(true)]).is_ok());
        assert!(run(Ok(()), &[Some(false)]).is_err(), "stayed unlocked");
        assert!(run(Err("not allowed".into()), &[Some(false)]).is_err());
        assert!(run(Err("not needed".into()), &[Some(true)]).is_ok(), "already locked");
        assert!(run(Ok(()), &[None]).is_ok(), "macOS doesn't say");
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
