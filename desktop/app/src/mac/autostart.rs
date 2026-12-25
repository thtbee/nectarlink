// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! macOS login item / autostart via LaunchAgents.

use std::path::Path;

pub fn is_enabled() -> bool {
    if let Some(dir) = dirs::home_dir() {
        let plist = dir.join("Library/LaunchAgents/com.thtbee.nectarlink.plist");
        plist.exists()
    } else {
        false
    }
}

pub fn is_installed(_exe: &Path) -> bool {
    is_enabled()
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

/// Why starting at login can't be turned on for a copy that [`wont_last`].
pub const NOT_INSTALLED: &str = "NectarLink isn't in the Applications folder";

/// Whether this copy is gone by the next login: opened from its disk image, or
/// run from the random read-only folder macOS gives a downloaded app that
/// wasn't moved.
fn wont_last(exe: &Path) -> bool {
    exe.starts_with("/Volumes") || exe.components().any(|c| c.as_os_str() == "AppTranslocation")
}

pub fn set_enabled(enabled: bool) -> Result<(), String> {
    if let Some(dir) = dirs::home_dir() {
        let agents = dir.join("Library/LaunchAgents");
        let plist = agents.join("com.thtbee.nectarlink.plist");
        if enabled {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            if wont_last(&exe) {
                return Err(NOT_INSTALLED.into());
            }
            let _ = std::fs::create_dir_all(&agents);
            std::fs::write(&plist, launch_agent(&exe)).map_err(|e| e.to_string())?;
        } else if plist.exists() {
            let _ = std::fs::remove_file(&plist);
        }
    }
    Ok(())
}

fn launch_agent(exe: &Path) -> String {
    let escaped_exe = xml_escape(&exe.to_string_lossy());
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>com.thtbee.nectarlink</string>
    <key>ProgramArguments</key>
    <array>
        <string>{escaped_exe}</string>
        <string>--minimized</string>
    </array>
    <key>RunAtLoad</key>
    <true/>
</dict>
</plist>"#
    )
}

#[test]
fn login_starts_minimized_with_a_separate_argument() {
    let plist = launch_agent(Path::new("/Apps/A & B/NectarLink"));
    assert!(
        plist.contains("<string>/Apps/A &amp; B/NectarLink</string>\n        <string>--minimized</string>")
    );
}

#[test]
fn only_an_installed_copy_starts_at_login() {
    assert!(wont_last(Path::new(
        "/Volumes/NectarLink 0.1.8/NectarLink.app/Contents/MacOS/nectarlink-desktop"
    )));
    assert!(wont_last(Path::new(
        "/private/var/folders/ab/T/AppTranslocation/1F2E/d/NectarLink.app/Contents/MacOS/nectarlink-desktop"
    )));
    assert!(!wont_last(Path::new("/Applications/NectarLink.app/Contents/MacOS/nectarlink-desktop")));
    assert!(!wont_last(Path::new(
        "/Users/ana/Applications/NectarLink.app/Contents/MacOS/nectarlink-desktop"
    )));
}

pub fn set(enabled: bool, _exe: &Path) -> Result<(), String> {
    set_enabled(enabled)
}
