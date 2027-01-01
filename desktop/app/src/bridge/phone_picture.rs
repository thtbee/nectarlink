// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! `PhonePicture`: what Home draws on a phone's screen (Settings ›
//! Appearance › Phone picture), why a phone's wallpaper isn't there, and
//! picking the custom picture. The choice itself is `Preferences.phonePicture`.

use std::pin::Pin;

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::{QString, QUrl};

use crate::{phone_picture, state::Changes};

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
        /// Goes up whenever a picture or a reason changes, for bindings that
        /// read `source` and `status`.
        #[qproperty(i32, revision)]
        /// The custom picture as a file URL ("" when none was picked).
        #[qproperty(QString, custom)]
        /// A picked picture is being cut to shape.
        #[qproperty(bool, busy)]
        /// Why the last picked picture wasn't taken: "unreadable",
        /// "too_big", or "".
        #[qproperty(QString, problem)]
        type PhonePicture = super::PhonePictureRust;
    }

    impl cxx_qt::Threading for PhonePicture {}
    impl cxx_qt::Initialize for PhonePicture {}

    unsafe extern "RustQt" {
        /// What Home draws on the phone's screen: a picture's file URL, or ""
        /// for the theme's look.
        #[qinvokable]
        fn source(self: &PhonePicture, device: &QString) -> QString;
        /// Why the phone's wallpaper isn't shown while it's chosen: "old",
        /// "pc_off", "waiting", "offline", "live", "access", "store", "off",
        /// "none", or "" when it shows (or another choice is made).
        #[qinvokable]
        fn status(self: &PhonePicture, device: &QString) -> QString;
        /// Takes a picture file (a `file:` URL) as the custom picture.
        #[qinvokable]
        #[cxx_name = "pickCustom"]
        fn pick_custom(self: &PhonePicture, url: &QString);
        /// Clears the last failed custom-picture error, if any.
        #[qinvokable]
        #[cxx_name = "clearProblem"]
        fn clear_problem(self: &PhonePicture);
    }
}

#[derive(Default)]
pub struct PhonePictureRust {
    revision: i32,
    custom: QString,
    busy: bool,
    problem: QString,
}

impl cxx_qt::Initialize for qobject::PhonePicture {
    fn initialize(self: Pin<&mut Self>) {
        let _step = crate::open_steps::step("PhonePicture");
        super::subscribe(
            self.qt_thread(),
            Changes::PHONE_PICTURE | Changes::DEVICES | Changes::CAPABILITIES,
            Self::update_view,
        );
        self.update_view();
    }
}

impl qobject::PhonePicture {
    fn update_view(mut self: Pin<&mut Self>) {
        let custom = phone_picture::custom().map(|p| crate::icons::picture_url(&p)).unwrap_or_default();
        let (busy, problem) = phone_picture::pick_state();
        self.as_mut().set_custom(QString::from(&custom));
        self.as_mut().set_busy(busy);
        self.as_mut().set_problem(QString::from(&problem));
        let next = self.rust().revision.wrapping_add(1);
        self.as_mut().set_revision(next);
    }

    pub fn source(&self, device: &QString) -> QString {
        let Some(device) = super::parse_device(device) else { return QString::default() };
        let url = phone_picture::picture(&device).map(|p| crate::icons::picture_url(&p)).unwrap_or_default();
        QString::from(&url)
    }

    pub fn status(&self, device: &QString) -> QString {
        let Some(device) = super::parse_device(device) else { return QString::default() };
        QString::from(&phone_picture::status(&device))
    }

    pub fn pick_custom(&self, url: &QString) {
        let raw = QUrl::from(url)
            .to_local_file()
            .map(|p| String::from(&p))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| String::from(url));
        let raw = raw.trim();
        if !raw.is_empty() {
            phone_picture::pick_custom(std::path::PathBuf::from(raw));
        }
    }

    pub fn clear_problem(&self) {
        phone_picture::clear_problem();
    }
}
