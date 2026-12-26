// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

pub(super) const FILE_NAME: &str = "desktop-settings.json";

/// The app's size saved in `dir`, in percent, read before anything else runs: Qt takes it
/// from the environment, which has to be set before the first thread. 100 when it can't be
/// read; the settings are read properly, and what's wrong with them said, later.
#[cfg(any(target_os = "linux", test))]
pub fn peek_ui_scale(dir: &Path) -> u16 {
    #[derive(serde::Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Size {
        #[serde(alias = "ui_scale")]
        ui_scale: u16,
    }
    let bytes = std::fs::read(dir.join(FILE_NAME)).unwrap_or_default();
    let saved = serde_json::from_slice::<Size>(&bytes).map(|s| s.ui_scale);
    saved.ok().filter(|scale| UI_SCALES.contains(scale)).unwrap_or(100)
}

impl Settings {
    pub(super) fn path(dir: &Path) -> PathBuf {
        dir.join(FILE_NAME)
    }

    /// Loads the settings, falling back to defaults if the file is missing.
    /// A corrupt file is set aside (not deleted) so it can be inspected.
    pub fn load(dir: &Path) -> Settings {
        match Self::read_disk(dir) {
            OnDisk::Read(settings) => *settings,
            OnDisk::Missing => Settings::default(),
            OnDisk::Unreadable(e) => {
                tracing::warn!(error = %e, "can't read settings; using defaults");
                Settings::default()
            }
            OnDisk::Corrupt(e) => {
                tracing::warn!(error = %e, "settings file is corrupt; using defaults");
                Settings::default()
            }
        }
    }

    /// Reads the settings file. A corrupt one is set aside (not deleted) so
    /// it can be inspected.
    pub(super) fn read_disk(dir: &Path) -> OnDisk {
        let path = Self::path(dir);
        // Security software can hold the file for a moment. Defaults now would
        // be saved over the user's settings, so it's tried again first.
        let mut read = fs::read_to_string(&path);
        for _ in 0..10 {
            match &read {
                Err(e)
                    if e.kind() != std::io::ErrorKind::NotFound
                        && e.kind() != std::io::ErrorKind::InvalidData =>
                {
                    std::thread::sleep(std::time::Duration::from_millis(50));
                    read = fs::read_to_string(&path);
                }
                _ => break,
            }
        }
        let text = match read {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return OnDisk::Missing,
            // Not even text: as corrupt as text that isn't settings.
            Err(e) if e.kind() == std::io::ErrorKind::InvalidData => {
                let _ = fs::rename(&path, path.with_extension("json.corrupt"));
                return OnDisk::Corrupt(serde::de::Error::custom(e));
            }
            Err(e) => return OnDisk::Unreadable(e),
        };
        match serde_json::from_str::<Settings>(&text) {
            Ok(mut settings) => {
                settings.move_tray_icon_default();
                OnDisk::Read(Box::new(settings.sanitized()))
            }
            Err(e) => {
                let _ = fs::rename(&path, path.with_extension("json.corrupt"));
                OnDisk::Corrupt(e)
            }
        }
    }

    /// Settings saves every field, so a Mac that ran NectarLink before the one-color menu bar icon
    /// became the default has `trayOneColour: false` in its file without having chosen it. Once,
    /// on macOS, that is moved to the default; a choice made afterwards is kept.
    fn move_tray_icon_default(&mut self) {
        if !self.tray_icon_default_applied {
            self.tray_icon_default_applied = true;
            if cfg!(target_os = "macos") {
                self.tray_one_colour = default_tray_one_colour();
            }
        }
    }

    /// Saves these settings whole, atomically: a crash mid-write never
    /// leaves a half-written file. The app saves changes instead
    /// ([`Settings::update`], [`save_changes`]), which keep others' changes.
    #[cfg(test)]
    pub fn save(&self, dir: &Path) -> std::io::Result<()> {
        let _guard = SAVE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        self.save_locked(dir)?;
        with_store(|store| store.note_saved(dir, self));
        Ok(())
    }

    /// Changes what's saved on disk, read and written under the save lock, so
    /// two changes at once can't undo each other. Every load, change and save
    /// of the file goes through here. Nothing is written when nothing changed.
    /// Changes handed to the writer before this one are saved first, with it.
    ///
    /// Must not be called from inside another update's closure: it takes the
    /// save lock.
    pub fn update(dir: &Path, change: impl FnOnce(&mut Settings)) -> std::io::Result<()> {
        let store = current_store();
        let guard = SAVE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        if store.keeps(dir) {
            let (pending, notify) = store.take_pending();
            let result = store.commit_locked(dir, &pending, change);
            #[cfg(test)]
            store.pause_at(Pause::UpdateSaved);
            // Still under the save lock: the writer can't take changes, and
            // have them marked done here, before this save is accounted for.
            store.finish(pending, notify, result.is_ok());
            drop(guard);
            return result;
        }
        let mut settings = Settings::load(dir);
        let before = settings.clone();
        change(&mut settings);
        if settings == before {
            return Ok(());
        }
        settings.save_locked(dir)
    }

    pub(super) fn save_locked(&self, dir: &Path) -> std::io::Result<()> {
        let path = Self::path(dir);
        let tmp = path.with_extension("json.tmp");
        {
            let mut file = create_private_file(&tmp)?;
            file.write_all(serde_json::to_string_pretty(self)?.as_bytes())?;
            file.sync_all()?;
        }
        fs::rename(&tmp, &path)
    }
}

/// What reading the settings file found.
pub(super) enum OnDisk {
    Read(Box<Settings>),
    Missing,
    /// It couldn't be read, even after a few tries.
    Unreadable(std::io::Error),
    /// It isn't settings; it was set aside as `.json.corrupt`.
    Corrupt(serde_json::Error),
}

/// Creates (or truncates) a file only this user can read: settings hold the
/// OBS password and the local API token file grants control of the app. On
/// Windows the per-user AppData folder already keeps others out.
pub(crate) fn create_private_file(path: &Path) -> std::io::Result<fs::File> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let file = options.open(path)?;
    // The mode above only applies to a new file; an older one keeps its own.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        file.set_permissions(fs::Permissions::from_mode(0o600))?;
    }
    Ok(file)
}
