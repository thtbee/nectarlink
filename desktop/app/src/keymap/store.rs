// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Where key mapping profiles live (#739): one JSON file each, in
//! `keymaps/<phone id>/` under the app's data folder, so they're the files
//! people share. `keymaps/settings.json` remembers the rest: the profile
//! last used for each phone (and each app), whether the warning about
//! online games was read, and the key caps seen on this PC's keyboard.

use std::{
    collections::BTreeMap,
    io,
    path::{Path, PathBuf},
};

use nectarlink_core::DeviceId;
use serde::{Deserialize, Serialize};

use super::profile::{Invalid, MAX_FILE_BYTES, Profile};

/// A file name, at most.
const MAX_FILE_NAME: usize = 80;
/// A file name's part from the profile's name, at most.
const MAX_SLUG: usize = 40;
const SETTINGS: &str = "settings.json";

/// A profile on disk.
#[derive(Debug, Clone, PartialEq)]
pub struct Saved {
    pub file: String,
    pub profile: Profile,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    /// The warning about online games was read.
    #[serde(default)]
    pub warned: bool,
    /// The file last used, by [`last_key`].
    #[serde(default)]
    pub last: BTreeMap<String, String>,
    /// What this PC's keyboard prints on keys that type a character, by
    /// physical name (`Backquote` → `²` on a French keyboard).
    #[serde(default)]
    pub key_caps: BTreeMap<String, String>,
}

/// Why a file couldn't be imported.
#[derive(Debug)]
pub enum ImportError {
    Read(io::Error),
    Invalid(Invalid),
    Write(io::Error),
}

impl std::fmt::Display for ImportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ImportError::Read(e) => write!(f, "can't read it: {e}"),
            ImportError::Invalid(e) => write!(f, "{e}"),
            ImportError::Write(e) => write!(f, "can't save it: {e}"),
        }
    }
}

/// The settings key for what was last used on `phone`, in an app window of
/// `app` or on the whole screen.
pub fn last_key(phone: &DeviceId, app: Option<&str>) -> String {
    match app {
        Some(app) => format!("{phone}/{app}"),
        None => phone.to_string(),
    }
}

/// Whether `name` is a profile file's name as this makes them: no folders,
/// nothing hidden, `.json` at the end.
pub fn is_file_name(name: &str) -> bool {
    name.len() <= MAX_FILE_NAME
        && name.strip_suffix(".json").is_some_and(|stem| {
            !stem.is_empty()
                && !stem.starts_with(['.', '-'])
                && stem.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        })
}

/// The part of a file name made from a profile's name: `Wild Rift` →
/// `wild-rift`. Names with no letters or digits it can use are `profile`.
pub fn slug(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars().flat_map(char::to_lowercase) {
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
        if out.len() >= MAX_SLUG {
            break;
        }
    }
    let out = out.trim_end_matches('-');
    if out.is_empty() { "profile".to_owned() } else { out.to_owned() }
}

pub struct Store {
    root: PathBuf,
}

impl Store {
    /// The profiles under `data_dir`.
    pub fn new(data_dir: &Path) -> Self {
        Store { root: data_dir.join("keymaps") }
    }

    fn phone_dir(&self, phone: &DeviceId) -> PathBuf {
        self.root.join(phone.to_string())
    }

    fn path(&self, phone: &DeviceId, file: &str) -> Option<PathBuf> {
        is_file_name(file).then(|| self.phone_dir(phone).join(file))
    }

    /// `phone`'s profiles, by name. Files that aren't profiles (or no
    /// longer are) are left out.
    pub fn list(&self, phone: &DeviceId) -> Vec<Saved> {
        let Ok(entries) = std::fs::read_dir(self.phone_dir(phone)) else { return Vec::new() };
        let mut saved: Vec<Saved> = entries
            .flatten()
            .filter_map(|entry| {
                let file = entry.file_name().into_string().ok()?;
                let profile = self.load(phone, &file)?;
                Some(Saved { file, profile })
            })
            .collect();
        saved.sort_by(|a, b| {
            a.profile
                .name
                .to_lowercase()
                .cmp(&b.profile.name.to_lowercase())
                .then_with(|| a.file.len().cmp(&b.file.len()))
                .then_with(|| a.file.cmp(&b.file))
        });
        saved
    }

    /// Moves the profiles of `old` to `new`, unless `new` has its own.
    pub fn move_phone(&self, old: &DeviceId, new: &DeviceId) -> io::Result<bool> {
        let (from, to) = (self.phone_dir(old), self.phone_dir(new));
        if !from.is_dir() || to.exists() {
            return Ok(false);
        }
        std::fs::rename(from, to).map(|()| true)
    }

    pub fn load(&self, phone: &DeviceId, file: &str) -> Option<Profile> {
        let path = self.path(phone, file)?;
        let bytes = read_capped(&path).ok()?;
        match Profile::parse(&bytes) {
            Ok(profile) => Some(profile),
            Err(error) => {
                tracing::info!(%error, "a key mapping profile can't be read");
                None
            }
        }
    }

    /// Writes `profile` over `file`, whole or not at all.
    pub fn save(&self, phone: &DeviceId, file: &str, profile: &Profile) -> io::Result<()> {
        let path = self.path(phone, file).ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
        profile.check().map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))?;
        write_whole(&path, &profile.to_json())
    }

    /// Saves `profile` as a new file named after it; its name.
    pub fn create(&self, phone: &DeviceId, profile: &Profile) -> io::Result<String> {
        let dir = self.phone_dir(phone);
        std::fs::create_dir_all(&dir)?;
        let stem = slug(&profile.name);
        let file = (1..10_000)
            .map(|n| if n == 1 { format!("{stem}.json") } else { format!("{stem}-{n}.json") })
            .find(|f| !dir.join(f).exists())
            .ok_or_else(|| io::Error::from(io::ErrorKind::AlreadyExists))?;
        self.save(phone, &file, profile)?;
        Ok(file)
    }

    pub fn remove(&self, phone: &DeviceId, file: &str) -> io::Result<()> {
        let path = self.path(phone, file).ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
        std::fs::remove_file(path)
    }

    /// Copies a shared profile from `from` in among `phone`'s, checked
    /// first; its new file's name.
    pub fn import(&self, phone: &DeviceId, from: &Path) -> Result<String, ImportError> {
        let bytes = read_capped(from).map_err(|e| match e.kind() {
            io::ErrorKind::FileTooLarge => ImportError::Invalid(Invalid::TooBig),
            _ => ImportError::Read(e),
        })?;
        let profile = Profile::parse(&bytes).map_err(ImportError::Invalid)?;
        self.create(phone, &profile).map_err(ImportError::Write)
    }

    /// Writes `file` to `to`, as it is, to share.
    pub fn export(&self, phone: &DeviceId, file: &str, to: &Path) -> io::Result<()> {
        let profile = self.load(phone, file).ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
        write_whole(to, &profile.to_json())
    }

    pub fn settings(&self) -> Settings {
        nectarlink_core::state_file::read(&self.root.join(SETTINGS)).or_default()
    }

    pub fn save_settings(&self, settings: &Settings) -> io::Result<()> {
        std::fs::create_dir_all(&self.root)?;
        let json = serde_json::to_vec_pretty(settings).map_err(io::Error::other)?;
        write_whole(&self.root.join(SETTINGS), &json)
    }
}

/// A file's bytes, refused past [`MAX_FILE_BYTES`] without reading more.
fn read_capped(path: &Path) -> io::Result<Vec<u8>> {
    use std::io::Read;
    let file = std::fs::File::open(path)?;
    let mut bytes = Vec::new();
    file.take(MAX_FILE_BYTES as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > MAX_FILE_BYTES {
        return Err(io::Error::from(io::ErrorKind::FileTooLarge));
    }
    Ok(bytes)
}

/// Writes beside `path` and moves it into place, so a crash never leaves
/// half a file.
fn write_whole(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut temp = path.as_os_str().to_owned();
    temp.push(".part");
    let temp = PathBuf::from(temp);
    std::fs::write(&temp, bytes)?;
    std::fs::rename(&temp, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&temp);
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keymap::profile::{Item, Orientation};

    fn phone() -> DeviceId {
        DeviceId([3; 32])
    }

    fn game(name: &str) -> Profile {
        Profile {
            items: vec![Item::Tap { key: "KeyE".into(), x: 0.5, y: 0.5 }],
            ..Profile::new(name, Some("com.example.game".into()), Orientation::Landscape)
        }
    }

    #[test]
    fn a_phone_paired_again_keeps_its_profiles() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path());
        let new = DeviceId([4; 32]);
        assert!(!store.move_phone(&phone(), &new).unwrap(), "none yet");
        store.create(&phone(), &game("Wild Rift")).unwrap();
        assert!(store.move_phone(&phone(), &new).unwrap());
        assert_eq!((store.list(&new).len(), store.list(&phone()).len()), (1, 0));
        // Made for the new one since: those stay.
        store.create(&phone(), &game("asphalt")).unwrap();
        assert!(!store.move_phone(&phone(), &new).unwrap());
        assert_eq!(store.list(&new)[0].profile.name, "Wild Rift");
    }

    #[test]
    fn profiles_are_saved_listed_and_removed() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path());
        assert!(store.list(&phone()).is_empty());

        let first = store.create(&phone(), &game("Wild Rift")).unwrap();
        let second = store.create(&phone(), &game("Wild Rift")).unwrap();
        let other = store.create(&phone(), &game("asphalt")).unwrap();
        assert_eq!(first, "wild-rift.json");
        assert_eq!(second, "wild-rift-2.json");

        let names: Vec<_> = store.list(&phone()).into_iter().map(|s| s.file).collect();
        assert_eq!(names, vec![other.clone(), first.clone(), second.clone()]);
        assert_eq!(store.load(&phone(), &first), Some(game("Wild Rift")));

        let mut renamed = game("Wild Rift");
        renamed.name = "Rift".into();
        store.save(&phone(), &first, &renamed).unwrap();
        assert_eq!(store.load(&phone(), &first).unwrap().name, "Rift");

        store.remove(&phone(), &second).unwrap();
        assert_eq!(store.list(&phone()).len(), 2);
        // Another phone has its own.
        assert!(store.list(&DeviceId([4; 32])).is_empty());
    }

    #[test]
    fn only_its_own_file_names_reach_the_disk() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path());
        for bad in
            ["../settings.json", "a/b.json", "a\\b.json", ".hidden.json", "x.txt", ".json", "Wild.json", ""]
        {
            assert!(!is_file_name(bad), "{bad}");
            assert!(store.load(&phone(), bad).is_none());
            assert!(store.save(&phone(), bad, &game("x")).is_err());
            assert!(store.remove(&phone(), bad).is_err());
        }
        assert!(is_file_name("wild-rift-2.json"));
        assert!(!is_file_name(&format!("{}.json", "a".repeat(80))));
        // An invalid profile isn't saved.
        let mut bad = game("x");
        bad.items.push(Item::Tap { key: "KeyE".into(), x: 2.0, y: 0.0 });
        assert!(store.create(&phone(), &bad).is_err());
    }

    #[test]
    fn file_names_come_from_profile_names() {
        assert_eq!(slug("Wild Rift"), "wild-rift");
        assert_eq!(slug("  PUBG: Mobile!! "), "pubg-mobile");
        assert_eq!(slug("原神"), "profile");
        assert_eq!(slug("---"), "profile");
        assert_eq!(slug(&"a".repeat(100)).len(), MAX_SLUG);
        assert!(is_file_name(&format!("{}-9999.json", slug(&"z".repeat(100)))));
    }

    #[test]
    fn shared_files_are_checked_on_the_way_in_and_out() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path());
        let shared = dir.path().join("shared.json");
        std::fs::write(&shared, game("Shared").to_json()).unwrap();
        let file = store.import(&phone(), &shared).unwrap();
        assert_eq!(store.load(&phone(), &file), Some(game("Shared")));

        let out = dir.path().join("out.json");
        store.export(&phone(), &file, &out).unwrap();
        assert_eq!(Profile::parse(&std::fs::read(&out).unwrap()).unwrap(), game("Shared"));

        std::fs::write(&shared, b"{\"format\": 1}").unwrap();
        assert!(matches!(store.import(&phone(), &shared), Err(ImportError::Invalid(Invalid::NotJson(_)))));
        std::fs::write(&shared, vec![b' '; MAX_FILE_BYTES + 1]).unwrap();
        assert!(matches!(store.import(&phone(), &shared), Err(ImportError::Invalid(Invalid::TooBig))));
        assert!(matches!(store.import(&phone(), &dir.path().join("none.json")), Err(ImportError::Read(_))));
        assert_eq!(store.list(&phone()).len(), 1);
    }

    #[test]
    fn settings_are_remembered() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path());
        assert_eq!(store.settings(), Settings::default());
        let mut settings = Settings { warned: true, ..Settings::default() };
        settings.last.insert(last_key(&phone(), Some("com.example.game")), "game.json".into());
        settings.key_caps.insert("Backquote".into(), "²".into());
        store.save_settings(&settings).unwrap();
        assert_eq!(store.settings(), settings);
        assert_ne!(last_key(&phone(), None), last_key(&phone(), Some("com.example.game")));
    }
}
