// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Settings to a file and back (#1607): the file is
//! `crate::settings::transfer`'s; this reads and writes it for Settings and
//! applies an imported one to the running app.

use std::{path::Path, pin::Pin};

use cxx_qt::Threading;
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

/// Reads and writes the files, in the order asked: the user's folder can be on
/// a drive that's slow to answer.
static FILES: crate::worker::Worker = crate::worker::Worker::new("settings-file");

/// What checking a file found, for Settings: `{ ok, error,
/// applied, changed, skipped, later, excluded, byHand, shortened }`, `skipped` the keys
/// left out, in name order, `later` those kept for a newer version, `byHand` those left to the user, and
/// `shortened` what's then kept for less time than now, as `{ key, days }`.
fn report(result: &Result<transfer::Imported, String>) -> QString {
    let value = match result {
        Ok(imported) => serde_json::json!({
            "ok": true,
            "error": "",
            "applied": imported.applied.len(),
            "changed": imported.changed,
            "skipped": keys(imported, |why| !matches!(why, Skip::ByHand | Skip::Later)),
            "later": keys(imported, |why| why == Skip::Later),
            "byHand": keys(imported, |why| why == Skip::ByHand),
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
            "later": [],
            "excluded": 0,
            "byHand": [],
            "shortened": [],
        }),
    };
    QString::from(&value.to_string())
}

/// The keys left out for a reason `why` takes.
fn keys(imported: &transfer::Imported, why: fn(Skip) -> bool) -> Vec<&str> {
    imported.skipped.iter().filter(|(_, reason)| why(*reason)).map(|(key, _)| key.as_str()).collect()
}

/// The text of the settings file at `path` (none: the picker's URL named no
/// file here), or why it can't be read.
fn read_file(path: Option<&Path>) -> Result<String, String> {
    let unreadable = || tr!("Prefs", "Couldn't read this file.");
    let path = path.ok_or_else(unreadable)?;
    let size = std::fs::metadata(path).map_err(|_| unreadable())?.len();
    if size > transfer::MAX_FILE_BYTES {
        return Err(tr!("Prefs", "This isn't a NectarLink settings file."));
    }
    std::fs::read_to_string(path).map_err(|_| tr!("Prefs", "This isn't a NectarLink settings file."))
}

/// The text [`read_file`] gave, read for importing over `current`.
fn read_import(text: Result<String, String>, current: &Settings) -> Result<transfer::Imported, String> {
    transfer::import(&text?, current).map_err(|error| match error {
        ImportError::NotJson | ImportError::NotSettings => {
            tr!("Prefs", "This isn't a NectarLink settings file.")
        }
        ImportError::FromPhone => {
            tr!("Prefs", "These are a phone's settings. Export a file from a PC instead.")
        }
        ImportError::Newer => {
            tr!("Prefs", "These settings are from a newer NectarLink. Update NectarLink to import them.")
        }
    })
}

/// Writes a settings file only its user can read; whether it's all on the disk.
fn write_file(path: Option<&Path>, text: &str) -> bool {
    path.is_some_and(|path| {
        crate::settings::create_private_file(path)
            .and_then(|mut file| {
                use std::io::Write;
                file.write_all(text.as_bytes())?;
                file.sync_all()
            })
            .inspect_err(|e| tracing::warn!(error = %e, "can't export the settings"))
            .is_ok()
    })
}

impl qobject::Preferences {
    /// The settings as they are, with what earlier files brought for a newer version.
    fn settings_for_a_file(&self) -> Settings {
        let import_later = crate::settings::planned(&crate::core_host::host().data_dir).import_later;
        Settings { import_later, ..self.current_settings() }
    }

    pub fn export_settings(&self, url: &QString) {
        let text = transfer::export(&self.settings_for_a_file(), env!("CARGO_PKG_VERSION"));
        let path = folder_from_url(url);
        FILES.run(move || {
            show_message(if write_file(path.as_deref(), &text) {
                tr!("Prefs", "Settings saved to a file.")
            } else {
                tr!("Prefs", "Couldn't save the settings.")
            });
        });
    }

    pub fn check_settings_file(&self, url: &QString) {
        let (qt, path, url) = (self.qt_thread(), folder_from_url(url), String::from(url));
        FILES.run(move || {
            let text = read_file(path.as_deref());
            let _ = qt.queue(move |p| {
                let found = report(&read_import(text, &p.settings_for_a_file()));
                p.settings_file_checked(QString::from(&url), found);
            });
        });
    }

    pub fn import_settings(&self, url: &QString) {
        let (qt, path) = (self.qt_thread(), folder_from_url(url));
        FILES.run(move || {
            let text = read_file(path.as_deref());
            let _ = qt.queue(move |p| {
                // Over the settings as they are now: some may have changed since it was picked.
                let current = p.settings_for_a_file();
                match read_import(text, &current) {
                    Ok(imported) => {
                        p.apply_imported(&current, imported.settings);
                        show_message(tr!("Prefs", "Settings imported."));
                    }
                    Err(error) => show_message(error),
                }
            });
        });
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
        if settings.phone_mic_auto_start != before.phone_mic_auto_start {
            crate::phone_mic::set_auto_start(settings.phone_mic_auto_start);
        }
        if settings.import_later != before.import_later {
            let dir = &crate::core_host::host().data_dir;
            crate::settings::save_import_later(dir, settings.import_later.clone());
        }
        self.as_mut().project_settings(settings);
        self.save();
    }
}
