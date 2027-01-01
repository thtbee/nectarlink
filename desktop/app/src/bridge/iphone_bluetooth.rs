// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! `IphoneBluetooth`: QML singleton for "iPhone over Bluetooth (Preview)": how
//! each iPhone's bridge stands, and setting one up (`crate::iphone_bridge`).

use std::pin::Pin;

use cxx_qt::Threading;
use cxx_qt_lib::QString;

use crate::{core_host, doorbell, iphone_bridge, state::Changes};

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
        /// Whether this PC can have one: a Mac's own system does it.
        #[qproperty(bool, supported)]
        /// The setup going on, as JSON ("null" for none; see
        /// `crate::iphone_bridge::setup_view`).
        #[qproperty(QString, setup)]
        /// Goes up whenever a bridge stands otherwise: `view` is read again.
        #[qproperty(i32, revision)]
        /// The iPhone whose page is open, or "".
        #[qproperty(QString, shown)]
        /// Phone Link runs, which may interrupt the connection.
        #[qproperty(bool, phone_link, cxx_name = "phoneLink")]
        /// The number an iPhone shows while it pairs for the doorbell, as JSON
        /// ("null" for none; see `crate::doorbell::question`).
        #[qproperty(QString, pairing)]
        type IphoneBluetooth = super::IphoneBluetoothRust;
    }

    impl cxx_qt::Threading for IphoneBluetooth {}
    impl cxx_qt::Initialize for IphoneBluetooth {}

    unsafe extern "RustQt" {
        /// How the bridge to `device` stands, as JSON ("" when it isn't set up).
        #[qinvokable]
        fn view(self: &IphoneBluetooth, device: &QString) -> QString;
        /// Opens its page.
        #[qinvokable]
        fn open(self: Pin<&mut IphoneBluetooth>, device: &QString);
        #[qinvokable]
        fn close(self: Pin<&mut IphoneBluetooth>);
        /// Looks for the iPhone, to set it up or to pair again.
        #[qinvokable]
        fn look(self: &IphoneBluetooth, device: &QString);
        /// Goes on with the phone at `address`, one of those found.
        #[qinvokable]
        fn choose(self: &IphoneBluetooth, address: &QString);
        /// Whether both show the same number.
        #[qinvokable]
        fn answer(self: &IphoneBluetooth, same: bool);
        #[qinvokable]
        #[cxx_name = "stopLooking"]
        fn stop_looking(self: &IphoneBluetooth);
        #[qinvokable]
        fn retry(self: &IphoneBluetooth);
        #[qinvokable]
        fn remove(self: &IphoneBluetooth, device: &QString);
        /// The system's own Bluetooth settings.
        #[qinvokable]
        #[cxx_name = "openSystemSettings"]
        fn open_system_settings(self: &IphoneBluetooth);
        /// Windows' list of programs that start with it, where Phone Link is.
        #[qinvokable]
        #[cxx_name = "openStartupSettings"]
        fn open_startup_settings(self: &IphoneBluetooth);
        #[qinvokable]
        #[cxx_name = "checkPhoneLink"]
        fn check_phone_link(self: Pin<&mut IphoneBluetooth>);
        /// Turns its texts, contacts and recent calls on this PC on or off.
        #[qinvokable]
        #[cxx_name = "setTexts"]
        fn set_texts(self: &IphoneBluetooth, device: &QString, on: bool);
        /// Turns its calls through this PC on or off.
        #[qinvokable]
        #[cxx_name = "setCalls"]
        fn set_calls(self: &IphoneBluetooth, device: &QString, on: bool);
        /// How the doorbell of `device` stands, as JSON (`crate::doorbell::view`).
        #[qinvokable]
        fn doorbell(self: &IphoneBluetooth, device: &QString) -> QString;
        /// Wakes NectarLink on `device`, and lets it ring too.
        #[qinvokable]
        fn wake(self: &IphoneBluetooth, device: &QString, ring: bool);
        #[qinvokable]
        #[cxx_name = "endDoorbell"]
        fn end_doorbell(self: &IphoneBluetooth, device: &QString);
        /// Whether the iPhone that pairs shows the same number.
        #[qinvokable]
        #[cxx_name = "answerPairing"]
        fn answer_pairing(self: &IphoneBluetooth, same: bool);
        #[qinvokable]
        fn refresh(self: Pin<&mut IphoneBluetooth>);
    }
}

pub struct IphoneBluetoothRust {
    supported: bool,
    setup: QString,
    revision: i32,
    shown: QString,
    phone_link: bool,
    pairing: QString,
}

impl Default for IphoneBluetoothRust {
    fn default() -> Self {
        IphoneBluetoothRust {
            supported: iphone_bridge::SUPPORTED,
            setup: QString::from("null"),
            revision: 0,
            shown: QString::default(),
            phone_link: false,
            pairing: QString::from("null"),
        }
    }
}

impl cxx_qt::Initialize for qobject::IphoneBluetooth {
    fn initialize(mut self: Pin<&mut Self>) {
        let _step = crate::open_steps::step("IphoneBluetooth");
        super::subscribe(self.qt_thread(), Changes::IPHONE_BLUETOOTH, Self::refresh);
        self.as_mut().refresh();
    }
}

impl qobject::IphoneBluetooth {
    pub fn refresh(mut self: Pin<&mut Self>) {
        self.as_mut().set_setup(QString::from(&iphone_bridge::setup_view().to_string()));
        self.as_mut().set_pairing(QString::from(&doorbell::question().to_string()));
        let next = self.revision.wrapping_add(1);
        self.set_revision(next);
    }

    pub fn view(&self, device: &QString) -> QString {
        let view = super::parse_device(device).and_then(iphone_bridge::view);
        QString::from(&view.map(|v| v.to_string()).unwrap_or_default())
    }

    pub fn open(mut self: Pin<&mut Self>, device: &QString) {
        self.as_mut().check_phone_link();
        self.set_shown(device.clone());
    }

    pub fn close(self: Pin<&mut Self>) {
        iphone_bridge::stop_looking();
        self.set_shown(QString::default());
    }

    pub fn look(&self, device: &QString) {
        if let Some(device) = super::parse_device(device) {
            iphone_bridge::look_for(device);
        }
    }

    pub fn choose(&self, address: &QString) {
        iphone_bridge::choose(&address.to_string());
    }

    pub fn answer(&self, same: bool) {
        iphone_bridge::answer(same);
    }

    pub fn stop_looking(&self) {
        iphone_bridge::stop_looking();
    }

    pub fn retry(&self) {
        iphone_bridge::refresh();
    }

    pub fn remove(&self, device: &QString) {
        if let Some(device) = super::parse_device(device) {
            iphone_bridge::remove(device);
        }
    }

    pub fn open_system_settings(&self) {
        crate::calls::open_bluetooth_settings();
    }

    pub fn open_startup_settings(&self) {
        if let Err(e) = crate::platform::shell::open_url("ms-settings:startupapps") {
            tracing::warn!(error = %e, "can't open ms-settings:startupapps");
        }
    }

    pub fn set_texts(&self, device: &QString, on: bool) {
        if let Some(device) = super::parse_device(device) {
            crate::iphone_texts::set(device, on);
        }
    }

    pub fn set_calls(&self, device: &QString, on: bool) {
        if let Some(device) = super::parse_device(device) {
            crate::iphone_calls::set(device, on);
        }
    }

    pub fn doorbell(&self, device: &QString) -> QString {
        let view = super::parse_device(device).map(doorbell::view);
        QString::from(&view.map(|v| v.to_string()).unwrap_or_default())
    }

    pub fn wake(&self, device: &QString, ring: bool) {
        let (Some(device), Some(node)) = (super::parse_device(device), core_host::node()) else { return };
        core_host::spawn(async move {
            if let Err(e) = doorbell::wake(&node, device, ring).await {
                super::app::show_message(doorbell::describe(device, &e));
            }
        });
    }

    pub fn end_doorbell(&self, device: &QString) {
        if let Some(device) = super::parse_device(device) {
            doorbell::end(device);
        }
    }

    pub fn answer_pairing(&self, same: bool) {
        doorbell::answer(same);
    }

    pub fn check_phone_link(self: Pin<&mut Self>) {
        self.set_phone_link(iphone_bridge::phone_link_runs());
    }
}
