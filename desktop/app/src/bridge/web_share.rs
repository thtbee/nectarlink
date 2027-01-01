// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! `WebShare`: QML singleton for the Share by QR code sheet (#1229,
//! crate::web_share): the share's link, QR code, files and transfers as one
//! JSON object the sheet reads, and what the sheet can do with it.

use std::{path::PathBuf, pin::Pin};

use cxx_qt::Threading;
use cxx_qt_lib::{QList, QString, QStringList, QUrl};

use crate::{state::Changes, transfers, web_share};

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        include!("cxx-qt-lib/qstringlist.h");
        type QStringList = cxx_qt_lib::QStringList;
    }

    unsafe extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        /// Everything the sheet shows, as JSON (see `crate::web_share::json`).
        #[qproperty(QString, state)]
        type WebShare = super::WebShareRust;
    }

    impl cxx_qt::Threading for WebShare {}
    impl cxx_qt::Initialize for WebShare {}

    unsafe extern "RustQt" {
        /// Starts sharing the picked files and folders (file URLs) and
        /// `texts`, and taking files sent back when `receive`.
        #[qinvokable]
        fn start(self: &WebShare, urls: &QStringList, texts: &QStringList, receive: bool);
        /// Shares more files and folders (file URLs).
        #[qinvokable]
        #[cxx_name = "addFiles"]
        fn add_files(self: &WebShare, urls: &QStringList);
        #[qinvokable]
        #[cxx_name = "addText"]
        fn add_text(self: &WebShare, text: &QString);
        #[qinvokable]
        #[cxx_name = "removeFile"]
        fn remove_file(self: &WebShare, id: i32);
        /// Ten more minutes.
        #[qinvokable]
        fn extend(self: &WebShare);
        #[qinvokable]
        fn stop(self: &WebShare);
        /// A new link for the same files, after one ended.
        #[qinvokable]
        fn restart(self: &WebShare);
        /// Shows the link on another of this PC's networks.
        #[qinvokable]
        #[cxx_name = "useAddress"]
        fn use_address(self: &WebShare, index: i32);
        /// Opens a file received through the share (by its transfer's id).
        #[qinvokable]
        #[cxx_name = "openReceived"]
        fn open_received(self: &WebShare, id: &QString);
        #[qinvokable]
        #[cxx_name = "showReceived"]
        fn show_received(self: &WebShare, id: &QString);
        #[qinvokable]
        fn refresh(self: Pin<&mut WebShare>);
    }
}

#[derive(Default)]
pub struct WebShareRust {
    state: QString,
}

impl cxx_qt::Initialize for qobject::WebShare {
    fn initialize(mut self: Pin<&mut Self>) {
        let _step = crate::open_steps::step("WebShare");
        super::subscribe(self.qt_thread(), Changes::WEB_SHARE, Self::refresh);
        self.as_mut().refresh();
    }
}

/// Local paths from the file URLs a file dialog gives.
fn local_paths(urls: &QStringList) -> Vec<PathBuf> {
    QList::<QString>::from(urls)
        .iter()
        .filter_map(|url| QUrl::from(url).to_local_file().map(|path| String::from(&path)))
        .filter(|path| !path.is_empty())
        .map(PathBuf::from)
        .collect()
}

fn received(id: &QString) -> Option<PathBuf> {
    String::from(id).parse::<u64>().ok().and_then(web_share::received_path)
}

impl qobject::WebShare {
    pub fn refresh(self: Pin<&mut Self>) {
        let state = web_share::json().to_string();
        self.set_state(QString::from(&state));
    }

    pub fn start(&self, urls: &QStringList, texts: &QStringList, receive: bool) {
        let texts =
            QList::<QString>::from(texts).iter().map(String::from).filter(|t| !t.trim().is_empty()).collect();
        web_share::start(local_paths(urls), texts, receive);
    }

    pub fn add_files(&self, urls: &QStringList) {
        web_share::add_files(local_paths(urls));
    }

    pub fn add_text(&self, text: &QString) {
        web_share::add_text(&String::from(text));
    }

    pub fn remove_file(&self, id: i32) {
        if let Ok(id) = u32::try_from(id) {
            web_share::remove_file(id);
        }
    }

    pub fn extend(&self) {
        web_share::extend();
    }

    pub fn stop(&self) {
        web_share::stop();
    }

    pub fn restart(&self) {
        web_share::restart();
    }

    pub fn use_address(&self, index: i32) {
        web_share::use_address(usize::try_from(index).unwrap_or(0));
    }

    pub fn open_received(&self, id: &QString) {
        if let Some(path) = received(id) {
            transfers::open(&path);
        }
    }

    pub fn show_received(&self, id: &QString) {
        if let Some(path) = received(id) {
            transfers::show_in_folder(&path);
        }
    }
}
