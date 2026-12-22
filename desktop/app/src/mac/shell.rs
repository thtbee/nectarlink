// SPDX-License-Identifier: GPL-3.0-or-later
//! Opening links, maps, email, locking, and sleeping the Mac.

use std::path::Path;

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

/// Returns `true` if `scheme` is recognized.
#[allow(dead_code)]
pub fn is_url_scheme_registered(scheme: &str) -> bool {
    matches!(scheme.trim(), "http" | "https" | "mailto" | "maps")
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

/// Locks the Mac screen.
pub fn lock() -> Result<(), String> {
    // Legacy macOS (< Big Sur): CGSession -suspend locked the screen directly.
    // Modern macOS (11+) removed CGSession, so it falls back to osascript.
    let status = std::process::Command::new(
        "/System/Library/CoreServices/Menu Extras/User.menu/Contents/Resources/CGSession",
    )
    .arg("-suspend")
    .status();
    if status.is_ok_and(|s| s.success()) {
        return Ok(());
    }
    // Fallback to osascript with status check
    let output = std::process::Command::new("osascript")
        .args(["-e", r#"tell application "System Events" to key code 12 using {control down, command down}"#])
        .output()
        .map_err(|e| e.to_string())?;
    if output.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&output.stderr).trim().to_string())
    }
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
