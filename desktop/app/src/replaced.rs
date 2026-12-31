// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! A phone whose app was reinstalled is a new device to this PC once it's
//! paired again. The core recognises it and moves its switches and Timeline.
//! What this app keeps by device ID moves here: synced folders, the photo
//! and contacts backups, the settings made for that phone, and the agents kept to it.
//!
//! This runs before anything hears that the old identity was removed, which
//! is when modules let go of what they keep for a device.

use nectarlink_core::{DeviceId, Node};

use crate::{core_host, state::Changes};

/// Moves what's still kept under an identity a phone no longer has. Also run
/// at the start and after missed events, in case the app stopped in between.
pub fn move_kept(node: &Node) {
    let replaced = match node.replaced_devices() {
        Ok(replaced) => replaced,
        Err(e) => {
            tracing::warn!(error = %e, "can't tell which devices were paired again");
            return;
        }
    };
    let moved = replaced.into_iter().filter(|(old, new)| move_one(*old, *new)).count();
    if moved > 0 {
        tracing::info!(moved, "moved what's kept for a phone that was paired again");
        core_host::host().hub.changed(Changes::PREFS | Changes::DEVICES);
        crate::folder_sync::wake_poller();
        // A rule for that phone names its new ID now: the core has to miss that one soon.
        crate::automations::sync_disconnect_waits();
    }
}

fn move_one(old: DeviceId, new: DeviceId) -> bool {
    let data_dir = &core_host::host().data_dir;
    crate::webcam::move_device(old, new);
    crate::phone_mic::move_device(old, new);
    core_host::host().hub.update(|s| s.move_app_senders(old, new));
    let mut moved = crate::photo_backup::move_device(old, new);
    moved |= crate::contacts_backup::move_device(old, new);
    moved |= crate::settings::move_device(data_dir, &old.to_string(), &new.to_string());
    moved |= crate::messages_local::move_device(old, new);
    moved |= crate::calls::move_chosen_sim(old, new);
    moved |= crate::hotspot::move_network(old, new);
    moved |= crate::keymap::move_profiles(old, new);
    moved |= crate::agents::move_device(old, new);
    moved |= crate::iphone_bridge::move_device(old, new);
    moved |= crate::mirror::move_windows(old, new);
    moved |= crate::hdc::move_device(old, new);
    moved |= crate::messages::move_kept(old, new);
    moved |= crate::texts_backup::move_device(old, new);
    moved
}

/// The ID `device` has now: another one if it was paired again since, as for a shortcut made
/// before that.
pub fn id_now(device: DeviceId) -> DeviceId {
    if core_host::host().hub.read(|s| s.device(&device).is_some()) {
        return device;
    }
    let replaced = core_host::node().and_then(|node| node.replaced_devices().ok()).unwrap_or_default();
    follow(device, &replaced)
}

/// `replaced` has each old ID with the one after it.
fn follow(device: DeviceId, replaced: &[(DeviceId, DeviceId)]) -> DeviceId {
    replaced.iter().find(|(old, _)| *old == device).map_or(device, |(_, new)| *new)
}

#[cfg(test)]
mod tests {
    use std::{collections::BTreeSet, path::Path};

    use super::*;

    /// Files kept by device that move, with the call in [`move_one`] that does it.
    const MOVES: &[(&str, &str)] = &[
        ("agents.rs", "crate::agents::move_device("),
        ("calls/page.rs", "crate::calls::move_chosen_sim("),
        ("contacts_backup.rs", "crate::contacts_backup::move_device("),
        ("hdc/saved.rs", "crate::hdc::move_device("),
        ("hotspot.rs", "crate::hotspot::move_network("),
        ("iphone_bridge/mod.rs", "crate::iphone_bridge::move_device("),
        ("iphone_calls/mod.rs", "crate::iphone_bridge::move_device("),
        ("iphone_texts/mod.rs", "crate::iphone_bridge::move_device("),
        ("keymap/store.rs", "crate::keymap::move_profiles("),
        ("messages_local.rs", "crate::messages_local::move_device("),
        ("mirror/state.rs", "crate::mirror::move_windows("),
        ("photo_backup.rs", "crate::photo_backup::move_device("),
        ("texts_backup.rs", "crate::texts_backup::move_device("),
    ];

    /// Files with a device in them that stay, and why.
    const STAYS: &[(&str, &str)] = &[
        ("adb_commands.rs", "saves an output where the user says"),
        ("app_shortcuts.rs", "pictures; a shortcut finds the device by `id_now`"),
        ("badges.rs", "a phone read for the first time has nothing new"),
        ("bootstrap/startup.rs", "keeps nothing by device"),
        ("camera_window.rs", "one place for the window, whichever phone it shows"),
        ("chat_paste.rs", "files on their way, and their notes move in the core"),
        ("folder_sync/baseline.rs", "by the rule's ID, and the rules move with the settings"),
        ("linux/storage/kept.rs", "changes that never reached the phone, listed where they are"),
        ("mac/storage/server.rs", "files on their way"),
        ("media.rs", "covers, fetched again"),
        ("messages/state.rs", "a phone read for the first time has nothing new"),
        ("messages/threads.rs", "pictures, fetched again"),
        ("mirror/apps.rs", "the phone's list, fetched again"),
        ("mirror_drag/jobs.rs", "files on their way"),
        ("notification_store.rs", "the phone lists them again; the apps' senders move in the hub"),
        ("notifications.rs", "pictures, sent again"),
        ("phone_picker.rs", "a file being picked"),
        ("phone_picture.rs", "the phone's wallpaper, sent again"),
        ("storage/imp/win/names.rs", "a folder is only ever the device's it came from"),
        ("storage/imp/win/newer.rs", "a folder is only ever the device's it came from"),
        ("storage/imp/win/owners.rs", "a folder is only ever the device's it came from"),
        ("storage_thumbs.rs", "thumbnails, fetched again"),
    ];

    /// The files under `dir` that write into the app's data folder and know of devices.
    fn keep_by_device(dir: &Path, root: &Path, found: &mut BTreeSet<String>) {
        const WRITES: &[&str] = &[
            "fs::write",
            "fs::rename",
            "state_file::write",
            "write_private",
            "create_private_file",
            "write_json",
            "File::create",
            "Vault::",
            "SealedList",
        ];
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            let name = path.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/");
            if name.contains("tests") {
                continue;
            }
            if path.is_dir() {
                keep_by_device(&path, root, found);
            } else if name.ends_with(".rs") {
                let text = std::fs::read_to_string(&path).unwrap().replace('\r', "");
                let text = text.split("#[cfg(test)]\nmod tests {").next().unwrap();
                let code: String = text
                    .lines()
                    .filter(|line| !line.trim_start().starts_with("//"))
                    .collect::<Vec<_>>()
                    .join("\n");
                let has = |what: &str| code.contains(what);
                let folder = has("data_dir") || has("DATA_DIR") || has("files_dir");
                if has("DeviceId") && folder && WRITES.iter().any(|write| has(write)) {
                    found.insert(name);
                }
            }
        }
    }

    #[test]
    fn whatever_is_kept_for_a_device_goes_along_or_says_why_not() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut found = BTreeSet::new();
        keep_by_device(&root, &root, &mut found);
        // This one only names them.
        found.remove("replaced.rs");
        let listed: BTreeSet<String> =
            MOVES.iter().chain(STAYS).map(|(file, _)| (*file).to_owned()).collect();
        assert_eq!(listed.len(), MOVES.len() + STAYS.len(), "a file is listed twice");
        assert_eq!(
            found, listed,
            "what's kept for a device moves in `move_one` when it's paired again, or is listed here \
             with the reason why it stays"
        );
        let source = include_str!("replaced.rs");
        let from = source.find("fn move_one(").unwrap();
        let moves = &source[from..from + source[from..].find("\n}").unwrap()];
        for (file, call) in MOVES {
            assert!(moves.contains(call), "{file} doesn't move");
        }
    }

    #[test]
    fn a_shortcut_from_before_finds_the_device_as_it_is_now() {
        let [old, new, other] = [1, 2, 3].map(|n| DeviceId([n; 32]));
        assert_eq!(follow(old, &[(other, old), (old, new)]), new);
        assert_eq!(follow(other, &[(old, new)]), other, "never paired again");
    }
}
