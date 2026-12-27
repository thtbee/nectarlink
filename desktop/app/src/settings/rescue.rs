// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! A settings file that doesn't read as it is: what can still be taken from it.
//!
//! A value that doesn't fit its setting (edited by hand, damaged, or of a type
//! another version changed) costs that setting alone, and in a list only the
//! entry it's in. What a setting that was lost becomes says [`Settings::go_quiet`].

use serde_json::{Map, Value};

use super::*;

/// The setting `key` names in a file, which may be an older name for it.
fn current_name(key: &str) -> String {
    match key {
        "accent" => return "seed".into(),
        "clipboard_sync" => return "autoClipboard".into(),
        "smart_otp_auto_copy" => return "autoCopyOtp".into(),
        "auto_pause_media" => return "pauseMediaOnCall".into(),
        _ => {}
    }
    let mut name = String::with_capacity(key.len());
    let mut upper = false;
    for c in key.chars() {
        if c == '_' {
            upper = true;
        } else if std::mem::take(&mut upper) {
            name.extend(c.to_uppercase());
        } else {
            name.push(c);
        }
    }
    name
}

fn read(object: &Map<String, Value>) -> Option<Settings> {
    serde_json::from_value(Value::Object(object.clone())).ok()
}

/// What of `value` its setting takes, as `fits` tells: all of it, or a list or map
/// without the entries that don't fit. An entry with parts it can't be without (a
/// rule) goes whole: with one part missing it would do something else.
fn part_that_fits(value: &Value, fits: &dyn Fn(Value) -> bool) -> Option<Value> {
    if fits(value.clone()) {
        return Some(value.clone());
    }
    match value {
        Value::Array(entries) if fits(Value::Array(Vec::new())) => Some(Value::Array(
            entries
                .iter()
                .filter_map(|entry| part_that_fits(entry, &|entry| fits(Value::Array(vec![entry]))))
                .collect(),
        )),
        Value::Object(entries) if fits(Value::Object(Map::new())) => Some(Value::Object(
            entries
                .iter()
                .filter_map(|(key, entry)| {
                    let one = |entry| fits(Value::Object(Map::from_iter([(key.clone(), entry)])));
                    Some((key.clone(), part_that_fits(entry, &one)?))
                })
                .collect(),
        )),
        _ => None,
    }
}

/// `object`, which doesn't read as settings, without what doesn't fit, and the
/// settings that lost something, by the names they have now. Those are at their
/// defaults, or a list at what's left of it.
pub(super) fn rescue(object: &Map<String, Value>) -> (Settings, Vec<String>) {
    let mut lost = Vec::new();
    let mut kept = Map::new();
    // By its newest name first: a file can have a setting under two, and only one counts.
    let mut keys: Vec<(&String, &Value)> = object.iter().collect();
    keys.sort_by_key(|(key, _)| current_name(key) != **key);
    let mut names = std::collections::HashSet::new();
    for (key, value) in keys {
        let name = current_name(key);
        if !names.insert(name.clone()) {
            continue;
        }
        let one = |value| read(&Map::from_iter([(key.clone(), value)])).is_some();
        let part = part_that_fits(value, &one);
        if part.as_ref() != Some(value) {
            lost.push(name);
        }
        if let Some(part) = part {
            kept.insert(key.clone(), part);
        }
    }
    // Each fits by itself and has one name, so together they do too.
    let settings = read(&kept).unwrap_or_else(|| {
        lost = names.into_iter().collect();
        Settings::default()
    });
    lost.sort();
    (settings, lost)
}

impl Settings {
    /// Puts the setting `lost`, whose value couldn't be read, on its quieter side when
    /// that isn't its default: nothing goes out of this PC, is written down or is deleted
    /// because its switch couldn't be read. What else lets others in is off by default.
    pub(super) fn go_quiet(&mut self, lost: &str) {
        match lost {
            "autoClipboard" => self.auto_clipboard = false,
            "clipboardHistory" => self.clipboard_history = false,
            "dailyCount" => self.daily_count = false,
            "flowFollowClipboard" => self.flow_follow_clipboard = false,
            // An app on these lists that isn't known any more: its copies would go out,
            // or be written down.
            "clipboardExcludedApps" => {
                self.auto_clipboard = false;
                self.clipboard_history = false;
                self.flow_follow_clipboard = false;
            }
            "clipboardHistoryExcludedApps" => self.clipboard_history = false,
            // What's older than these goes at once, and doesn't come back.
            "notificationHistoryDays" => self.notification_history_days = 30,
            "timelineRetentionDays" => self.timeline_retention_days = 0,
            // Switches that hold something back.
            "agentReadOnly" => self.agent_read_only = true,
            "hideFromScreenCapture" => self.hide_from_screen_capture = true,
            "quietWhenLocked" => self.quiet_when_locked = true,
            // The one that lets the PC in on a phone and is on by default.
            "usbDebugging" => self.usb_debugging = false,
            _ => {}
        }
    }

    /// The defaults for someone whose choices can't be read: nothing is shared or
    /// written down until it's turned on again.
    pub(super) fn quiet() -> Settings {
        let mut settings = Settings::default();
        for key in [
            "autoClipboard",
            "clipboardHistory",
            "dailyCount",
            "flowFollowClipboard",
            "notificationHistoryDays",
            "timelineRetentionDays",
            "usbDebugging",
        ] {
            settings.go_quiet(key);
        }
        settings
    }

    /// These settings, with the ones named in `keys` as `other` has them.
    pub(super) fn with_from(&self, other: &Settings, keys: &[String]) -> serde_json::Result<Settings> {
        let (mut mine, mut theirs) = (settings_object(self)?, settings_object(other)?);
        for key in keys {
            match theirs.remove(key) {
                Some(value) => mine.insert(key.clone(), value),
                None => mine.remove(key),
            };
        }
        serde_json::from_value(Value::Object(mine))
    }
}

/// What went wrong with the settings when the app started, to say once.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trouble {
    /// Some values didn't fit and were reset.
    SomeLost,
    /// The file couldn't be used; the last copy of the settings was.
    FromCopy,
    /// Neither could: these are the quiet defaults.
    StartedOver,
}

/// The settings files set aside, at most.
const MAX_SET_ASIDE: usize = 10;
/// What starts the name of one; the day follows.
const SET_ASIDE: &str = "desktop-settings.old-";

/// The day `secs` (Unix time) is in, as `2026-12-28` (UTC).
fn day_of(secs: u64) -> String {
    // Days since 0000-03-01, so a leap day ends its year (Howard Hinnant's `civil_from_days`).
    let days = secs / 86_400 + 719_468;
    let era = days / 146_097;
    let day_of_era = days % 146_097;
    let year_of_era = (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted + 2) / 5 + 1;
    let month = if shifted < 10 { shifted + 3 } else { shifted - 9 };
    let year = year_of_era + era * 400 + u64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

/// Keeps the settings file at `path`, which can't be used as it is, beside it under
/// today's date. Never over one kept before, and not twice: a start that was cut off
/// here finds it kept already. The file itself stays until the settings replace it.
pub(super) fn keep_original(path: &Path) {
    let Some(dir) = path.parent() else { return };
    let mut kept: Vec<(std::time::SystemTime, PathBuf)> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.file_name().to_string_lossy().starts_with(SET_ASIDE))
        .map(|entry| {
            let at = entry.metadata().and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH);
            (at, entry.path())
        })
        .collect();
    let Ok(bytes) = fs::read(path) else { return };
    if kept.iter().any(|(_, old)| fs::read(old).is_ok_and(|old| old == bytes)) {
        return;
    }
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let day = day_of(now);
    let free = (1..1_000)
        .map(|n| if n == 1 { format!("{SET_ASIDE}{day}.json") } else { format!("{SET_ASIDE}{day}-{n}.json") })
        .map(|name| dir.join(name))
        .find(|path| fs::symlink_metadata(path).is_err());
    let Some(aside) = free else { return };
    // A second name for the same file needs no room on a full disk. Saving puts a new
    // file in the old one's place and never writes into it, so this one stays as it is.
    if let Err(e) = fs::hard_link(path, &aside).or_else(|_| fs::copy(path, &aside).map(drop)) {
        tracing::warn!(error = %e, "can't keep the settings file that couldn't be read");
        let _ = fs::remove_file(&aside);
        return;
    }
    kept.sort();
    for (_, old) in kept.iter().take((kept.len() + 1).saturating_sub(MAX_SET_ASIDE)) {
        let _ = fs::remove_file(old);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn older_names_are_the_setting_they_name() {
        assert_eq!(current_name("clipboard_sync"), "autoClipboard");
        assert_eq!(current_name("auto_clipboard"), "autoClipboard");
        assert_eq!(current_name("autoClipboard"), "autoClipboard");
        assert_eq!(current_name("accent"), "seed");
    }

    #[test]
    fn days_are_named_by_the_calendar() {
        assert_eq!(day_of(0), "1970-01-01");
        assert_eq!(day_of(951_782_400), "2000-02-29");
        assert_eq!(day_of(1_798_416_000), "2026-12-28");
        assert_eq!(day_of(1_798_761_600), "2027-01-01");
    }

    #[test]
    fn someone_whose_choices_cant_be_read_shares_nothing() {
        let quiet = Settings::quiet();
        assert!(!quiet.auto_clipboard && !quiet.flow_follow_clipboard && !quiet.clipboard_history);
        assert!(!quiet.daily_count && !quiet.sync_passwords && !quiet.discord_presence);
        assert!(!quiet.share_pc_storage && !quiet.forward_pc_notifications_to_phone);
        assert!(!quiet.stream_pc_audio_to_phone && !quiet.local_api_enabled && !quiet.local_api_private);
        assert!(!quiet.agent_access_enabled);
        assert_eq!((quiet.timeline_retention_days, quiet.notification_history_days), (0, 30));
        assert_eq!(quiet.clone().sanitized(), quiet);
    }
}
