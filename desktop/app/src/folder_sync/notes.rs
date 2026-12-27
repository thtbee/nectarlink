// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! What the last pass of each rule left undone, for its row in Settings.

use super::*;

/// What the user should know about a rule, as its last pass found it.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct RuleNotes {
    /// Why it doesn't run at all.
    pub stopped: Option<String>,
    /// Folders that couldn't be read.
    pub unreadable: usize,
    /// Files gone from the phone that the Recycle Bin can't take.
    pub no_bin: usize,
    /// Files on the phone that this PC's drive has no room for.
    pub no_room: usize,
    /// Files that went missing at once, more than anyone deletes by hand.
    pub too_many: usize,
    /// Conflict copies in the two folders.
    pub conflicts: usize,
    /// Folders past the third level.
    pub too_deep: usize,
    /// Files whose name this PC can't store.
    pub unstorable: usize,
}

impl RuleNotes {
    pub(super) fn stopped(reason: String) -> Self {
        Self { stopped: Some(reason), ..Self::default() }
    }

    /// Whether something needs the user.
    pub(super) fn warns(&self) -> bool {
        self.stopped.is_some() || self.unreadable + self.no_bin + self.no_room > 0
    }

    pub(super) fn text(&self) -> String {
        if let Some(reason) = &self.stopped {
            return reason.clone();
        }
        let mut lines = Vec::new();
        if self.unreadable > 0 {
            lines.push(tr!(
                "FolderSync",
                "Folders that couldn't be read: %1. Their files are left alone, and deletions wait.",
                self.unreadable
            ));
        }
        if self.no_room > 0 {
            lines.push(tr!(
                "FolderSync",
                "There isn't enough room on this PC for files from the phone: %1. They come over once there is.",
                self.no_room
            ));
        }
        if self.no_bin > 0 {
            lines.push(tr!(
                "FolderSync",
                "Files deleted on the phone that stay on this PC, as the Recycle Bin can't take them: %1.",
                self.no_bin
            ));
        }
        if self.too_many > 0 {
            lines.push(tr!(
                "FolderSync",
                "%1 files went missing at once, so none were deleted on the other side.",
                self.too_many
            ));
        }
        if self.conflicts > 0 {
            lines.push(tr!(
                "FolderSync",
                "Files changed on both sides: %1. The other version is beside each, with “conflict” in its name.",
                self.conflicts
            ));
        }
        if self.too_deep > 0 {
            lines.push(tr!(
                "FolderSync",
                "Folders that aren't synced, as they're more than 3 folders deep: %1.",
                self.too_deep
            ));
        }
        if self.unstorable > 0 {
            lines.push(tr!(
                "FolderSync",
                "Items on the phone with a name this PC can't store: %1.",
                self.unstorable
            ));
        }
        lines.join("\n")
    }
}

fn notes() -> std::sync::MutexGuard<'static, HashMap<String, RuleNotes>> {
    static NOTES: OnceLock<Mutex<HashMap<String, RuleNotes>>> = OnceLock::new();
    NOTES.get_or_init(Mutex::default).lock().unwrap_or_else(|e| e.into_inner())
}

/// Keeps what a pass found about a rule, and shows it.
pub(super) fn note(rule: &str, mut found: RuleNotes) {
    let changed = {
        let mut notes = notes();
        // The next pass finds those files on both sides again. Kept until the
        // app restarts or the rule changes: the user hasn't seen it yet.
        if found.stopped.is_none() && found.too_many == 0 {
            found.too_many = notes.get(rule).map_or(0, |before| before.too_many);
        }
        notes.insert(rule.to_owned(), found.clone()) != Some(found)
    };
    if changed {
        changed_notes();
    }
}

/// A rule that can run again: its next pass says how it went.
pub(super) fn clear_stopped(rule: &str) {
    if notes().get(rule).is_some_and(|n| n.stopped.is_some()) {
        forget_notes(rule);
    }
}

pub(super) fn forget_notes(rule: &str) {
    if notes().remove(rule).is_some() {
        changed_notes();
    }
}

fn changed_notes() {
    if let Some(host) = core_host::try_host() {
        host.hub.changed(crate::state::Changes::FOLDER_SYNC);
    }
}

/// Every rule's note as JSON: `{ "<rule>": { "text", "warn" } }`. A rule with
/// nothing to say isn't in it.
pub fn notes_json() -> String {
    let notes: serde_json::Map<String, serde_json::Value> = notes()
        .iter()
        .map(|(rule, found)| (rule, found.text(), found.warns()))
        .filter(|(_, text, _)| !text.is_empty())
        .map(|(rule, text, warn)| (rule.clone(), serde_json::json!({ "text": text, "warn": warn })))
        .collect();
    serde_json::Value::Object(notes).to_string()
}
