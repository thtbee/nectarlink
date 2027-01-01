// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! `WifiShare`: QML singleton for sharing one Wi-Fi network with a phone, either way (#1781,
//! crate::wifi_share). It never hands QML a password; one goes the other way only from the
//! field it's typed in.

use std::pin::Pin;

use cxx_qt::Threading;
use cxx_qt_lib::QString;

use crate::{core_host, state::Changes, wifi_share};

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    #[auto_cxx_name]
    unsafe extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        /// A network a phone offers, as JSON (`crate::wifi_share::offer_json`), or `{}`.
        #[qproperty(QString, offer)]
        /// The sheet for giving one, as JSON (`crate::wifi_share::share_json`), or `{}`.
        #[qproperty(QString, share)]
        /// For each phone's row in Settings, by ID: `{ "allowed": bool, "blocked": why not }`.
        #[qproperty(QString, phones)]
        type WifiShare = super::WifiShareRust;

        #[qinvokable]
        fn open(self: &WifiShare, device: &QString);
        #[qinvokable]
        fn pick(self: &WifiShare, network: &QString);
        #[qinvokable]
        fn type_one(self: &WifiShare);
        #[qinvokable]
        fn share_picked(self: &WifiShare);
        #[qinvokable]
        fn share_typed(self: &WifiShare, name: &QString, password: &QString);
        /// Closes the sheet, and takes back what nobody answered yet.
        #[qinvokable]
        fn close(self: &WifiShare);
        /// Adds the network offered, and joins it when `join`.
        #[qinvokable]
        fn accept(self: &WifiShare, offer: &QString, join: bool);
        #[qinvokable]
        fn decline(self: &WifiShare, offer: &QString);
        #[qinvokable]
        fn copy_password(self: &WifiShare, offer: &QString);
    }

    impl cxx_qt::Threading for WifiShare {}
    impl cxx_qt::Initialize for WifiShare {}
}

#[derive(Default)]
pub struct WifiShareRust {
    offer: QString,
    share: QString,
    phones: QString,
}

impl cxx_qt::Initialize for qobject::WifiShare {
    fn initialize(self: Pin<&mut Self>) {
        let _step = crate::open_steps::step("WifiShare");
        super::subscribe(
            self.qt_thread(),
            Changes::WIFI_SHARE | Changes::DEVICES | Changes::CAPABILITIES | Changes::STATUS,
            Self::refresh,
        );
    }
}

fn phones_json() -> String {
    let phones: Vec<_> =
        core_host::host().hub.read(|s| s.devices.iter().filter(|d| !d.is_pc()).map(|d| d.id).collect());
    let rows = phones.into_iter().map(|id| {
        let row =
            serde_json::json!({ "allowed": wifi_share::allowed(id), "blocked": wifi_share::blocked(id) });
        (id.to_string(), row)
    });
    serde_json::Value::Object(rows.collect()).to_string()
}

impl qobject::WifiShare {
    pub fn refresh(mut self: Pin<&mut Self>) {
        self.as_mut().set_offer(QString::from(&wifi_share::offer_json()));
        self.as_mut().set_share(QString::from(&wifi_share::share_json()));
        self.as_mut().set_phones(QString::from(&phones_json()));
    }

    pub fn open(&self, device: &QString) {
        if let Some(id) = super::parse_device(device) {
            wifi_share::open(id);
        }
    }

    pub fn pick(&self, network: &QString) {
        wifi_share::pick(&String::from(network));
    }

    pub fn type_one(&self) {
        wifi_share::type_one();
    }

    pub fn share_picked(&self) {
        wifi_share::share_picked();
    }

    pub fn share_typed(&self, name: &QString, password: &QString) {
        let password = nectarlink_core::Zeroizing::new(String::from(password));
        wifi_share::share_typed(&String::from(name), &password);
    }

    pub fn close(&self) {
        wifi_share::close();
    }

    pub fn accept(&self, offer: &QString, join: bool) {
        wifi_share::accept(&String::from(offer), join);
    }

    pub fn decline(&self, offer: &QString) {
        wifi_share::decline(&String::from(offer));
    }

    pub fn copy_password(&self, offer: &QString) {
        wifi_share::copy_password(&String::from(offer));
    }
}
