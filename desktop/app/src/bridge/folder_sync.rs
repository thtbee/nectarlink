// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! `FolderSync`: QML singleton for Settings › Files › Synced folders
//! (crate::folder_sync): what each rule's row says, and what the sheet needs
//! to know before it adds or changes one. The rules themselves are saved by
//! `Preferences`.

use std::pin::Pin;

use cxx_qt::Threading;
use cxx_qt_lib::QString;

use crate::{core_host, folder_sync, folder_sync::FolderSyncRule, settings, state::Changes};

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
        /// What the rows say, as JSON: `{ "<rule>": { "text", "warn" } }`.
        #[qproperty(QString, notes)]
        /// The paired phones a rule can sync with, as JSON: `[{ "id", "name" }]`.
        #[qproperty(QString, phones)]
        type FolderSync = super::FolderSyncRust;
    }

    impl cxx_qt::Threading for FolderSync {}
    impl cxx_qt::Initialize for FolderSync {}

    unsafe extern "RustQt" {
        /// Where each of `folders` (a JSON array of phone folders) goes on
        /// this PC, as a JSON array in the same order. `rule` is the one
        /// being edited, or empty.
        #[qinvokable]
        #[cxx_name = "foldersFor"]
        fn folders_for(
            self: &FolderSync,
            phone: &QString,
            rule: &QString,
            folders: &QString,
            base: &QString,
            keep_names: bool,
        ) -> QString;
        /// Why `folders` can't sync with `pc_folders` this way, or an empty
        /// string when they can.
        #[qinvokable]
        fn problem(
            self: &FolderSync,
            phone: &QString,
            rule: &QString,
            folders: &QString,
            pc_folders: &QString,
            mode: &QString,
        ) -> QString;
        /// Makes `rule` sync with another phone.
        #[qinvokable]
        #[cxx_name = "setPhone"]
        fn set_phone(self: &FolderSync, rule: &QString, phone: &QString);
    }
}

#[derive(Default)]
pub struct FolderSyncRust {
    notes: QString,
    phones: QString,
}

impl cxx_qt::Initialize for qobject::FolderSync {
    fn initialize(self: Pin<&mut Self>) {
        let _step = crate::open_steps::step("FolderSync");
        super::subscribe(
            self.qt_thread(),
            Changes::FOLDER_SYNC | Changes::DEVICES | Changes::STATUS,
            Self::refresh,
        );
    }
}

fn list(json: &QString) -> Vec<String> {
    serde_json::from_str(&String::from(json)).unwrap_or_default()
}

/// The saved rules but the one being edited.
fn other_rules(rule: &QString) -> Vec<FolderSyncRule> {
    let id = String::from(rule);
    let mut rules = settings::folder_sync_rules();
    rules.retain(|r| r.id != id);
    rules
}

/// PC folders that belong to other pairs than those `phone` has with `folders`.
fn taken(others: &[FolderSyncRule], phone: &str, folders: &[String]) -> Vec<String> {
    others
        .iter()
        .filter(|r| !(r.phone_id == phone && folders.contains(&r.phone_folder)))
        .map(|r| r.pc_folder.clone())
        .collect()
}

impl qobject::FolderSync {
    pub fn refresh(mut self: Pin<&mut Self>) {
        let notes = QString::from(&folder_sync::notes_json());
        if *self.notes() != notes {
            self.as_mut().set_notes(notes);
        }
        let phones: Vec<_> = core_host::host().hub.read(|s| {
            s.devices
                .iter()
                .filter(|d| !d.is_pc() && !s.rules_out(&d.id, "files.storage"))
                .map(|d| serde_json::json!({ "id": d.id.to_string(), "name": s.name_of(&d.id) }))
                .collect()
        });
        let phones = QString::from(&serde_json::Value::Array(phones).to_string());
        if *self.phones() != phones {
            self.as_mut().set_phones(phones);
        }
    }

    pub fn folders_for(
        &self,
        phone: &QString,
        rule: &QString,
        folders: &QString,
        base: &QString,
        keep_names: bool,
    ) -> QString {
        let folders = list(folders);
        let taken = taken(&other_rules(rule), String::from(phone).trim(), &folders);
        let places = folder_sync::pc_folders_for(&folders, &String::from(base), keep_names, &taken);
        QString::from(&serde_json::Value::from(places).to_string())
    }

    pub fn problem(
        &self,
        phone: &QString,
        rule: &QString,
        folders: &QString,
        pc_folders: &QString,
        mode: &QString,
    ) -> QString {
        let (phone, mode) = (String::from(phone), String::from(mode));
        let wanted: Vec<_> = list(folders)
            .into_iter()
            .zip(list(pc_folders))
            .map(|(folder, pc)| FolderSyncRule::between(&phone, folder, pc, &mode))
            .collect();
        let clash = folder_sync::first_clash(&wanted, &folder_sync::rules_with_a_phone(other_rules(rule)));
        QString::from(&clash.map(|clash| folder_sync::clash_text(&clash)).unwrap_or_default())
    }

    pub fn set_phone(&self, rule: &QString, phone: &QString) {
        let Some(phone) = super::parse_device(phone) else { return };
        folder_sync::set_phone(&String::from(rule), phone);
        core_host::host().hub.changed(Changes::PREFS);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_synced_already_keeps_its_place_in_the_sheet() {
        let rule = FolderSyncRule::between("p", "DCIM/Camera".into(), "D:/Camera".into(), "two_way");
        let folders = ["DCIM/Camera".to_owned()];
        assert!(taken(std::slice::from_ref(&rule), "p", &folders).is_empty(), "so the sheet can say so");
        assert_eq!(taken(std::slice::from_ref(&rule), "p", &["Pictures/Camera".into()]), ["D:/Camera"]);
        assert_eq!(taken(&[rule], "another phone", &folders), ["D:/Camera"]);
    }
}
