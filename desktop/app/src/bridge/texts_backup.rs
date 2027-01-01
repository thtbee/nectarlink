// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! `TextsBackup`: QML singleton for Settings › Messages › Texts and calls
//! backup (crate::texts_backup): each paired phone's backup, and each backup
//! of a phone no longer paired, what it holds, and what it's doing.

use crate::i18n::tr;
use std::{collections::HashSet, path::PathBuf, pin::Pin};

use cxx_qt::Threading;
use cxx_qt_lib::{QString, QUrl};
use nectarlink_core::{DeviceId, LinkState, backup::BackupSet};

use crate::{
    core_host,
    state::Changes,
    texts_backup::{self, Activity, Summary},
};

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    unsafe extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        /// The paired phones and their backups, then the backups of phones no
        /// longer paired, as JSON: `[{ "id", "name", "paired", "online",
        /// "allowed", "exists", "busy", "lastBackup" (Unix ms, 0 for none),
        /// "status", "problem", "note" }]`.
        #[qproperty(QString, phones)]
        type TextsBackup = super::TextsBackupRust;
    }

    impl cxx_qt::Threading for TextsBackup {}
    impl cxx_qt::Initialize for TextsBackup {}

    unsafe extern "RustQt" {
        #[qinvokable]
        #[cxx_name = "backUpNow"]
        fn back_up_now(self: &TextsBackup, device: &QString);
        /// Saves the backup to a file picked in a FileDialog (a `file:` URL).
        #[qinvokable]
        #[cxx_name = "exportTo"]
        fn export_to(self: &TextsBackup, device: &QString, url: &QString);
        #[qinvokable]
        #[cxx_name = "deleteBackup"]
        fn delete_backup(self: &TextsBackup, device: &QString);
        /// The file offered when saving (a `file:` URL in Documents), named for
        /// the phone and `date` (the day, as the user reads it).
        #[qinvokable]
        #[cxx_name = "suggestedFile"]
        fn suggested_file(self: &TextsBackup, device: &QString, date: &QString) -> QString;
    }
}

#[derive(Default)]
pub struct TextsBackupRust {
    phones: QString,
}

impl cxx_qt::Initialize for qobject::TextsBackup {
    fn initialize(self: Pin<&mut Self>) {
        let _step = crate::open_steps::step("TextsBackup");
        super::subscribe(
            self.qt_thread(),
            Changes::TEXTS_BACKUP | Changes::DEVICES | Changes::CAPABILITIES | Changes::STATUS,
            Self::refresh,
        );
    }
}

/// What a phone's backup holds or is doing, in a few words, and whether it's a problem.
fn status(summary: &Summary, allowed: bool, online: bool, phone: &str) -> (String, bool) {
    match &summary.activity {
        Activity::Problem(text) => return (text.clone(), true),
        Activity::Running { set, seen } => {
            let text = match set {
                BackupSet::Sms => tr!("TextsBackup", "Backing up texts, %1 looked at", seen),
                BackupSet::Mms => tr!("TextsBackup", "Backing up picture messages, %1 looked at", seen),
                BackupSet::Calls => tr!("TextsBackup", "Backing up call history, %1 looked at", seen),
            };
            return (text, false);
        }
        Activity::Exporting => return (tr!("TextsBackup", "Saving the file…"), false),
        Activity::Exported(path) => {
            return (tr!("TextsBackup", "Saved to %1", path.display()), false);
        }
        Activity::Idle => {}
    }
    if summary.exists {
        let c = summary.counts;
        return (
            tr!("TextsBackup", "Texts: %1 · Picture messages: %2 · Calls: %3", c.sms, c.mms, c.calls),
            false,
        );
    }
    let text = if !allowed {
        tr!("TextsBackup", "Off. Turn on Back up texts and calls for %1 above.", phone)
    } else if !online {
        tr!("TextsBackup", "Waiting for %1", phone)
    } else {
        tr!("TextsBackup", "Not backed up yet")
    };
    (text, false)
}

/// What the last backup left out, if anything, and that the phone is no
/// longer paired.
fn note(summary: &Summary, paired: bool) -> String {
    let mut parts = Vec::new();
    if !paired {
        parts.push(tr!("TextsBackup", "No longer paired. The backup stays on this PC until you delete it."));
    }
    if !summary.failed.is_empty() {
        parts.push(tr!("TextsBackup", "Part of the last backup didn't finish. It tries again later."));
    }
    let skipped = |set| summary.skipped.contains(&set);
    if skipped(BackupSet::Sms) || skipped(BackupSet::Mms) {
        parts.push(tr!(
            "TextsBackup",
            "Texts were left out: the phone doesn't let NectarLink read them, or Messages is off for it."
        ));
    }
    if skipped(BackupSet::Calls) {
        parts.push(tr!(
            "TextsBackup",
            "Call history was left out: the phone doesn't let NectarLink read it, or Calls is off for it."
        ));
    }
    if summary.unread > 0 {
        parts.push(tr!(
            "TextsBackup",
            "%1 picture messages couldn't be read this time. The next backup tries them again.",
            summary.unread
        ));
    }
    parts.join(" ")
}

/// The name shown for a backup whose phone is no longer paired.
fn unpaired_name(summary: &Summary) -> String {
    summary
        .phone
        .clone()
        .filter(|n| !n.trim().is_empty())
        .unwrap_or_else(|| tr!("TextsBackup", "A phone no longer paired"))
}

impl qobject::TextsBackup {
    pub fn refresh(mut self: Pin<&mut Self>) {
        let (paired, mut phones): (HashSet<DeviceId>, Vec<_>) = core_host::host().hub.read(|s| {
            let phones: Vec<_> = s
                .devices
                .iter()
                .filter(|d| !d.is_pc() && !s.rules_out(&d.id, "messages.backup"))
                .map(|d| {
                    (
                        d.id,
                        Some(s.name_of(&d.id).unwrap_or_else(|| d.info.name.clone())),
                        matches!(d.link, LinkState::Online { .. }),
                    )
                })
                .collect();
            (s.devices.iter().map(|d| d.id).collect(), phones)
        });
        // Backups of phones no longer paired, after the paired ones: still the user's to save or delete.
        phones.extend(
            texts_backup::stored_devices()
                .into_iter()
                .filter(|id| !paired.contains(id))
                .map(|id| (id, None, false)),
        );
        let list: Vec<_> = phones
            .into_iter()
            .map(|(id, name, online)| {
                let summary = texts_backup::summary(id);
                let is_paired = name.is_some();
                let name = name.unwrap_or_else(|| unpaired_name(&summary));
                let allowed = is_paired && texts_backup::allowed(id);
                let (text, problem) = status(&summary, allowed, online, &name);
                let busy = matches!(summary.activity, Activity::Running { .. } | Activity::Exporting);
                serde_json::json!({
                    "id": id.to_string(),
                    "name": name,
                    "paired": is_paired,
                    "online": online,
                    "allowed": allowed,
                    "exists": summary.exists,
                    "busy": busy,
                    "lastBackup": summary.last_backup.unwrap_or(0),
                    "status": text,
                    "problem": problem,
                    "note": note(&summary, is_paired),
                })
            })
            .collect();
        let json = QString::from(&serde_json::Value::Array(list).to_string());
        if *self.phones() != json {
            self.as_mut().set_phones(json);
        }
    }

    pub fn back_up_now(&self, device: &QString) {
        if let Some(id) = super::parse_device(device) {
            texts_backup::back_up_now(id);
        }
    }

    pub fn export_to(&self, device: &QString, url: &QString) {
        let Some(id) = super::parse_device(device) else { return };
        let raw = QUrl::from(url)
            .to_local_file()
            .map(|p| String::from(&p))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| String::from(url));
        let path = PathBuf::from(raw.trim());
        if path.is_absolute() {
            texts_backup::export_to(id, path);
        }
    }

    pub fn delete_backup(&self, device: &QString) {
        if let Some(id) = super::parse_device(device) {
            texts_backup::delete(id);
        }
    }

    pub fn suggested_file(&self, device: &QString, date: &QString) -> QString {
        let name = super::parse_device(device)
            .and_then(|id| {
                core_host::host().hub.read(|s| s.name_of(&id)).or_else(|| texts_backup::summary(id).phone)
            })
            .unwrap_or_default();
        // The day as the user reads it may hold slashes: not in a file name.
        let date: String =
            String::from(date).chars().map(|c| if "/\\:".contains(c) { '-' } else { c }).collect();
        let folder = dirs::document_dir().or_else(dirs::home_dir).unwrap_or_default();
        let path = folder.join(texts_backup::export_file_name(&name, &date));
        QUrl::from_local_file(&QString::from(&*path.to_string_lossy())).to_qstring()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nectarlink_core::backup::Counts;

    #[test]
    fn status_says_what_the_backup_holds_or_is_doing() {
        let mut s = Summary::default();
        assert_eq!(
            status(&s, false, true, "Pixel").0,
            "Off. Turn on Back up texts and calls for Pixel above."
        );
        assert_eq!(status(&s, true, false, "Pixel").0, "Waiting for Pixel");
        assert_eq!(status(&s, true, true, "Pixel").0, "Not backed up yet");
        s.exists = true;
        s.counts = Counts { sms: 12, mms: 3, calls: 40 };
        assert_eq!(status(&s, true, true, "Pixel").0, "Texts: 12 · Picture messages: 3 · Calls: 40");
        s.activity = Activity::Running { set: BackupSet::Mms, seen: 7 };
        assert_eq!(status(&s, true, true, "Pixel").0, "Backing up picture messages, 7 looked at");
        s.activity = Activity::Problem("Broken".into());
        assert_eq!(status(&s, true, true, "Pixel"), ("Broken".to_owned(), true));
    }

    #[test]
    fn the_note_says_what_was_left_out() {
        let mut s = Summary::default();
        assert_eq!(note(&s, true), "");
        s.skipped = vec![BackupSet::Calls];
        s.unread = 2;
        let text = note(&s, true);
        assert!(text.starts_with("Call history was left out"), "{text}");
        assert!(
            text.ends_with(
                "2 picture messages couldn't be read this time. The next backup tries them again."
            )
        );
        s.failed = vec![BackupSet::Sms];
        assert!(note(&s, true).starts_with("Part of the last backup didn't finish."));
    }

    #[test]
    fn a_backup_of_a_phone_no_longer_paired_says_so_and_keeps_its_name() {
        let mut s =
            Summary { exists: true, counts: Counts { sms: 5, mms: 0, calls: 2 }, ..Summary::default() };
        assert_eq!(unpaired_name(&s), "A phone no longer paired");
        s.phone = Some("Pixel 8".into());
        assert_eq!(unpaired_name(&s), "Pixel 8");
        assert!(note(&s, false).starts_with("No longer paired."));
        assert_eq!(status(&s, false, false, "Pixel 8").0, "Texts: 5 · Picture messages: 0 · Calls: 2");
    }
}
