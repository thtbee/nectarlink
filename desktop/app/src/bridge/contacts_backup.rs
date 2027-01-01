// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! `ContactsBackup`: QML singleton for Settings › Messages › Contacts backup
//! (crate::contacts_backup): what each paired phone's backup holds and is doing.

use std::pin::Pin;

use cxx_qt::Threading;
use cxx_qt_lib::QString;
use nectarlink_core::LinkState;

use crate::{
    contacts_backup::{self, Activity, Summary},
    core_host,
    i18n::tr,
    state::Changes,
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
        /// The paired phones and their contacts backups, as JSON: `[{ "id",
        /// "name", "online", "allowed", "exists", "busy", "lastBackup" (Unix
        /// ms, 0 for none), "status", "note" }]`.
        #[qproperty(QString, phones)]
        type ContactsBackup = super::ContactsBackupRust;
    }

    impl cxx_qt::Threading for ContactsBackup {}
    impl cxx_qt::Initialize for ContactsBackup {}

    unsafe extern "RustQt" {
        #[qinvokable]
        #[cxx_name = "backUpNow"]
        fn back_up_now(self: &ContactsBackup, device: &QString);
        /// Shows the newest file in its folder.
        #[qinvokable]
        #[cxx_name = "showFile"]
        fn show_file(self: &ContactsBackup, device: &QString);
    }
}

#[derive(Default)]
pub struct ContactsBackupRust {
    phones: QString,
}

impl cxx_qt::Initialize for qobject::ContactsBackup {
    fn initialize(self: Pin<&mut Self>) {
        let _step = crate::open_steps::step("ContactsBackup");
        super::subscribe(
            self.qt_thread(),
            Changes::TEXTS_BACKUP | Changes::DEVICES | Changes::CAPABILITIES | Changes::STATUS,
            Self::refresh,
        );
    }
}

/// What a phone's backup holds or is doing, in a few words.
fn status(summary: &Summary, allowed: bool, online: bool, phone: &str) -> String {
    match (&summary.activity, summary.contacts) {
        (Activity::Problem(text), _) => text.clone(),
        (Activity::Running(so_far), _) => tr!("ContactsBackup", "Reading contacts, %1 so far", so_far),
        (Activity::Idle, Some(0)) => tr!("ContactsBackup", "There are no contacts on %1", phone),
        (Activity::Idle, Some(contacts)) => tr!("ContactsBackup", "Contacts: %1", contacts),
        (Activity::Idle, None) if !allowed => {
            tr!("ContactsBackup", "Off. Turn on Back up contacts for %1 above.", phone)
        }
        (Activity::Idle, None) if !online => tr!("ContactsBackup", "Waiting for %1", phone),
        (Activity::Idle, None) => tr!("ContactsBackup", "Not backed up yet"),
    }
}

/// What the last backup left out, if anything.
fn note(summary: &Summary) -> String {
    if summary.left_out == 0 {
        return String::new();
    }
    tr!(
        "ContactsBackup",
        "Contacts that couldn't be read: %1. The next backup tries them again.",
        summary.left_out
    )
}

impl qobject::ContactsBackup {
    pub fn refresh(mut self: Pin<&mut Self>) {
        let phones: Vec<_> = core_host::host().hub.read(|s| {
            s.devices
                .iter()
                .filter(|d| !d.is_pc() && !s.rules_out(&d.id, "contacts.backup"))
                .map(|d| {
                    (
                        d.id,
                        s.name_of(&d.id).unwrap_or_else(|| d.info.name.clone()),
                        matches!(d.link, LinkState::Online { .. }),
                    )
                })
                .collect()
        });
        let list: Vec<_> = phones
            .into_iter()
            .map(|(id, name, online)| {
                let summary = contacts_backup::summary(id);
                let allowed = contacts_backup::allowed(id);
                serde_json::json!({
                    "id": id.to_string(),
                    "name": name,
                    "online": online,
                    "allowed": allowed,
                    "exists": summary.exists,
                    "busy": matches!(summary.activity, Activity::Running(_)),
                    "lastBackup": summary.last_backup.unwrap_or(0),
                    "status": status(&summary, allowed, online, &name),
                    "note": note(&summary),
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
            contacts_backup::back_up_now(id);
        }
    }

    pub fn show_file(&self, device: &QString) {
        if let Some(id) = super::parse_device(device) {
            contacts_backup::show(id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_says_what_the_backup_holds_or_is_doing() {
        let mut s = Summary::default();
        assert_eq!(status(&s, false, true, "Pixel"), "Off. Turn on Back up contacts for Pixel above.");
        assert_eq!(status(&s, true, false, "Pixel"), "Waiting for Pixel");
        assert_eq!(status(&s, true, true, "Pixel"), "Not backed up yet");
        s.contacts = Some(0);
        assert_eq!(status(&s, true, true, "Pixel"), "There are no contacts on Pixel");
        s.contacts = Some(312);
        assert_eq!(status(&s, false, false, "Pixel"), "Contacts: 312");
        s.activity = Activity::Running(100);
        assert_eq!(status(&s, true, true, "Pixel"), "Reading contacts, 100 so far");
        s.activity = Activity::Problem("Broken".into());
        assert_eq!(status(&s, true, true, "Pixel"), "Broken");
    }

    #[test]
    fn the_note_says_how_many_were_left_out() {
        let mut s = Summary::default();
        assert_eq!(note(&s), "");
        s.left_out = 2;
        assert_eq!(note(&s), "Contacts that couldn't be read: 2. The next backup tries them again.");
    }
}
