// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Linux Wi-Fi scan and connection helper for Instant Hotspot via NetworkManager (`nmcli`).

use std::time::Duration;

/// Long enough for a look around, which NetworkManager may do first.
const LOOK_WITHIN: Duration = Duration::from_secs(20);
/// How long NetworkManager may take to join a network.
const JOIN_WITHIN: Duration = Duration::from_secs(60);

/// Runs `nmcli` with `args`; what it printed, when it worked.
pub(super) fn nmcli(args: &[&str], within: Duration) -> Option<String> {
    let out = super::run_cmd_timeout("nmcli", args, within)?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InRange {
    pub profile: String,
    pub connectable: bool,
    pub connected: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reach {
    NotInRange,
    InRange,
    Connected,
    /// The system doesn't say (Windows, without the location permission).
    #[allow(dead_code)]
    NotAllowed,
}

pub fn unescape_nmcli(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some(':') => out.push(':'),
                Some('\\') => out.push('\\'),
                Some(other) => out.push(other),
                None => out.push('\\'),
            }
        } else {
            out.push(ch);
        }
    }
    out
}

fn tidy(mut names: Vec<String>) -> Vec<String> {
    names.retain(|n| !n.trim().is_empty());
    names.sort_by(|a, b| a.to_lowercase().cmp(&b.to_lowercase()).then_with(|| a.cmp(b)));
    names.dedup();
    names
}

fn parse_saved_profiles(stdout: &str) -> Vec<String> {
    let mut names = Vec::new();
    for line in stdout.lines() {
        // Format from `nmcli -t -f TYPE,NAME connection show`:
        // 802-11-wireless:MyHotspot
        if let Some((kind, name)) = line.split_once(':')
            && (kind == "802-11-wireless" || kind == "wifi")
        {
            let unescaped = unescape_nmcli(name);
            let trimmed = unescaped.trim();
            if !trimmed.is_empty() {
                names.push(trimmed.to_string());
            }
        }
    }
    tidy(names)
}

pub fn saved_networks() -> Vec<String> {
    nmcli(&["-t", "-f", "TYPE,NAME", "connection", "show"], LOOK_WITHIN)
        .map(|out| parse_saved_profiles(&out))
        .unwrap_or_default()
}

pub fn scan() {
    let _ = nmcli(&["device", "wifi", "rescan"], LOOK_WITHIN);
}

fn parse_in_range(stdout: &str) -> Vec<InRange> {
    let mut out = Vec::new();
    for line in stdout.lines() {
        // Format from `nmcli -t -f IN-USE,SSID device wifi list`, which has no
        // words to translate: "*:MyHotspot" while connected, " :Other" if not.
        if let Some((active, raw_ssid)) = line.split_once(':') {
            let unescaped = unescape_nmcli(raw_ssid);
            let ssid = unescaped.trim();
            if !ssid.is_empty() {
                out.push(InRange {
                    profile: ssid.to_string(),
                    connectable: true,
                    connected: active.trim() == "*",
                });
            }
        }
    }
    out
}

fn reach_in(networks: &[InRange], profile: &str) -> Reach {
    let mine = networks.iter().filter(|n| n.profile == profile);
    if mine.clone().any(|n| n.connected) {
        Reach::Connected
    } else if mine.clone().any(|n| n.connectable) {
        Reach::InRange
    } else {
        Reach::NotInRange
    }
}

/// The network name of the saved connection `profile`, which can be called
/// something else ("Pixel 9 1" for a second one named "Pixel 9").
fn ssid_of(profile: &str) -> Option<String> {
    let out = nmcli(&["-g", "802-11-wireless.ssid", "connection", "show", "id", profile], LOOK_WITHIN)?;
    let ssid = unescape_nmcli(out.trim());
    (!ssid.is_empty()).then_some(ssid)
}

pub fn reach(profile: &str) -> Reach {
    let Some(out) = nmcli(&["-t", "-f", "IN-USE,SSID", "device", "wifi", "list"], LOOK_WITHIN) else {
        return Reach::NotInRange;
    };
    let ssid = ssid_of(profile).unwrap_or_else(|| profile.to_owned());
    reach_in(&parse_in_range(&out), &ssid)
}

pub fn connect(profile: &str) -> Result<(), String> {
    let trimmed = profile.trim();
    if trimmed.is_empty() || trimmed.starts_with('-') || trimmed.chars().any(char::is_control) {
        return Err("invalid Wi-Fi profile name".into());
    }
    let out = super::run_cmd_timeout("nmcli", &["connection", "up", "id", trimmed], JOIN_WITHIN)
        .ok_or("nmcli didn't run or didn't finish")?;
    if out.status.success() {
        Ok(())
    } else {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
        Err(if !stderr.is_empty() {
            stderr
        } else if !stdout.is_empty() {
            stdout
        } else {
            format!("nmcli exited with {}", out.status)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_tidies_saved_wifi_profiles() {
        let sample =
            "802-11-wireless:Pixel 9a\n802-3-ethernet:Wired connection 1\nwifi:home\nwifi:Home\nwifi:home\n";
        let names = parse_saved_profiles(sample);
        assert_eq!(names, vec!["Home", "home", "Pixel 9a"]);
    }

    #[test]
    fn reach_in_reports_connected_in_range_or_not() {
        let sample = "*:Home\n :Pixel 9a\n";
        let list = parse_in_range(sample);
        assert_eq!(reach_in(&list, "Home"), Reach::Connected);
        assert_eq!(reach_in(&list, "Pixel 9a"), Reach::InRange);
        assert_eq!(reach_in(&list, "Office"), Reach::NotInRange);
    }
}
