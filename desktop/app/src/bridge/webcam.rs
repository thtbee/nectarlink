// SPDX-License-Identifier: GPL-3.0-or-later
//! `Webcam`: QML singleton exposing the Windows virtual camera add-on status,
//! webcam preferences (phone, 720p, 1080p or 4K when the camera can, mirror),
//! live stream state, and the camera window (Discussion 941).

use crate::i18n::tr;
use std::pin::Pin;

use cxx_qt::Threading;
use cxx_qt_lib::QString;

use crate::{
    camera_window,
    state::Changes,
    webcam::{self, Phase},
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
        #[qproperty(bool, addon_registered, cxx_name = "addonRegistered")]
        #[qproperty(bool, addon_busy, cxx_name = "addonBusy")]
        #[qproperty(bool, addon_needs_program_files, cxx_name = "addonNeedsProgramFiles")]
        #[qproperty(bool, addon_needs_signed_app, cxx_name = "addonNeedsSignedApp")]
        #[qproperty(QString, addon_status, cxx_name = "addonStatus")]
        #[qproperty(bool, addon_needs_approval, cxx_name = "addonNeedsApproval")]
        #[qproperty(QString, selected_phone, cxx_name = "selectedPhone")]
        #[qproperty(QString, selected_phone_name, cxx_name = "selectedPhoneName")]
        #[qproperty(i32, height)]
        #[qproperty(bool, uhd)]
        #[qproperty(QString, camera)]
        #[qproperty(bool, mirror)]
        #[qproperty(bool, torch)]
        #[qproperty(QString, phase)]
        #[qproperty(QString, active_device, cxx_name = "activeDevice")]
        #[qproperty(QString, status_text, cxx_name = "statusText")]
        #[qproperty(bool, window_open, cxx_name = "windowOpen")]
        #[qproperty(bool, window_owns_stream, cxx_name = "windowOwnsStream")]
        #[qproperty(QString, window_device, cxx_name = "windowDevice")]
        #[qproperty(QString, window_device_name, cxx_name = "windowDeviceName")]
        type Webcam = super::WebcamRust;
    }

    impl cxx_qt::Threading for Webcam {}
    impl cxx_qt::Initialize for Webcam {}

    unsafe extern "RustQt" {
        #[qinvokable]
        #[cxx_name = "setupAddon"]
        fn setup_addon(self: &Webcam);
        #[qinvokable]
        #[cxx_name = "openApprovalSettings"]
        fn open_approval_settings(self: &Webcam);
        #[qinvokable]
        #[cxx_name = "removeAddon"]
        fn remove_addon(self: &Webcam);
        #[qinvokable]
        #[cxx_name = "selectPhone"]
        fn select_phone(self: &Webcam, device: &QString);
        #[qinvokable]
        #[cxx_name = "setResolution"]
        fn set_resolution(self: &Webcam, height: i32);
        #[qinvokable]
        #[cxx_name = "setMirrorImage"]
        fn set_mirror_image(self: &Webcam, on: bool);
        #[qinvokable]
        #[cxx_name = "setTorchOnStart"]
        fn set_torch_on_start(self: &Webcam, on: bool);
        #[qinvokable]
        fn start(self: &Webcam, device: &QString);
        #[qinvokable]
        fn stop(self: &Webcam);
        #[qinvokable]
        #[cxx_name = "setPreviewVisible"]
        fn set_preview_visible(self: &Webcam, owner: &QString, active: bool);
        /// Opens the camera window for `device`, starting its camera if
        /// nothing streams; open already, it's brought to the front.
        #[qinvokable]
        #[cxx_name = "openWindow"]
        fn open_window(self: Pin<&mut Webcam>, device: &QString);
        #[qinvokable]
        #[cxx_name = "closeWindow"]
        fn close_window(self: &Webcam);
        #[qinvokable]
        #[cxx_name = "windowPlace"]
        fn window_place(self: &Webcam) -> QString;
        #[qinvokable]
        #[cxx_name = "saveWindowPlace"]
        fn save_window_place(self: &Webcam, x: i32, y: i32, width: i32, height: i32, on_top: bool, turn: i32);
        /// The camera window was asked for while it's open.
        #[qsignal]
        #[cxx_name = "windowRaiseRequested"]
        fn window_raise_requested(self: Pin<&mut Webcam>);
    }
}

#[derive(Default)]
pub struct WebcamRust {
    addon_registered: bool,
    addon_busy: bool,
    addon_needs_program_files: bool,
    addon_needs_signed_app: bool,
    addon_status: QString,
    addon_needs_approval: bool,
    selected_phone: QString,
    selected_phone_name: QString,
    height: i32,
    uhd: bool,
    camera: QString,
    mirror: bool,
    torch: bool,
    phase: QString,
    active_device: QString,
    status_text: QString,
    window_open: bool,
    window_owns_stream: bool,
    window_device: QString,
    window_device_name: QString,
}

impl cxx_qt::Initialize for qobject::Webcam {
    fn initialize(mut self: Pin<&mut Self>) {
        self.as_mut()
            .on_camera_changed(|w| {
                let c = String::from(w.camera());
                if !c.is_empty() && c != webcam::camera() {
                    webcam::set_camera(&c);
                }
            })
            .release();
        super::subscribe(
            self.qt_thread(),
            Changes::WEBCAM | Changes::DEVICES | Changes::CAPABILITIES,
            Self::refresh,
        );
    }
}

impl qobject::Webcam {
    fn refresh(mut self: Pin<&mut Self>) {
        let hub = &crate::core_host::host().hub;
        self.as_mut().set_addon_registered(webcam::addon_registered());
        self.as_mut().set_addon_busy(webcam::addon_busy());
        self.as_mut().set_addon_needs_program_files(webcam::addon_needs_program_files());
        self.as_mut().set_addon_needs_signed_app(webcam::addon_needs_signed_app());
        self.as_mut().set_addon_status(QString::from(&webcam::addon_status()));
        self.as_mut().set_addon_needs_approval(webcam::addon_needs_approval());
        self.as_mut().set_height(webcam::height() as i32);
        self.as_mut().set_uhd(webcam::uhd());
        self.as_mut().set_camera(QString::from(webcam::camera()));
        self.as_mut().set_mirror(webcam::mirror());
        self.as_mut().set_torch(webcam::torch());

        let selected = webcam::selected_phone();
        let selected_id = selected.map(|id| id.to_string()).unwrap_or_default();
        let selected_name = selected.and_then(|id| hub.read(|s| s.name_of(&id))).unwrap_or_default();
        self.as_mut().set_selected_phone(QString::from(&selected_id));
        self.as_mut().set_selected_phone_name(QString::from(&selected_name));

        let (phase_str, active_dev, status) = match webcam::phase() {
            Phase::Idle => ("idle", String::new(), String::new()),
            Phase::Asking { device } => {
                let name = hub.read(|s| s.name_of(&device)).unwrap_or_else(|| "phone".into());
                ("asking", device.to_string(), tr!("Webcam", "Starting camera on %1…", name))
            }
            Phase::Streaming { device, width, height, fps } => {
                let name = hub.read(|s| s.name_of(&device)).unwrap_or_else(|| "phone".into());
                (
                    "streaming",
                    device.to_string(),
                    tr!("Webcam", "Streaming %1 × %2 · %3 fps from %4", width, height, fps, name),
                )
            }
            Phase::Ended { reason } => ("ended", String::new(), reason),
        };
        self.as_mut().set_phase(QString::from(phase_str));
        self.as_mut().set_active_device(QString::from(&active_dev));
        self.as_mut().set_status_text(QString::from(&status));

        let shown = camera_window::shown_device();
        let shown_name = shown.and_then(|id| hub.read(|s| s.name_of(&id))).unwrap_or_default();
        self.as_mut().set_window_open(camera_window::is_open());
        self.as_mut().set_window_owns_stream(camera_window::owns_stream());
        self.as_mut().set_window_device(QString::from(&shown.map(|id| id.to_string()).unwrap_or_default()));
        self.as_mut().set_window_device_name(QString::from(&shown_name));
    }

    pub fn setup_addon(&self) {
        webcam::setup_addon();
    }

    pub fn open_approval_settings(&self) {
        webcam::open_approval_settings();
    }

    pub fn remove_addon(&self) {
        webcam::remove_addon();
    }

    pub fn select_phone(&self, device: &QString) {
        if let Some(id) = super::parse_device(device) {
            webcam::set_selected_phone(id);
        }
    }

    pub fn set_resolution(&self, height: i32) {
        webcam::set_height(height.max(0) as u32);
    }

    pub fn set_mirror_image(&self, on: bool) {
        webcam::set_mirror(on);
    }

    pub fn set_torch_on_start(&self, on: bool) {
        webcam::set_torch(on);
    }

    pub fn start(&self, device: &QString) {
        webcam::start(super::parse_device(device));
    }

    pub fn stop(&self) {
        webcam::stop();
    }

    pub fn set_preview_visible(&self, owner: &QString, active: bool) {
        webcam::set_preview_visible(&String::from(owner), active);
    }

    pub fn open_window(self: Pin<&mut Self>, device: &QString) {
        let was_open = camera_window::is_open();
        camera_window::open(super::parse_device(device));
        if was_open {
            self.window_raise_requested();
        }
    }

    pub fn close_window(&self) {
        camera_window::close();
    }

    pub fn window_place(&self) -> QString {
        QString::from(&camera_window::place_json())
    }

    pub fn save_window_place(&self, x: i32, y: i32, width: i32, height: i32, on_top: bool, turn: i32) {
        camera_window::save_place(camera_window::Place::new(x, y, width, height, on_top, turn));
    }
}
