// SPDX-License-Identifier: GPL-3.0-or-later
//! `FtpShare`: QML singleton for LAN FTP/FTPS folder sharing (#1362,
//! `crate::ftp_share`).

use std::{path::PathBuf, pin::Pin};

use cxx_qt::Threading;
use cxx_qt_lib::{QString, QUrl};

use crate::{ftp_share, state::Changes};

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
        /// Current LAN FTP sharing state as JSON (`crate::ftp_share::json`).
        #[qproperty(QString, state)]
        type FtpShare = super::FtpShareRust;
    }

    impl cxx_qt::Threading for FtpShare {}
    impl cxx_qt::Initialize for FtpShare {}

    unsafe extern "RustQt" {
        #[qinvokable]
        fn start(self: &FtpShare);
        #[qinvokable]
        fn stop(self: &FtpShare);
        #[qinvokable]
        #[cxx_name = "rotateCredentials"]
        fn rotate_credentials(self: &FtpShare);
        #[qinvokable]
        #[cxx_name = "useAddress"]
        fn use_address(self: &FtpShare, index: i32);
        #[qinvokable]
        #[cxx_name = "addFolder"]
        fn add_folder(self: &FtpShare, url: &QString);
        #[qinvokable]
        #[cxx_name = "removeFolder"]
        fn remove_folder(self: &FtpShare, index: i32);
        #[qinvokable]
        #[cxx_name = "setFolderWritable"]
        fn set_folder_writable(self: &FtpShare, index: i32, writable: bool);
        #[qinvokable]
        #[cxx_name = "setRequireTls"]
        fn set_require_tls(self: &FtpShare, on: bool);
        #[qinvokable]
        #[cxx_name = "setOnlyPairedIps"]
        fn set_only_paired_ips(self: &FtpShare, on: bool);
        #[qinvokable]
        fn refresh(self: Pin<&mut FtpShare>);
    }
}

#[derive(Default)]
pub struct FtpShareRust {
    state: QString,
}

impl cxx_qt::Initialize for qobject::FtpShare {
    fn initialize(mut self: Pin<&mut Self>) {
        super::subscribe(self.qt_thread(), Changes::FTP_SHARE, Self::refresh);
        self.as_mut().refresh();
    }
}

fn local_path(url: &QString) -> Option<PathBuf> {
    let local = QUrl::from(url).to_local_file().map(|p| String::from(&p));
    let raw = local.unwrap_or_else(|| String::from(url));
    let trimmed = raw.trim();
    if trimmed.is_empty() { None } else { Some(PathBuf::from(trimmed)) }
}

impl qobject::FtpShare {
    pub fn refresh(self: Pin<&mut Self>) {
        let state = ftp_share::json().to_string();
        self.set_state(QString::from(&state));
    }

    pub fn start(&self) {
        ftp_share::start();
    }

    pub fn stop(&self) {
        ftp_share::stop();
    }

    pub fn rotate_credentials(&self) {
        ftp_share::rotate_credentials();
    }

    pub fn use_address(&self, index: i32) {
        ftp_share::use_address(usize::try_from(index).unwrap_or(0));
    }

    pub fn add_folder(&self, url: &QString) {
        if let Some(path) = local_path(url) {
            ftp_share::add_folder(path);
        }
    }

    pub fn remove_folder(&self, index: i32) {
        if let Ok(idx) = usize::try_from(index) {
            ftp_share::remove_folder(idx);
        }
    }

    pub fn set_folder_writable(&self, index: i32, writable: bool) {
        if let Ok(idx) = usize::try_from(index) {
            ftp_share::set_folder_writable(idx, writable);
        }
    }

    pub fn set_require_tls(&self, on: bool) {
        ftp_share::set_require_tls(on);
    }

    pub fn set_only_paired_ips(&self, on: bool) {
        ftp_share::set_only_paired_ips(on);
    }
}
