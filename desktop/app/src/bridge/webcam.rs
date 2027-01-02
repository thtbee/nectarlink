// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! `Webcam`: QML singleton exposing the virtual camera add-on status,
//! webcam source & preferences (camera, phone screen, video file, PC window;
//! phone, 720p/1080p/4K, mirror, torch), live stream state, and the camera
//! window (Discussion 941, #1351).

use crate::i18n::tr;
use std::pin::Pin;

use cxx_qt::Threading;
use cxx_qt_lib::{QString, QUrl};

use crate::{
    camera_window,
    state::Changes,
    webcam::{self, Phase, Source},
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
        #[qproperty(QString, source)]
        #[qproperty(QString, active_source, cxx_name = "activeSource")]
        #[qproperty(bool, phone_screen_supported, cxx_name = "phoneScreenSupported")]
        #[qproperty(bool, video_file_supported, cxx_name = "videoFileSupported")]
        #[qproperty(bool, pc_window_supported, cxx_name = "pcWindowSupported")]
        #[qproperty(bool, can_start, cxx_name = "canStart")]
        #[qproperty(QString, video_file, cxx_name = "videoFile")]
        #[qproperty(QString, video_file_name, cxx_name = "videoFileName")]
        #[qproperty(QString, pc_window_id, cxx_name = "pcWindowId")]
        #[qproperty(QString, pc_window_title, cxx_name = "pcWindowTitle")]
        #[qproperty(QString, pc_windows, cxx_name = "pcWindows")]
        #[qproperty(i32, height)]
        #[qproperty(bool, uhd)]
        #[qproperty(QString, camera)]
        #[qproperty(bool, mirror)]
        #[qproperty(bool, torch)]
        #[qproperty(bool, auto_start, cxx_name = "autoStart")]
        #[qproperty(bool, auto_start_supported, cxx_name = "autoStartSupported")]
        #[qproperty(QString, phase)]
        #[qproperty(QString, active_device, cxx_name = "activeDevice")]
        #[qproperty(QString, status_text, cxx_name = "statusText")]
        #[qproperty(bool, window_open, cxx_name = "windowOpen")]
        #[qproperty(bool, window_owns_stream, cxx_name = "windowOwnsStream")]
        #[qproperty(QString, window_device, cxx_name = "windowDevice")]
        #[qproperty(QString, window_device_name, cxx_name = "windowDeviceName")]
        #[qproperty(QString, controls)]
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
        #[cxx_name = "selectSource"]
        fn select_source(self: &Webcam, source: &QString);
        #[qinvokable]
        #[cxx_name = "chooseVideoFile"]
        fn choose_video_file(self: &Webcam, url: &QString);
        #[qinvokable]
        #[cxx_name = "clearVideoFile"]
        fn clear_video_file(self: &Webcam);
        #[qinvokable]
        #[cxx_name = "refreshPcWindows"]
        fn refresh_pc_windows(self: &Webcam);
        #[qinvokable]
        #[cxx_name = "selectPcWindow"]
        fn select_pc_window(self: &Webcam, id: &QString, title: &QString);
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
        #[cxx_name = "setStartWithApps"]
        fn set_start_with_apps(self: &Webcam, on: bool);
        /// Focus and meter at a point of the picture as shown (0..1 from its
        /// top left); `hold` keeps the focus there.
        #[qinvokable]
        #[cxx_name = "focusAt"]
        fn focus_at(self: &Webcam, x: f64, y: f64, hold: bool);
        #[qinvokable]
        #[cxx_name = "setFocusMode"]
        fn set_focus_mode(self: &Webcam, mode: &QString);
        #[qinvokable]
        #[cxx_name = "setFocusDistance"]
        fn set_focus_distance(self: &Webcam, distance: i32);
        #[qinvokable]
        #[cxx_name = "setExposure"]
        fn set_exposure(self: &Webcam, compensation: i32);
        #[qinvokable]
        #[cxx_name = "setExposureLock"]
        fn set_exposure_lock(self: &Webcam, on: bool);
        #[qinvokable]
        #[cxx_name = "setWhiteBalance"]
        fn set_white_balance(self: &Webcam, mode: &QString);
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
    source: QString,
    active_source: QString,
    phone_screen_supported: bool,
    video_file_supported: bool,
    pc_window_supported: bool,
    can_start: bool,
    video_file: QString,
    video_file_name: QString,
    pc_window_id: QString,
    pc_window_title: QString,
    pc_windows: QString,
    height: i32,
    uhd: bool,
    camera: QString,
    mirror: bool,
    torch: bool,
    auto_start: bool,
    auto_start_supported: bool,
    phase: QString,
    active_device: QString,
    status_text: QString,
    window_open: bool,
    window_owns_stream: bool,
    window_device: QString,
    window_device_name: QString,
    controls: QString,
}

impl cxx_qt::Initialize for qobject::Webcam {
    fn initialize(mut self: Pin<&mut Self>) {
        let _step = crate::open_steps::step("Webcam");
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

        let support = webcam::source_support();
        let eff_source = webcam::effective_source();
        self.as_mut().set_source(QString::from(eff_source.as_str()));
        self.as_mut().set_active_source(QString::from(webcam::active_source().as_str()));
        self.as_mut().set_phone_screen_supported(support.phone_screen);
        self.as_mut().set_video_file_supported(support.video_file);
        self.as_mut().set_pc_window_supported(support.pc_window);
        self.as_mut().set_can_start(webcam::can_start());
        self.as_mut().set_video_file(QString::from(&webcam::video_file().unwrap_or_default()));
        self.as_mut().set_video_file_name(QString::from(&webcam::video_file_name()));
        self.as_mut().set_pc_window_id(QString::from(&webcam::pc_window_id()));
        self.as_mut().set_pc_window_title(QString::from(&webcam::pc_window_title()));
        self.as_mut().set_pc_windows(QString::from(&webcam::pc_windows_json()));

        self.as_mut().set_height(webcam::height() as i32);
        self.as_mut().set_uhd(webcam::uhd());
        self.as_mut().set_camera(QString::from(webcam::camera()));
        self.as_mut().set_mirror(webcam::mirror());
        self.as_mut().set_torch(webcam::torch());
        self.as_mut().set_auto_start(webcam::auto_start());
        self.as_mut().set_auto_start_supported(webcam::auto_start_supported());

        let selected = webcam::selected_phone();
        let selected_id = selected.map(|id| id.to_string()).unwrap_or_default();
        let selected_name = selected.and_then(|id| hub.read(|s| s.name_of(&id))).unwrap_or_default();
        self.as_mut().set_selected_phone(QString::from(&selected_id));
        self.as_mut().set_selected_phone_name(QString::from(&selected_name));

        let (phase_str, active_dev, status) = match webcam::phase() {
            Phase::Idle => ("idle", String::new(), String::new()),
            Phase::Asking { source, device } => {
                let dev_str = device.map(|d| d.to_string()).unwrap_or_default();
                let name = device
                    .and_then(|d| hub.read(|s| s.name_of(&d)))
                    .unwrap_or_else(|| tr!("App", "your phone"));
                let text = match source {
                    Source::Camera => tr!("Webcam", "Starting camera on %1…", name),
                    Source::PhoneScreen => tr!("Webcam", "Waiting for %1 to share its screen…", name),
                    Source::VideoFile => tr!("Webcam", "Opening video file…"),
                    Source::PcWindow => tr!("Webcam", "Starting window capture…"),
                };
                ("asking", dev_str, text)
            }
            Phase::Streaming { source, device, width, height, fps } => {
                let dev_str = device.map(|d| d.to_string()).unwrap_or_default();
                let name = device
                    .and_then(|d| hub.read(|s| s.name_of(&d)))
                    .unwrap_or_else(|| tr!("App", "your phone"));
                let text = match source {
                    Source::Camera => {
                        tr!("Webcam", "Streaming %1 × %2 · %3 fps from %4", width, height, fps, name)
                    }
                    Source::PhoneScreen => {
                        tr!("Webcam", "Streaming %1's screen · %2 × %3 · %4 fps", name, width, height, fps)
                    }
                    Source::VideoFile => {
                        let file = webcam::video_file_name();
                        let label = if file.is_empty() { tr!("Webcam", "video file") } else { file };
                        tr!("Webcam", "Looping %1 · %2 × %3 · %4 fps", label, width, height, fps)
                    }
                    Source::PcWindow => {
                        let win = webcam::pc_window_title();
                        let label = if win.is_empty() { tr!("Webcam", "window") } else { win };
                        tr!("Webcam", "Streaming %1 · %2 × %3 · %4 fps", label, width, height, fps)
                    }
                };
                ("streaming", dev_str, text)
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
        self.as_mut().set_controls(QString::from(&webcam::controls_json()));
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

    pub fn select_source(&self, source: &QString) {
        webcam::set_source(&String::from(source));
    }

    pub fn choose_video_file(&self, url: &QString) {
        let path = QUrl::from(url)
            .to_local_file()
            .map(|p| String::from(&p))
            .filter(|p| !p.is_empty())
            .unwrap_or_else(|| String::from(url));
        let path = path.trim().to_owned();
        if !path.is_empty() {
            webcam::set_video_file(Some(path));
        }
    }

    pub fn clear_video_file(&self) {
        webcam::set_video_file(None);
    }

    pub fn refresh_pc_windows(&self) {
        webcam::refresh_pc_windows();
    }

    pub fn select_pc_window(&self, id: &QString, title: &QString) {
        webcam::set_pc_window(&String::from(id), &String::from(title));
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

    pub fn set_start_with_apps(&self, on: bool) {
        webcam::set_auto_start(on);
    }

    pub fn focus_at(&self, x: f64, y: f64, hold: bool) {
        webcam::focus_at(x, y, hold);
    }

    pub fn set_focus_mode(&self, mode: &QString) {
        webcam::set_focus_mode(&String::from(mode));
    }

    pub fn set_focus_distance(&self, distance: i32) {
        webcam::set_focus_distance(distance.max(0) as u32);
    }

    pub fn set_exposure(&self, compensation: i32) {
        webcam::set_exposure(compensation);
    }

    pub fn set_exposure_lock(&self, on: bool) {
        webcam::set_exposure_lock(on);
    }

    pub fn set_white_balance(&self, mode: &QString) {
        webcam::set_white_balance(&String::from(mode));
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
