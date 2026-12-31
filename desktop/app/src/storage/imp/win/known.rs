// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! [`Known`] over a restart. A program that saves by putting a new file in place, as Word does,
//! takes the placeholder away that says which of the phone's versions the file was made from. With
//! NectarLink closed nobody saw that, and the save went beside the phone's file as if both had
//! changed.
//!
//! What's written down can be a few seconds old, or older after a crash. That's safe: a file goes
//! over the phone's only while the phone still has the very version noted here, so an old note
//! leads to a second copy and never to a lost one. The notes go when the phone's folder does: what's
//! put in its place later has nothing to do with them.

use std::collections::BTreeMap;

use super::names::{KNOWN, file_for, read_json, write_json};
use super::*;

/// How long after a change it's written down, once for all until then.
const WRITTEN_AFTER: Duration = Duration::from_secs(3);

/// One writes at a time, so the newest is what stays.
static WRITING: Mutex<()> = Mutex::new(());

#[derive(Debug, Default)]
pub(super) struct KnownHere {
    known: Known,
    /// Where it's kept, and whose it is.
    kept: Option<(PathBuf, DeviceId)>,
    changed: bool,
    /// It's written down in a moment.
    waiting: bool,
}

impl KnownHere {
    pub(super) fn load(device: DeviceId) -> Self {
        let Some(file) = file_for(KNOWN, device) else { return Self::default() };
        Self { known: read(&file), kept: Some((file, device)), ..Self::default() }
    }

    pub(super) fn get(&self, rel: &str) -> Option<PhoneVersion> {
        self.known.get(rel)
    }

    pub(super) fn note(&mut self, rel: &str, version: PhoneVersion) {
        if self.known.get(rel) != Some(version) {
            self.known.note(rel, version);
            self.changed();
        }
    }

    pub(super) fn forget(&mut self, rel: &str) {
        self.shrinks(|known| known.forget(rel));
    }

    pub(super) fn forget_version(&mut self, rel: &str, version: PhoneVersion) {
        self.shrinks(|known| known.forget_version(rel, version));
    }

    pub(super) fn moved(&mut self, from: &str, to: &str) {
        self.known.moved(from, to);
        self.changed();
    }

    fn shrinks(&mut self, change: impl FnOnce(&mut Known)) {
        let before = self.known.0.len();
        change(&mut self.known);
        if self.known.0.len() != before {
            self.changed();
        }
    }

    fn changed(&mut self) {
        self.changed = true;
        let Some((_, device)) = self.kept else { return };
        if std::mem::replace(&mut self.waiting, true) {
            return;
        }
        core_host::spawn(async move {
            tokio::time::sleep(WRITTEN_AFTER).await;
            // Let go of meanwhile, it was written then.
            let Some(root) = get_active_root(&device) else { return };
            let _ = tokio::task::spawn_blocking(move || save(&root)).await;
        });
    }
}

fn read(file: &Path) -> Known {
    let noted: BTreeMap<String, (u64, i64)> = read_json(file);
    let versions = noted.into_iter().map(|(rel, (size, modified))| (rel, PhoneVersion { size, modified }));
    Known(versions.collect())
}

fn write(file: &Path, known: &Known) -> std::io::Result<()> {
    let noted: BTreeMap<&str, (u64, i64)> =
        known.0.iter().map(|(rel, version)| (rel.as_str(), (version.size, version.modified))).collect();
    write_json(file, &noted)
}

/// Writes down what's known of `root`'s files, if that changed.
pub(super) fn save(root: &ActiveRoot) {
    let _one = lock(&WRITING);
    let (file, known) = {
        let mut here = lock(&root.known);
        here.waiting = false;
        if !std::mem::take(&mut here.changed) {
            return;
        }
        let Some((file, _)) = &here.kept else { return };
        (file.clone(), Known(here.known.0.clone()))
    };
    if let Err(error) = write(&file, &known) {
        tracing::debug!(%error, "can't note which versions of the phone's files are here");
        lock(&root.known).changed = true;
    }
}

/// The phone's folder isn't one any more.
pub(super) fn clear(device: DeviceId, root: Option<&ActiveRoot>) {
    let _one = lock(&WRITING);
    if let Some(root) = root {
        lock(&root.known).kept = None;
    }
    if let Some(file) = file_for(KNOWN, device) {
        let _ = std::fs::remove_file(file);
    }
}

/// Forgets files that went while the app wasn't running: another one put there later isn't made
/// from them.
pub(super) fn forget_missing(root: &ActiveRoot) {
    let all: Vec<(String, PhoneVersion)> =
        lock(&root.known).known.0.iter().map(|(rel, version)| (rel.clone(), *version)).collect();
    for (rel, version) in all {
        if root.stop_watcher.load(Ordering::Relaxed) {
            return;
        }
        let there = std::fs::symlink_metadata(local_path(&root.root_path, &rel));
        if there.is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound) {
            lock(&root.known).forget_version(&rel, version);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_save_made_while_the_app_was_closed_takes_the_place_of_what_it_was_made_from() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("phone-folders").join("known.json");
        let shown = PhoneVersion { size: 10, modified: 1_700_000_000_123 };
        let mut known = Known::default();
        known.note("Docs/Report.docx", shown);
        write(&file, &known).unwrap();

        let known = read(&file);
        let ours = PhoneVersion { size: 12, modified: 1_700_000_900_000 };
        let base = known.get("Docs/report.docx");
        assert_eq!(sending(base, ours, Some(shown)), Sending::Over(vec![shown]));
        // Changed on the phone as well, or never shown here: neither goes.
        let newer = PhoneVersion { size: 11, modified: 1_700_000_500_000 };
        assert_eq!(sending(base, ours, Some(newer)), Sending::KeepBoth(newer));
        assert_eq!(sending(known.get("Docs/other.docx"), ours, Some(shown)), Sending::KeepBoth(shown));

        std::fs::write(&file, b"{\"docs/rep").unwrap();
        assert_eq!(read(&file).get("Docs/Report.docx"), None, "a broken file says nothing");
    }
}
