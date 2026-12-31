// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Which hidden files and folders left the phone from here. Put back with the folder they're in,
//! they go to the phone again, also after a restart: what's in the Recycle Bin can stay there for
//! weeks.

use super::*;

/// The oldest go first.
const MOST_KEPT: usize = 20_000;

#[derive(Debug, Default)]
pub(super) struct HiddenLeft {
    file: Option<PathBuf>,
    /// By their place on the phone, oldest first.
    rels: Vec<String>,
}

impl HiddenLeft {
    /// Where they're kept for `device`.
    pub(super) fn file_for(device: DeviceId) -> Option<PathBuf> {
        Some(core_host::try_data_dir()?.join("phone-folders").join(format!("hidden-{device}.json")))
    }

    pub(super) fn load(file: Option<PathBuf>) -> Self {
        let read = file.as_ref().and_then(|file| std::fs::read(file).ok());
        let rels = read.and_then(|bytes| {
            let read = serde_json::from_slice(&bytes);
            if let Err(error) = &read {
                tracing::warn!(%error, "can't read which hidden files left the phone");
            }
            read.ok()
        });
        Self { file, rels: rels.unwrap_or_default() }
    }

    pub(super) fn contains(&self, rel: &str) -> bool {
        self.rels.iter().any(|left| left == rel)
    }

    /// Notes `left`. On the disk when this returns, so it's known whatever happens after.
    pub(super) fn add(&mut self, left: HashSet<String>) {
        if left.is_empty() {
            return;
        }
        self.rels.retain(|rel| !left.contains(rel));
        self.rels.extend(left);
        let over = self.rels.len().saturating_sub(MOST_KEPT);
        self.rels.drain(..over);
        let Some(file) = &self.file else { return };
        let folder = file.parent().map_or(Ok(()), std::fs::create_dir_all);
        let written = folder.and_then(|()| {
            let text = serde_json::to_vec(&self.rels)?;
            nectarlink_core::state_file::write_private(file, &text)
        });
        if let Err(error) = written {
            tracing::warn!(%error, "which hidden files left the phone is only known until a restart");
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
    fn hidden_files_that_left_are_known_after_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("phone-folders").join("hidden.json");
        let mut left = HiddenLeft::load(Some(file.clone()));
        left.add(some(&["Trip/.nomedia"]));
        left.add(some(&["Notes/.obsidian", "Notes/.obsidian/app.json"]));

        let again = HiddenLeft::load(Some(file.clone()));
        assert!(again.contains("Trip/.nomedia") && again.contains("Notes/.obsidian/app.json"));
        assert!(!again.contains("Trip/.made-here"));

        std::fs::write(&file, b"[\"Trip/.nom").unwrap();
        assert!(!HiddenLeft::load(Some(file)).contains("Trip/.nomedia"), "a broken file says nothing");
    }

    #[test]
    fn the_oldest_make_room() {
        let mut left = HiddenLeft::default();
        left.add(some(&[".first"]));
        left.add((0..MOST_KEPT).map(|n| format!(".{n}")).collect());
        assert!(!left.contains(".first") && left.contains(".0"));
        assert_eq!(left.rels.len(), MOST_KEPT);
    }
}
