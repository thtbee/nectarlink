// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! `ShareTo`: QML singleton for what was shared from another app and waits for
//! its device, with more than one to choose from (`crate::send_to`).

use std::pin::Pin;

use cxx_qt::Threading;
use cxx_qt_lib::QString;

use crate::{send_to, state::Changes};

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
        /// What waits and the devices it can go to, as JSON ("" for nothing;
        /// see `crate::send_to::waiting_json`).
        #[qproperty(QString, waiting)]
        type ShareTo = super::ShareToRust;
    }

    impl cxx_qt::Threading for ShareTo {}
    impl cxx_qt::Initialize for ShareTo {}

    unsafe extern "RustQt" {
        /// Sends it to `device`.
        #[qinvokable]
        fn pick(self: &ShareTo, device: &QString);
        /// Sends it nowhere.
        #[qinvokable]
        fn cancel(self: &ShareTo);
        #[qinvokable]
        fn refresh(self: Pin<&mut ShareTo>);
    }
}

#[derive(Default)]
pub struct ShareToRust {
    waiting: QString,
}

impl cxx_qt::Initialize for qobject::ShareTo {
    fn initialize(mut self: Pin<&mut Self>) {
        let _step = crate::open_steps::step("ShareTo");
        super::subscribe(self.qt_thread(), Changes::SHARE_TO | Changes::DEVICES, Self::refresh);
        self.as_mut().refresh();
    }
}

impl qobject::ShareTo {
    pub fn refresh(self: Pin<&mut Self>) {
        self.set_waiting(QString::from(&send_to::waiting_json()));
    }

    pub fn pick(&self, device: &QString) {
        if let Some(device) = super::parse_device(device) {
            send_to::send_waiting(device);
        }
    }

    pub fn cancel(&self) {
        send_to::drop_waiting();
    }
}
