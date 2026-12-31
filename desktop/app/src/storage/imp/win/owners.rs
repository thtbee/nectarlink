// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Which folder is which phone's. What's in one belongs to the device it came from, by its ID:
//! another phone of the same name never gets it, nor the same phone paired as a new device. A
//! folder keeps the name it was made with, whatever the phone is called later, so nothing in it
//! is ever moved: File Explorer shows the phone's name beside it.

use std::collections::BTreeMap;

use super::names::{read_json, write_json};
use super::*;

/// How many names are tried for a phone.
const MOST_NAMES: u32 = 50;

/// By folder name in lower case, the device's ID.
#[derive(Debug, Default)]
pub(super) struct Owners(BTreeMap<String, String>);

fn file() -> Option<PathBuf> {
    Some(core_host::try_data_dir()?.join("phone-folders").join("owners.json"))
}

impl Owners {
    pub(super) fn load() -> Self {
        Self(file().map(|file| read_json(&file)).unwrap_or_default())
    }

    /// Notes that `folder` is `device`'s. Whether that's on the disk.
    pub(super) fn note(&mut self, folder: &str, device: DeviceId) -> bool {
        let (folder, device) = (folder.to_lowercase(), device.to_string());
        if self.0.get(&folder) == Some(&device) {
            return true;
        }
        self.0.insert(folder, device);
        let Some(file) = file() else { return true };
        let written = write_json(&file, &self.0);
        if let Err(error) = &written {
            tracing::warn!(%error, "can't note whose a phone's folder is");
        }
        written.is_ok()
    }

    fn is_owned(&self, folder: &str, device: &str) -> bool {
        self.0.get(&folder.to_lowercase()).is_some_and(|owner| owner == device)
    }

    /// The folder in `base` that's `device`'s and still there.
    pub(super) fn folder_of(&self, device: DeviceId, base: &Path) -> Option<PathBuf> {
        let device = device.to_string();
        let owned = self.0.iter().filter(|(_, owner)| **owner == device);
        owned.map(|(folder, _)| base.join(folder)).find(|path| path.is_dir()).map(|path| as_named(&path))
    }

    /// The folder for `device`, called `wanted`: the one it has, or a new one. Never one with
    /// something in it that isn't known to be this device's.
    pub(super) fn choose(&self, device: DeviceId, wanted: &str, base: &Path) -> Option<PathBuf> {
        if let Some(has) = self.folder_of(device, base) {
            return Some(has);
        }
        let short = device.short();
        let id = device.to_string();
        let names = (0..MOST_NAMES).map(|n| match n {
            0 => wanted.to_owned(),
            1 => format!("{wanted} ({short})"),
            n => format!("{wanted} ({short}) {n}"),
        });
        names
            .map(|name| (base.join(&name), name))
            .find(|(path, name)| {
                // One that's another's may be registered now, with nothing in it yet.
                let others = self.0.get(&name.to_lowercase()).is_some_and(|owner| *owner != id);
                if self.is_owned(name, &id) {
                    return true;
                }
                match std::fs::read_dir(path) {
                    Ok(mut inside) => !others && inside.next().is_none(),
                    Err(e) => e.kind() == std::io::ErrorKind::NotFound,
                }
            })
            .map(|(path, _)| path)
    }
}

/// `path` with its last name as the disk has it.
fn as_named(path: &Path) -> PathBuf {
    let named = || {
        let name = path.file_name()?.to_string_lossy().to_lowercase();
        let mut there = std::fs::read_dir(path.parent()?).ok()?.flatten();
        there.find(|item| item.file_name().to_string_lossy().to_lowercase() == name).map(|item| item.path())
    };
    named().unwrap_or_else(|| path.to_owned())
}

/// Where Windows has `device`'s folder registered, if that's in `base` and there.
fn registered_at(device: DeviceId, base: &Path) -> Option<PathBuf> {
    let id = sync_root_id(device).to_string_lossy();
    let (_, path) = registered_roots().into_iter().find(|(root, _)| *root == id)?;
    let directly =
        relative_path_under_root(base, &path).is_some_and(|rel| !rel.is_empty() && !rel.contains('/'));
    (directly && path.is_dir()).then_some(path)
}

/// The folder in `base` that is `device`'s: as registered, also by a version that noted no
/// owners, or as noted. `None` when it has none.
pub(super) fn existing(device: DeviceId, base: &Path) -> Option<PathBuf> {
    registered_at(device, base).or_else(|| Owners::load().folder_of(device, base))
}

/// The folder to show `device` in, noted as its own.
pub(super) fn settle(device: DeviceId, wanted: &str, base: &Path) -> Result<PathBuf, String> {
    let mut owners = Owners::load();
    let path = registered_at(device, base)
        .or_else(|| owners.choose(device, wanted, base))
        .ok_or("no free name for the phone's folder")?;
    let name = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    // Unnoted, what's left in it could pass for another's later.
    if !owners.note(&name, device) {
        return Err("can't note whose the folder is".into());
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_with_something_in_it_goes_only_to_the_device_it_came_from() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path();
        let (mine, partners) = (DeviceId([1; 32]), DeviceId([2; 32]));
        let mut owners = Owners::default();
        assert_eq!(owners.choose(mine, "Galaxy S24", base), Some(base.join("Galaxy S24")));
        owners.0.insert("galaxy s24".into(), mine.to_string());
        std::fs::create_dir(base.join("Galaxy S24")).unwrap();
        std::fs::write(base.join("Galaxy S24").join("private.jpg"), b"mine").unwrap();

        // Unpaired, and another phone of that name comes.
        let own = base.join(format!("Galaxy S24 ({})", partners.short()));
        assert_eq!(owners.choose(partners, "Galaxy S24", base), Some(own.clone()));
        // That one's taken by somebody's files as well.
        std::fs::create_dir(&own).unwrap();
        std::fs::write(own.join("notes.txt"), b"?").unwrap();
        assert_eq!(
            owners.choose(partners, "Galaxy S24", base),
            Some(base.join(format!("Galaxy S24 ({}) 2", partners.short())))
        );
        // The first one gets its own again, whatever it's called by now.
        assert_eq!(owners.choose(mine, "Bee's phone", base), Some(base.join("Galaxy S24")));

        // Nobody knows whose this is.
        std::fs::create_dir(base.join("Pixel")).unwrap();
        assert_eq!(owners.choose(partners, "Pixel", base), Some(base.join("Pixel")), "nothing in it");
        std::fs::write(base.join("Pixel").join("a.txt"), b"?").unwrap();
        assert_ne!(owners.choose(partners, "Pixel", base), Some(base.join("Pixel")));
    }
}
