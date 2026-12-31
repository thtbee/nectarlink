// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Places in a phone's folder the app has to remember over a restart: what's in the Recycle Bin
//! can stay there for weeks, and so can an SD card in a drawer.

use super::*;

/// Hidden files and folders that left the phone from here. Put back with the folder they're in,
/// they go to the phone again ([`hidden_from_phone`]).
pub(super) const HIDDEN: &str = "hidden";
/// Folders with downloaded files that the phone doesn't show any more ([`remove_gone`]).
pub(super) const AWAY: &str = "away";
/// Downloaded files that the phone doesn't list, or not as the same file. They stay here until it
/// lists that very file again ([`goes`]).
pub(super) const LEFT: &str = "left";
/// Folders with downloaded files that something new was sent into since they were read last. The
/// phone makes a folder it lost again for that ([`note_lost_folders`]).
pub(super) const MADE: &str = "made";
/// The storage each folder was on when it was last read ([`refresh_folder`]).
pub(super) const STORAGES: &str = "storages";
/// Which of the phone's versions each file was made from ([`known`]).
pub(super) const KNOWN: &str = "known";

/// How many [`HIDDEN`] ones are remembered. The oldest go first.
pub(super) const MOST_HIDDEN: usize = 20_000;

/// A list of places on the phone, kept in a file.
#[derive(Debug, Default)]
pub(super) struct Names {
    file: Option<PathBuf>,
    /// Oldest first.
    rels: Vec<String>,
    /// The same, to look one up.
    known: HashSet<String>,
    /// How many are remembered.
    most: Option<usize>,
}

/// Where the app keeps `what` it knows of `device`'s folder.
pub(super) fn file_for(what: &str, device: DeviceId) -> Option<PathBuf> {
    Some(core_host::try_data_dir()?.join("phone-folders").join(format!("{what}-{device}.json")))
}

/// Writes `value` to `file`: all of it, or what was there stays.
pub(super) fn write_json(file: &Path, value: &impl serde::Serialize) -> std::io::Result<()> {
    file.parent().map_or(Ok(()), std::fs::create_dir_all)?;
    nectarlink_core::state_file::write_private(file, &serde_json::to_vec(value)?)
}

/// What [`write_json`] wrote. One that can't be read counts as empty.
pub(super) fn read_json<T: serde::de::DeserializeOwned + Default>(file: &Path) -> T {
    let Ok(bytes) = std::fs::read(file) else { return T::default() };
    serde_json::from_slice(&bytes).unwrap_or_else(|error| {
        tracing::warn!(%error, "can't read what was noted of a phone's folder");
        T::default()
    })
}

impl Names {
    pub(super) fn load(file: Option<PathBuf>) -> Self {
        let rels: Vec<String> = file.as_deref().map(read_json).unwrap_or_default();
        let known = rels.iter().cloned().collect();
        Self { file, rels, known, most: None }
    }

    /// With the oldest forgotten when there are more than `most`.
    pub(super) fn at_most(mut self, most: usize) -> Self {
        self.most = Some(most);
        self
    }

    pub(super) fn contains(&self, rel: &str) -> bool {
        self.known.contains(rel)
    }

    /// Notes `more`. On the disk when this returns, so it's known whatever happens after.
    pub(super) fn add(&mut self, more: HashSet<String>) {
        if more.iter().all(|rel| self.known.contains(rel)) {
            return;
        }
        self.rels.retain(|rel| !more.contains(rel));
        self.known.extend(more.iter().cloned());
        self.rels.extend(more);
        let over = self.rels.len().saturating_sub(self.most.unwrap_or(usize::MAX));
        for rel in self.rels.drain(..over) {
            self.known.remove(&rel);
        }
        self.save();
    }

    /// Forgets those that `gone` says so of. Whether there were any.
    pub(super) fn forget(&mut self, gone: impl Fn(&str) -> bool) -> bool {
        let before = self.rels.len();
        self.rels.retain(|rel| !gone(rel));
        let changed = self.rels.len() != before;
        if changed {
            self.known = self.rels.iter().cloned().collect();
            self.save();
        }
        changed
    }

    /// `from`, with everything in it, is at `to` now.
    pub(super) fn moved(&mut self, from: &str, to: &str) {
        if !self.rels.iter().any(|rel| is_within(rel, from)) {
            return;
        }
        for rel in &mut self.rels {
            if is_within(rel, from) {
                *rel = format!("{to}{}", &rel[from.len()..]);
            }
        }
        self.known = self.rels.iter().cloned().collect();
        self.save();
    }

    fn save(&self) {
        let Some(file) = &self.file else { return };
        if let Err(error) = write_json(file, &self.rels) {
            tracing::warn!(%error, "what was noted of a phone's folder is only known until a restart");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn some(rels: &[&str]) -> HashSet<String> {
        rels.iter().map(|rel| (*rel).to_owned()).collect()
    }

    #[test]
    fn what_was_noted_is_known_after_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("phone-folders").join("hidden.json");
        let mut left = Names::load(Some(file.clone()));
        left.add(some(&["Trip/.nomedia"]));
        left.add(some(&["Notes/.obsidian", "Notes/.obsidian/app.json"]));

        let mut again = Names::load(Some(file.clone()));
        assert!(again.contains("Trip/.nomedia") && again.contains("Notes/.obsidian/app.json"));
        assert!(!again.contains("Trip/.made-here"));
        again.moved("Trip", "Old/Trip");
        assert!(again.contains("Old/Trip/.nomedia") && !again.contains("Trip/.nomedia"));
        again.moved("Old/Trip", "Trip");
        assert!(again.forget(|rel| rel.starts_with("Notes")));
        assert!(!again.forget(|rel| rel.starts_with("Notes")));
        assert!(!again.contains("Notes/.obsidian/app.json"));
        assert!(!Names::load(Some(file.clone())).contains("Notes/.obsidian/app.json"));

        std::fs::write(&file, b"[\"Trip/.nom").unwrap();
        assert!(!Names::load(Some(file)).contains("Trip/.nomedia"), "a broken file says nothing");
    }

    #[test]
    fn the_oldest_make_room() {
        let mut left = Names::default().at_most(MOST_HIDDEN);
        left.add(some(&[".first"]));
        left.add((0..MOST_HIDDEN).map(|n| format!(".{n}")).collect());
        assert!(!left.contains(".first") && left.contains(".0"));
        assert_eq!(left.rels.len(), MOST_HIDDEN);
    }
}
