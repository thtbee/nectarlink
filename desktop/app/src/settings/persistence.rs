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

    /// The copy of the last settings saved, beside the file: what there is to go back to
    /// when a power cut, the disk or an edit by hand broke it.
    fn copy_path(dir: &Path) -> PathBuf {
        dir.join("desktop-settings.last.json")
    }

    /// The settings in `dir`, whatever state the file is in ([`Settings::usable`]
    /// says how). Only reads: the file is put right by the app's own start, and by the next
    /// save.
    pub fn load(dir: &Path) -> Settings {
        Self::usable(dir, Self::read_disk(dir)).0
    }

    /// The settings to use after reading the file in `dir` found `found`, and what was
    /// wrong. No file and no copy is a new install: the defaults. A file with values that
    /// don't fit loses only those. One that isn't settings, can't be read or is gone gives
    /// way to the last copy, and without one to defaults that share nothing.
    fn usable(dir: &Path, found: OnDisk) -> (Settings, Option<Trouble>) {
        match found {
            OnDisk::Read { settings, lost } if lost.is_empty() => return (*settings, None),
            OnDisk::Read { mut settings, lost } => {
                tracing::warn!(?lost, "settings that can't be read; reset");
                for key in &lost {
                    settings.go_quiet(key);
                }
                return (*settings, Some(Trouble::SomeLost));
            }
            OnDisk::Missing if !Self::copy_path(dir).exists() => return (Settings::default(), None),
            OnDisk::Missing => tracing::warn!("the settings file is gone"),
            OnDisk::Unreadable(e) => tracing::warn!(error = %e, "can't read settings"),
            OnDisk::Corrupt(e) => tracing::warn!(error = %e, "settings file is corrupt"),
        }
        match fs::read_to_string(Self::copy_path(dir)).map(|text| Self::parse(&text)) {
            Ok(Ok((settings, lost))) if lost.is_empty() => (settings, Some(Trouble::FromCopy)),
            _ => (Settings::quiet(), Some(Trouble::StartedOver)),
        }
    }

    /// The settings in `dir` and what was wrong with them, for the app's start and for a
    /// change: what was wrong is put right, with the original kept beside
    /// ([`keep_original`]). Called under the save lock.
    pub(super) fn load_repaired(dir: &Path) -> (Settings, Option<Trouble>) {
        let found = Self::read_disk(dir);
        let held = matches!(found, OnDisk::Unreadable(_));
        let (settings, trouble) = Self::usable(dir, found);
        let path = Self::path(dir);
        if held {
            // Something else has it open, so it may well be right: it stays as it is, and
            // the next change is made on it. The copy is the same settings.
            return (settings, trouble.filter(|trouble| *trouble != Trouble::FromCopy));
        }
        if trouble.is_some() {
            keep_original(&path);
            if let Err(e) = settings.save_locked(dir) {
                tracing::warn!(error = %e, "can't put the settings file right yet");
            }
        } else if let Ok(text) = fs::read(&path) {
            // Another version or a hand may have changed it since the last save here.
            Self::keep_copy(dir, &text);
        }
        (settings, trouble)
    }

    /// What `text` holds, and the settings whose values didn't fit.
    fn parse(text: &str) -> serde_json::Result<(Settings, Vec<String>)> {
        // Some editors start a file with a byte order mark.
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        let (mut settings, lost) = match serde_json::from_str::<Settings>(text) {
            // Serde would take a list for settings too.
            Ok(settings) if text.trim_start().starts_with('{') => (settings, Vec::new()),
            _ => rescue(&serde_json::from_str(text)?),
        };
        settings.move_tray_icon_default();
        Ok((transfer::take_kept(settings.sanitized()), lost))
    }

    /// Reads the settings file.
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
        match read.map(|text| Self::parse(&text)) {
            Ok(Ok((settings, lost))) => OnDisk::Read { settings: Box::new(settings), lost },
            Ok(Err(e)) => OnDisk::Corrupt(e),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => OnDisk::Missing,
            // Not even text: as corrupt as text that isn't settings.
            Err(e) if e.kind() == std::io::ErrorKind::InvalidData => {
                OnDisk::Corrupt(serde::de::Error::custom(e))
            }
            Err(e) => OnDisk::Unreadable(e),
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
        let (mut settings, _) = Settings::load_repaired(dir);
        let before = settings.clone();
        change(&mut settings);
        if settings == before {
            return Ok(());
        }
        settings.save_locked(dir)
    }

    pub(super) fn save_locked(&self, dir: &Path) -> std::io::Result<()> {
        let text = serde_json::to_vec_pretty(self)?;
        nectarlink_core::state_file::write_private(&Self::path(dir), &text)?;
        // After the file itself: cut off at any point, one of the two is whole.
        Self::keep_copy(dir, &text);
        Ok(())
    }

    /// Keeps `text`, the settings file as it is now, as the last copy. Without it the
    /// settings are saved all the same.
    fn keep_copy(dir: &Path, text: &[u8]) {
        let copy = Self::copy_path(dir);
        if fs::read(&copy).is_ok_and(|kept| kept == text) {
            return;
        }
        if let Err(e) = nectarlink_core::state_file::write_private(&copy, text) {
            tracing::warn!(error = %e, "can't keep a copy of the settings");
        }
    }
}

/// What reading the settings file found.
pub(super) enum OnDisk {
    /// The settings, and those of them whose values didn't fit ([`rescue`]).
    Read {
        settings: Box<Settings>,
        lost: Vec<String>,
    },
    Missing,
    /// It couldn't be read, even after a few tries.
    Unreadable(std::io::Error),
    /// It isn't settings.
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
