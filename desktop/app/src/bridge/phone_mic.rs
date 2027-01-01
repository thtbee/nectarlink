// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! `PhoneMic`: QML singleton for Phone as microphone (crate::phone_mic):
//! whether a phone's microphone is off, asked for or live, and which output
//! it plays into.

use std::pin::Pin;

use cxx_qt::Threading;
use cxx_qt_lib::QString;

use crate::{
    phone_mic::{self, Phase},
    state::Changes,
};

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
        /// "off", "asking" (waiting for the phone's user) or "live".
        #[qproperty(QString, phase)]
        /// The phone it asks or listens to, else the one it would ask ("" when none).
        #[qproperty(QString, device)]
        #[qproperty(QString, device_name, cxx_name = "deviceName")]
        /// The output devices, as JSON: `[{ "id", "name" }]`.
        #[qproperty(QString, outputs)]
        /// The output it plays into (an ID from `outputs`).
        #[qproperty(QString, output)]
        #[qproperty(QString, output_name, cxx_name = "outputName")]
        /// Whether `output` is a virtual audio cable (apps see it as a microphone).
        #[qproperty(bool, cable)]
        /// VB-CABLE on Windows (`mic_setup::Cable::state`); "" until it was looked for.
        #[qproperty(QString, mic_setup, cxx_name = "micSetup")]
        /// What its microphone is called, and the output that plays into it.
        #[qproperty(QString, mic_input, cxx_name = "micInput")]
        #[qproperty(QString, mic_render, cxx_name = "micRender")]
        /// NectarLink installed it, and offers to remove it.
        #[qproperty(bool, mic_removable, cxx_name = "micRemovable")]
        /// It has to be installed by hand on this PC.
        #[qproperty(bool, mic_by_hand, cxx_name = "micByHand")]
        /// How the last set-up or removal went (`mic_setup::run`), "" for nothing to say.
        #[qproperty(QString, setup_result, cxx_name = "setupResult")]
        #[qproperty(bool, setup_busy, cxx_name = "setupBusy")]
        /// The microphone plays into VB-CABLE only, and that isn't there now.
        #[qproperty(bool, cable_missing, cxx_name = "cableMissing")]
        /// How loud it plays, in percent (`minGain` to `maxGain`).
        #[qproperty(i32, gain)]
        #[qproperty(i32, min_gain, cxx_name = "minGain")]
        #[qproperty(i32, max_gain, cxx_name = "maxGain")]
        /// Whether it starts when an app opens the microphone it plays into (#1665).
        #[qproperty(bool, auto_start, cxx_name = "autoStart")]
        #[qproperty(bool, auto_start_supported, cxx_name = "autoStartSupported")]
        type PhoneMic = super::PhoneMicRust;
    }

    impl cxx_qt::Threading for PhoneMic {}
    impl cxx_qt::Initialize for PhoneMic {}

    unsafe extern "RustQt" {
        #[qinvokable]
        fn start(self: &PhoneMic, device: &QString);
        #[qinvokable]
        fn stop(self: &PhoneMic);
        /// Uses this phone's microphone from now on.
        #[qinvokable]
        #[cxx_name = "choosePhone"]
        fn choose_phone(self: &PhoneMic, device: &QString);
        #[qinvokable]
        #[cxx_name = "chooseOutput"]
        fn choose_output(self: &PhoneMic, id: &QString);
        #[qinvokable]
        #[cxx_name = "setLoudness"]
        fn set_loudness(self: &PhoneMic, percent: i32);
        /// Set-up's buttons: "install", "remove", "use", "rename", "restore" or "refresh".
        #[qinvokable]
        #[cxx_name = "micAction"]
        fn mic_action(self: Pin<&mut PhoneMic>, action: &QString);
        /// How loud the microphone was since the last call, 0 to 32768.
        #[qinvokable]
        #[cxx_name = "takePeak"]
        fn take_peak(self: &PhoneMic) -> i32;
        #[qinvokable]
        #[cxx_name = "setStartWithApps"]
        fn set_start_with_apps(self: &PhoneMic, on: bool);
        /// Lists the outputs again (one may have been plugged in).
        #[qinvokable]
        fn refresh(self: Pin<&mut PhoneMic>);
    }
}

#[derive(Default)]
pub struct PhoneMicRust {
    phase: QString,
    device: QString,
    device_name: QString,
    outputs: QString,
    output: QString,
    output_name: QString,
    cable: bool,
    mic_setup: QString,
    mic_input: QString,
    mic_render: QString,
    setup_result: QString,
    mic_removable: bool,
    mic_by_hand: bool,
    setup_busy: bool,
    cable_missing: bool,
    gain: i32,
    min_gain: i32,
    max_gain: i32,
    auto_start: bool,
    auto_start_supported: bool,
}

impl cxx_qt::Initialize for qobject::PhoneMic {
    fn initialize(self: Pin<&mut Self>) {
        let _step = crate::open_steps::step("PhoneMic");
        super::subscribe(
            self.qt_thread(),
            Changes::MIC | Changes::DEVICES | Changes::CAPABILITIES,
            Self::refresh,
        );
    }
}

impl qobject::PhoneMic {
    pub fn refresh(mut self: Pin<&mut Self>) {
        let phase = match phone_mic::phase() {
            Phase::Off => "off",
            Phase::Asking(_) => "asking",
            Phase::Live(_) => "live",
        };
        let (device, device_name) =
            phone_mic::phone().map(|(id, name)| (id.to_string(), name)).unwrap_or_default();
        self.as_mut().set_phase(QString::from(phase));
        self.as_mut().set_device(QString::from(&device));
        self.as_mut().set_device_name(QString::from(&device_name));
        self.as_mut().set_gain(phone_mic::gain() as i32);
        self.as_mut().set_min_gain(phone_mic::MIN_GAIN as i32);
        self.as_mut().set_max_gain(phone_mic::MAX_GAIN as i32);
        self.as_mut().set_auto_start(phone_mic::auto_start());
        self.as_mut().set_auto_start_supported(phone_mic::auto_start_supported());
        self.look_for_outputs();
    }

    /// Lists the sound outputs away from the GUI thread: Windows asks each
    /// device for its name, and this runs at every change to a phone.
    fn look_for_outputs(self: Pin<&mut Self>) {
        static OUTPUTS: crate::worker::Latest = crate::worker::Latest::new("mic-outputs");
        let qt = self.qt_thread();
        OUTPUTS.ask(phone_mic::outputs, move |selection| {
            let _ = qt.queue(move |object| {
                #[cfg(windows)]
                let mut object = object;
                #[cfg(windows)]
                {
                    object.as_mut().set_mic_input(QString::from(&selection.cable.name));
                    object.as_mut().set_mic_render(QString::from(&selection.cable.render));
                    object.as_mut().set_mic_setup(QString::from(selection.cable.state()));
                    object.as_mut().set_mic_removable(selection.cable.removable());
                    object.as_mut().set_mic_by_hand(crate::platform::mic_setup::by_hand());
                    object.as_mut().set_cable_missing(selection.needs_cable && selection.output.is_none());
                }
                object.show_outputs(selection.devices, selection.output);
            });
        });
    }

    fn show_outputs(
        mut self: Pin<&mut Self>,
        devices: Vec<nectarlink_core::AudioOutputDevice>,
        output: Option<String>,
    ) {
        let list: Vec<_> =
            devices.iter().map(|d| serde_json::json!({ "id": d.id, "name": d.name })).collect();
        let chosen = output.as_deref().and_then(|id| devices.iter().find(|d| d.id == id));
        let name = chosen.map(|d| d.name.clone()).unwrap_or_default();
        let cable = chosen.is_some_and(|d| phone_mic::is_cable(&d.name));
        self.as_mut().set_outputs(QString::from(&serde_json::Value::Array(list).to_string()));
        self.as_mut().set_output(QString::from(output.unwrap_or_default().as_str()));
        self.as_mut().set_output_name(QString::from(&name));
        self.set_cable(cable);
    }

    pub fn take_peak(&self) -> i32 {
        phone_mic::take_peak()
    }

    pub fn mic_action(mut self: Pin<&mut Self>, action: &QString) {
        let action = String::from(action);
        if *self.setup_busy() || phone_mic::phase() != Phase::Off {
            return;
        }
        let removing = action == "remove";
        self.as_mut().set_setup_result(QString::from(if removing { "removing" } else { "" }));
        if action == "refresh" {
            self.refresh();
            return;
        }
        self.as_mut().set_setup_busy(true);
        let qt = self.qt_thread();
        let worker = nectarlink_core::threads::spawn("mic-setup", move || {
            #[cfg(windows)]
            let result = crate::platform::mic_setup::run(&action, || {
                let _ = qt.queue(|object| object.set_setup_result(QString::from("slow")));
            });
            #[cfg(not(windows))]
            let result = "";
            let _ = qt.queue(move |mut object| {
                object.as_mut().set_setup_busy(false);
                object.as_mut().set_setup_result(QString::from(result));
                object.refresh();
            });
        });
        if worker.is_none() {
            self.as_mut().set_setup_busy(false);
            self.set_setup_result(QString::from(if removing { "remove_failed" } else { "failed" }));
        }
    }

    pub fn start(&self, device: &QString) {
        if *self.setup_busy() {
            return;
        }
        if let Some(id) = super::parse_device(device) {
            phone_mic::start(id);
        }
    }

    pub fn stop(&self) {
        phone_mic::stop();
    }

    pub fn choose_phone(&self, device: &QString) {
        if let Some(id) = super::parse_device(device) {
            phone_mic::choose_phone(id);
        }
    }

    pub fn choose_output(&self, id: &QString) {
        #[cfg(windows)]
        if !self.mic_input().is_empty() && id == self.mic_render() {
            phone_mic::set_output(crate::platform::mic_setup::ROUTE.to_owned());
            return;
        }
        phone_mic::set_output(String::from(id));
    }

    pub fn set_loudness(&self, percent: i32) {
        phone_mic::set_gain(percent.max(0) as u32);
    }

    pub fn set_start_with_apps(&self, on: bool) {
        phone_mic::set_auto_start(on);
    }
}
