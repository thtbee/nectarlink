// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Says once, with a pop-up, that the settings or the database couldn't be read when the
//! app started, and what NectarLink did about it.

use std::time::Duration;

use nectarlink_core::{Node, RestoredStorage};

use crate::{i18n::tr, platform::toast, settings::Trouble};

const TOAST_GROUP: &str = "stored_data";
/// The app's language is there by then, and so is what shows pop-ups.
const AFTER_START: Duration = Duration::from_secs(3);

/// Says what was wrong with the settings.
pub fn tell_about_settings(trouble: Option<Trouble>) {
    let Some(trouble) = trouble else { return };
    // The file is read before the log is open.
    tracing::warn!(?trouble, "the settings couldn't be read as they were");
    nectarlink_core::threads::spawn("settings-trouble", move || {
        std::thread::sleep(AFTER_START);
        let body = match trouble {
            Trouble::SomeLost => tr!("StoredData", "Some of them couldn't be read and were reset."),
            Trouble::FromCopy => {
                tr!("StoredData", "The file was damaged, so NectarLink went back to its last copy.")
            }
            Trouble::StartedOver => {
                tr!("StoredData", "The file was damaged, so they were reset, with clipboard sharing off.")
            }
        };
        show("settings", tr!("StoredData", "Check your settings"), body);
    });
}

/// Says that the database was made anew, if it was.
pub fn tell_about_database(node: Node) {
    nectarlink_core::threads::spawn("database-trouble", move || {
        std::thread::sleep(AFTER_START);
        let Some(from) = node.take_restored_storage() else { return };
        if from == RestoredStorage::BeforeUpdate {
            show(
                "database",
                tr!("StoredData", "NectarLink uses its copy from before the update"),
                tr!(
                    "StoredData",
                    "Changes since then are missing, and so are chats from your phone's apps. Unsent items are paused."
                ),
            );
            return;
        }
        let body = match from {
            RestoredStorage::Pairings => {
                tr!("StoredData", "Your devices are still paired, but some history may be gone.")
            }
            RestoredStorage::Copy => {
                tr!(
                    "StoredData",
                    "NectarLink went back to its copy from the last update. Check your devices in Settings."
                )
            }
            RestoredStorage::Nothing | RestoredStorage::BeforeUpdate => {
                tr!("StoredData", "Please pair your devices again.")
            }
        };
        show("database", tr!("StoredData", "NectarLink's database was damaged"), body);
    });
}

/// Says that something the user wants gone at each start is still here.
pub fn tell_about_start_empty() {
    nectarlink_core::threads::spawn("start-empty-trouble", || {
        std::thread::sleep(AFTER_START);
        show(
            "start-empty",
            tr!("StoredData", "Some history couldn't be cleared"),
            tr!("StoredData", "You can clear it in Settings, under Storage and privacy."),
        );
    });
}

/// Says that a newer version changed the database and this one can't use it, also when no window is
/// open. The text is for the window.
pub fn tell_its_newer() -> String {
    let body = tr!(
        "StoredData",
        "A newer version changed your data, so this one can't read it. The next update brings it back."
    );
    let said = body.clone();
    nectarlink_core::threads::spawn("database-newer", move || {
        std::thread::sleep(AFTER_START);
        show("database", tr!("StoredData", "NectarLink can't open your data"), said);
    });
    body
}

fn show(key: &str, title: String, body: String) {
    toast::show(toast::Toast {
        device: TOAST_GROUP.into(),
        key: key.into(),
        title,
        body,
        attribution: "NectarLink".into(),
        icon: None,
        image: None,
        actions: Vec::new(),
        reply: None,
        silent: true,
        progress: None,
        call: false,
        persistent: false,
    });
}
