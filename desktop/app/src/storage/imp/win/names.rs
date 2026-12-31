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

/// The oldest go first.
const MOST_KEPT: usize = 20_000;

/// A list of places on the phone, kept in a file.
#[derive(Debug, Default)]
pub(super) struct Names {
    file: Option<PathBuf>,
    /// Oldest first.
    rels: Vec<String>,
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
        let rels = file.as_deref().map(read_json).unwrap_or_default();
        Self { file, rels }
    }

    pub(super) fn contains(&self, rel: &str) -> bool {
        self.rels.iter().any(|name| name == rel)
    }

    /// Whether `rel` or a folder it's in is among them.
    pub(super) fn covers(&self, rel: &str) -> bool {
        self.rels.iter().any(|name| is_within(rel, name))
    }

    /// Notes `more`. On the disk when this returns, so it's known whatever happens after.
    pub(super) fn add(&mut self, more: HashSet<String>) {
        if more.is_empty() {
            return;
        }
        self.rels.retain(|rel| !more.contains(rel));
        self.rels.extend(more);
        let over = self.rels.len().saturating_sub(MOST_KEPT);
        self.rels.drain(..over);
        self.save();
    }

    /// Forgets those that `gone` says so of. Whether there were any.
    pub(super) fn forget(&mut self, gone: impl Fn(&str) -> bool) -> bool {
        let before = self.rels.len();
        self.rels.retain(|rel| !gone(rel));
        let changed = self.rels.len() != before;
        if changed {
            self.save();
        }
        changed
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
        assert!(again.covers("Trip/.nomedia") && !again.covers("Trip/.nomedia2"));
        assert!(again.forget(|rel| rel.starts_with("Notes")));
        assert!(!again.forget(|rel| rel.starts_with("Notes")));
        assert!(!Names::load(Some(file.clone())).covers("Notes/.obsidian/app.json"));

        std::fs::write(&file, b"[\"Trip/.nom").unwrap();
        assert!(!Names::load(Some(file)).contains("Trip/.nomedia"), "a broken file says nothing");
    }

    #[test]
    fn the_oldest_make_room() {
        let mut left = Names::default();
        left.add(some(&[".first"]));
        left.add((0..MOST_KEPT).map(|n| format!(".{n}")).collect());
        assert!(!left.contains(".first") && left.contains(".0"));
        assert_eq!(left.rels.len(), MOST_KEPT);
    }
}
