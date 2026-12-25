// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! `Keymap`: key mapping for touch games in the mirror windows (#739,
//! crate::keymap). Each window asks for its own state by its key; anything
//! that changes a window's state bumps `revision`, which QML reads with it.

use std::pin::Pin;

use cxx_qt_lib::{QString, QUrl};

use crate::{i18n::tr, keymap};

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    unsafe extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        /// Goes up whenever a window's key mapping changes: read it with
        /// `state` so the binding follows.
        #[qproperty(i32, revision)]
        /// A joystick is sliding in some window: its `tick` has work.
        #[qproperty(bool, moving)]
        type Keymap = super::KeymapRust;
    }

    unsafe extern "RustQt" {
        /// Starts looking after a window, an app window of `app` (its package
        /// name) or the screen (""), with the profile it last used.
        #[qinvokable]
        fn open(self: Pin<&mut Keymap>, key: &QString, app: &QString);
        /// The window closed: its fingers lift.
        #[qinvokable]
        fn close(self: Pin<&mut Keymap>, key: &QString);
        /// The window's key mapping as JSON: `{ on, file, name, app,
        /// orientation, switchKey, switchLabel, items, profiles, warned }`.
        #[qinvokable]
        fn state(self: &Keymap, key: &QString) -> QString;
        /// Turns mapping on (on a picture `aspect` times as wide as it's
        /// tall) or off; whether it's on.
        #[qinvokable]
        #[cxx_name = "setOn"]
        fn set_on(self: Pin<&mut Keymap>, key: &QString, on: bool, aspect: f64) -> bool;
        /// Lifts the window's fingers (it lost the keyboard, say).
        #[qinvokable]
        fn lift(self: Pin<&mut Keymap>, key: &QString);
        /// The physical key a key event's `VideoView.nativeKey()` stands
        /// for (`KeyW`), or "".
        #[qinvokable]
        #[cxx_name = "keyName"]
        fn key_name(self: &Keymap, native: i32) -> QString;
        /// The mouse button `button` (a `Qt.MouseButton`) as a key (`MouseRight`), or "".
        #[qinvokable]
        #[cxx_name = "buttonName"]
        fn button_name(self: &Keymap, button: i32) -> QString;
        /// What a key is called on this PC's keyboard.
        #[qinvokable]
        fn label(self: &Keymap, name: &QString) -> QString;
        /// The key `name` typed `text`: its label from now on.
        #[qinvokable]
        #[cxx_name = "learnKeyCap"]
        fn learn_key_cap(self: &Keymap, name: &QString, text: &QString);
        /// A key or button `name` went down (or up) in the window, maybe a
        /// repeat: whether mapping took it, so the window doesn't send it on.
        #[qinvokable]
        #[cxx_name = "keyDown"]
        fn key_down(self: Pin<&mut Keymap>, key: &QString, name: &QString, repeat: bool) -> bool;
        #[qinvokable]
        #[cxx_name = "keyUp"]
        fn key_up(self: Pin<&mut Keymap>, key: &QString, name: &QString, repeat: bool) -> bool;
        /// The window's joysticks' next steps.
        #[qinvokable]
        fn tick(self: Pin<&mut Keymap>, key: &QString);
        /// Uses the profile in `file`.
        #[qinvokable]
        fn select(self: Pin<&mut Keymap>, key: &QString, file: &QString) -> bool;
        /// Makes and uses an empty profile called `name`; its file, or "".
        #[qinvokable]
        fn create(self: Pin<&mut Keymap>, key: &QString, name: &QString, landscape: bool) -> QString;
        /// Saves the editor's profile (a profile file's JSON) over the window's.
        #[qinvokable]
        fn save(self: Pin<&mut Keymap>, key: &QString, json: &QString) -> bool;
        /// Deletes the window's profile.
        #[qinvokable]
        fn remove(self: Pin<&mut Keymap>, key: &QString) -> bool;
        /// Copies in a shared profile file (a file URL) and uses it; says so
        /// when it can't be read.
        #[qinvokable]
        #[cxx_name = "importFile"]
        fn import_file(self: Pin<&mut Keymap>, key: &QString, url: &QString) -> bool;
        /// Writes the window's profile to a file URL, to share.
        #[qinvokable]
        #[cxx_name = "exportFile"]
        fn export_file(self: &Keymap, key: &QString, url: &QString) -> bool;
        /// The warning about online games was read.
        #[qinvokable]
        #[cxx_name = "setWarned"]
        fn set_warned(self: Pin<&mut Keymap>);
    }
}

#[derive(Default)]
pub struct KeymapRust {
    revision: i32,
    moving: bool,
}

impl qobject::Keymap {
    fn changed(mut self: Pin<&mut Self>) {
        let next = self.revision().wrapping_add(1);
        self.as_mut().set_revision(next);
        self.follow_moving();
    }

    fn follow_moving(mut self: Pin<&mut Self>) {
        let moving = keymap::moving();
        if *self.moving() != moving {
            self.as_mut().set_moving(moving);
        }
    }

    pub fn open(self: Pin<&mut Self>, key: &QString, app: &QString) {
        let app = String::from(app);
        let app = nectarlink_core::is_package_name(&app).then_some(app);
        keymap::open(&String::from(key), app);
        self.changed();
    }

    pub fn close(self: Pin<&mut Self>, key: &QString) {
        keymap::close(&String::from(key));
        self.changed();
    }

    pub fn state(&self, key: &QString) -> QString {
        QString::from(&keymap::state_json(&String::from(key)))
    }

    pub fn set_on(self: Pin<&mut Self>, key: &QString, on: bool, aspect: f64) -> bool {
        let now_on = keymap::set_on(&String::from(key), on, aspect);
        self.changed();
        now_on
    }

    pub fn lift(self: Pin<&mut Self>, key: &QString) {
        keymap::lift(&String::from(key));
        self.follow_moving();
    }

    pub fn key_name(&self, native: i32) -> QString {
        QString::from(keymap::keys::from_native(native).unwrap_or_default())
    }

    pub fn button_name(&self, button: i32) -> QString {
        QString::from(keymap::keys::from_button(button).unwrap_or_default())
    }

    pub fn label(&self, name: &QString) -> QString {
        QString::from(&keymap::label(&String::from(name)))
    }

    pub fn learn_key_cap(&self, name: &QString, text: &QString) {
        keymap::learn_key_cap(&String::from(name), &String::from(text));
    }

    pub fn key_down(self: Pin<&mut Self>, key: &QString, name: &QString, repeat: bool) -> bool {
        let taken = keymap::key_down(&String::from(key), &String::from(name), repeat);
        self.follow_moving();
        taken
    }

    pub fn key_up(self: Pin<&mut Self>, key: &QString, name: &QString, repeat: bool) -> bool {
        let taken = keymap::key_up(&String::from(key), &String::from(name), repeat);
        self.follow_moving();
        taken
    }

    pub fn tick(self: Pin<&mut Self>, key: &QString) {
        keymap::tick(&String::from(key));
        self.follow_moving();
    }

    pub fn select(self: Pin<&mut Self>, key: &QString, file: &QString) -> bool {
        let done = keymap::select(&String::from(key), &String::from(file));
        self.changed();
        done
    }

    pub fn create(self: Pin<&mut Self>, key: &QString, name: &QString, landscape: bool) -> QString {
        let file = keymap::create(&String::from(key), &String::from(name), landscape);
        if file.is_none() {
            crate::bridge::app::show_message(tr!("Keymap", "Couldn't make a new key mapping."));
        }
        self.changed();
        QString::from(&file.unwrap_or_default())
    }

    pub fn save(self: Pin<&mut Self>, key: &QString, json: &QString) -> bool {
        let done = keymap::save(&String::from(key), &String::from(json));
        if !done {
            crate::bridge::app::show_message(tr!("Keymap", "Couldn't save the key mapping."));
        }
        self.changed();
        done
    }

    pub fn remove(self: Pin<&mut Self>, key: &QString) -> bool {
        let done = keymap::remove(&String::from(key));
        self.changed();
        done
    }

    pub fn import_file(self: Pin<&mut Self>, key: &QString, url: &QString) -> bool {
        let done = local_path(url).is_some_and(|path| keymap::import(&String::from(key), &path));
        if !done {
            crate::bridge::app::show_message(tr!("Keymap", "This isn't a key mapping NectarLink can read."));
        }
        self.changed();
        done
    }

    pub fn export_file(&self, key: &QString, url: &QString) -> bool {
        let done = local_path(url).is_some_and(|path| keymap::export(&String::from(key), &path));
        crate::bridge::app::show_message(if done {
            tr!("Keymap", "Key mapping saved.")
        } else {
            tr!("Keymap", "Couldn't save the key mapping.")
        });
        done
    }

    pub fn set_warned(self: Pin<&mut Self>) {
        keymap::set_warned();
        self.changed();
    }
}

/// A file URL from a file dialog, as a path.
fn local_path(url: &QString) -> Option<std::path::PathBuf> {
    QUrl::from(url).to_local_file().map(|p| std::path::PathBuf::from(String::from(&p)))
}
