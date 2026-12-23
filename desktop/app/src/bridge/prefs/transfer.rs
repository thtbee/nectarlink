// SPDX-License-Identifier: GPL-3.0-or-later
//! Settings to a file and back (#1607): the file is
//! `crate::settings::transfer`'s; this reads and writes it for Settings and
//! applies an imported one to the running app.

use std::pin::Pin;

use cxx_qt_lib::QString;

use super::{folders::folder_from_url, qobject};
use crate::{
    bridge::app::show_message,
    i18n::tr,
    settings::{
        Settings,
        transfer::{self, ImportError, Skip},
    },
};

/// What checking or importing a file found, for Settings: `{ ok, error,
/// applied, changed, skipped, excluded, shortened }`, `skipped` the keys
/// left out, in name order, and `shortened` what's then kept for less time
/// than now, as `{ key, days }`.
fn report(result: &Result<transfer::Imported, String>) -> QString {
    let value = match result {
        Ok(imported) => serde_json::json!({
            "ok": true,
            "error": "",
            "applied": imported.applied.len(),
            "changed": imported.changed,
            "skipped": imported.skipped.iter().map(|(key, _)| key.as_str()).collect::<Vec<_>>(),
            "excluded": imported.skipped.iter().filter(|(_, why)| *why == Skip::Excluded).count(),
            "shortened": imported
                .shortened
                .iter()
                .map(|(key, days)| serde_json::json!({ "key": key, "days": days }))
                .collect::<Vec<_>>(),
        }),
        Err(error) => serde_json::json!({
            "ok": false,
            "error": error,
            "applied": 0,
            "changed": 0,
            "skipped": [],
            "excluded": 0,
            "shortened": [],
        }),
    };
    QString::from(&value.to_string())
}

/// The text of the settings file a picker's URL names, or why it can't be read.
fn read_file(url: &QString) -> Result<String, String> {
    let unreadable = || tr!("Prefs", "Couldn't read this file.");
    let path = folder_from_url(url).ok_or_else(unreadable)?;
    let size = std::fs::metadata(&path).map_err(|_| unreadable())?.len();
    if size > transfer::MAX_FILE_BYTES {
        return Err(tr!("Prefs", "This isn't a NectarLink settings file."));
    }
    std::fs::read_to_string(&path).map_err(|_| tr!("Prefs", "This isn't a NectarLink settings file."))
}

/// The file at `url` read for importing over `current`.
fn read_import(url: &QString, current: &Settings) -> Result<transfer::Imported, String> {
    let text = read_file(url)?;
    transfer::import(&text, current).map_err(|error| match error {
        ImportError::NotJson | ImportError::NotSettings => {
            tr!("Prefs", "This isn't a NectarLink settings file.")
        }
        ImportError::Newer => {
            tr!("Prefs", "These settings are from a newer NectarLink. Update NectarLink to import them.")
        }
    })
}

impl qobject::Preferences {
    pub fn export_settings(&self, url: &QString) -> bool {
        let text = transfer::export(&self.current_settings(), env!("CARGO_PKG_VERSION"));
        let saved = folder_from_url(url).is_some_and(|path| {
            crate::settings::create_private_file(&path)
                .and_then(|mut file| {
                    use std::io::Write;
                    file.write_all(text.as_bytes())?;
                    file.sync_all()
                })
                .inspect_err(|e| tracing::warn!(error = %e, "can't export the settings"))
                .is_ok()
        });
        show_message(if saved {
            tr!("Prefs", "Settings saved to a file.")
        } else {
            tr!("Prefs", "Couldn't save the settings.")
        });
        saved
    }

    pub fn check_settings_file(&self, url: &QString) -> QString {
        report(&read_import(url, &self.current_settings()))
    }

    pub fn import_settings(mut self: Pin<&mut Self>, url: &QString) -> QString {
        let current = self.current_settings();
        let result = read_import(url, &current);
        match &result {
            Ok(imported) => {
                self.as_mut().apply_imported(&current, imported.settings.clone());
                show_message(tr!("Prefs", "Settings imported."));
            }
            Err(error) => show_message(error.clone()),
        }
        report(&result)
    }

    /// Puts imported settings to work, as if each had been changed here: the
    /// properties' handlers do what each change does, and it's all saved.
    /// Nothing the file didn't hold changes: `settings` is `before` with the
    /// file's keys applied.
    fn apply_imported(mut self: Pin<&mut Self>, before: &Settings, settings: Settings) {
        // The camera's and the phone microphone's settings are theirs, not
        // these properties': their own setters change and save them.
        if settings.webcam_height != before.webcam_height {
            crate::webcam::set_height(settings.webcam_height);
        }
        if settings.webcam_camera != before.webcam_camera {
            crate::webcam::set_camera(&settings.webcam_camera);
        }
        if settings.webcam_mirror != before.webcam_mirror {
            crate::webcam::set_mirror(settings.webcam_mirror);
        }
        if settings.webcam_torch != before.webcam_torch {
            crate::webcam::set_torch(settings.webcam_torch);
        }
        if settings.webcam_auto_start != before.webcam_auto_start {
            crate::webcam::set_auto_start(settings.webcam_auto_start);
        }
        if settings.webcam_source != before.webcam_source {
            crate::webcam::set_source(&settings.webcam_source);
        }
        if settings.phone_mic_gain != before.phone_mic_gain {
            crate::phone_mic::set_gain(settings.phone_mic_gain);
        }
        self.as_mut().project_settings(settings);
        self.save();
    }
}
