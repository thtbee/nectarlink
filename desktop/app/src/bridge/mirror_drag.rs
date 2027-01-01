// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! `MirrorDrag`: the files a mirror window offers to drag out onto the PC
//! (D845, `crate::mirror_drag`): its tray's phone photos, Download folder and
//! files just shared, and each phone's file just shared for the window's chip.

use std::{
    pin::Pin,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;

use crate::mirror_drag;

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
        /// The mirror window the tray is open in ("" for none).
        #[qproperty(QString, window_key, cxx_name = "windowKey")]
        /// The Photos section: "idle", "loading", "ready", "offline", "off",
        /// "unsupported" or "failed".
        #[qproperty(QString, photos_status, cxx_name = "photosStatus")]
        /// The Downloads section, as `photosStatus`.
        #[qproperty(QString, files_status, cxx_name = "filesStatus")]
        /// The phone's latest photos and videos (JSON: `[{ key, name, size, video }]`).
        #[qproperty(QString, photos)]
        /// The newest files in its Download folder (JSON, as `photos`).
        #[qproperty(QString, files)]
        /// Files it sent lately while mirrored (JSON, as `photos`).
        #[qproperty(QString, shared)]
        /// The thumbnails here (JSON: `{ key: file URL }`).
        #[qproperty(QString, thumbs)]
        /// Items on their way, here or failed (JSON: `{ key: { state, progress, why } }`).
        #[qproperty(QString, states)]
        /// Each phone's file just shared (JSON: `{ device: { key, name, thumb, serial } }`).
        #[qproperty(QString, arrivals)]
        /// Why the last item pressed didn't come ("" when it did).
        #[qproperty(QString, problem)]
        type MirrorDrag = super::MirrorDragRust;
    }

    impl cxx_qt::Threading for MirrorDrag {}
    impl cxx_qt::Initialize for MirrorDrag {}

    unsafe extern "RustQt" {
        /// Opens the tray in a mirror window, listing its phone's files.
        #[qinvokable]
        fn open(self: &MirrorDrag, key: &QString);
        /// Closes the tray in a mirror window (when it's open there),
        /// cancelling what's on its way.
        #[qinvokable]
        fn close(self: &MirrorDrag, key: &QString);
        /// Lists again what didn't list.
        #[qinvokable]
        fn reload(self: &MirrorDrag);
        /// Starts bringing an item over (it was pressed).
        #[qinvokable]
        fn prepare(self: &MirrorDrag, key: &QString);
        /// Brings a small item over before it's pressed (the pointer rests on it).
        #[qinvokable]
        fn prefetch(self: &MirrorDrag, key: &QString);
        /// Stops bringing an item over.
        #[qinvokable]
        fn cancel(self: &MirrorDrag, key: &QString);
        /// Starts the system drag of an item that's here; whether it was
        /// dropped somewhere.
        #[qinvokable]
        #[cxx_name = "startDrag"]
        fn start_drag(self: &MirrorDrag, key: &QString) -> bool;
        /// A phone's file just shared was dragged or its chip closed.
        #[qinvokable]
        #[cxx_name = "dismissArrival"]
        fn dismiss_arrival(self: &MirrorDrag, device: &QString);
    }
}

#[derive(Default)]
pub struct MirrorDragRust {
    window_key: QString,
    photos_status: QString,
    files_status: QString,
    photos: QString,
    files: QString,
    shared: QString,
    thumbs: QString,
    states: QString,
    arrivals: QString,
    problem: QString,
    /// What was last shown, to skip refreshes that change nothing.
    last: Option<mirror_drag::View>,
}

impl cxx_qt::Initialize for qobject::MirrorDrag {
    fn initialize(mut self: Pin<&mut Self>) {
        let _step = crate::open_steps::step("MirrorDrag");
        self.as_mut().set_photos(QString::from("[]"));
        self.as_mut().set_files(QString::from("[]"));
        self.as_mut().set_shared(QString::from("[]"));
        self.as_mut().set_thumbs(QString::from("{}"));
        self.as_mut().set_states(QString::from("{}"));
        self.as_mut().set_arrivals(QString::from("{}"));
        // At most one refresh queued at a time, as `super::subscribe` does.
        let qt = self.qt_thread();
        let scheduled = Arc::new(AtomicBool::new(false));
        mirror_drag::set_notifier(move || {
            if scheduled.swap(true, Ordering::AcqRel) {
                return;
            }
            let scheduled = scheduled.clone();
            let _ = qt.queue(move |object| {
                scheduled.store(false, Ordering::Release);
                object.update_view();
            });
        });
        self.update_view();
    }
}

impl qobject::MirrorDrag {
    fn update_view(mut self: Pin<&mut Self>) {
        let view = mirror_drag::view();
        if self.rust().last.as_ref() == Some(&view) {
            return;
        }
        let last = self.as_mut().rust_mut().last.take();
        let differs =
            |f: fn(&mirror_drag::View) -> &serde_json::Value| last.as_ref().is_none_or(|l| f(l) != f(&view));
        self.as_mut().set_window_key(QString::from(&view.window));
        self.as_mut().set_photos_status(QString::from(view.photos_status.as_str()));
        self.as_mut().set_files_status(QString::from(view.files_status.as_str()));
        // Lists change rarely; a new one makes QML lay the tray out again.
        if differs(|v| &v.photos) {
            self.as_mut().set_photos(QString::from(&view.photos.to_string()));
        }
        if differs(|v| &v.files) {
            self.as_mut().set_files(QString::from(&view.files.to_string()));
        }
        if differs(|v| &v.shared) {
            self.as_mut().set_shared(QString::from(&view.shared.to_string()));
        }
        if differs(|v| &v.thumbs) {
            self.as_mut().set_thumbs(QString::from(&view.thumbs.to_string()));
        }
        if differs(|v| &v.states) {
            self.as_mut().set_states(QString::from(&view.states.to_string()));
        }
        if differs(|v| &v.arrivals) {
            self.as_mut().set_arrivals(QString::from(&view.arrivals.to_string()));
        }
        self.as_mut().set_problem(QString::from(&view.problem));
        self.as_mut().rust_mut().last = Some(view);
    }

    pub fn open(&self, key: &QString) {
        mirror_drag::open(&String::from(key));
    }

    pub fn close(&self, key: &QString) {
        mirror_drag::close(&String::from(key));
    }

    pub fn reload(&self) {
        mirror_drag::load();
    }

    pub fn prepare(&self, key: &QString) {
        mirror_drag::prepare(&String::from(key), false);
    }

    pub fn prefetch(&self, key: &QString) {
        mirror_drag::prepare(&String::from(key), true);
    }

    pub fn cancel(&self, key: &QString) {
        mirror_drag::cancel_item(&String::from(key));
    }

    pub fn start_drag(&self, key: &QString) -> bool {
        let Some(path) = mirror_drag::drag_path(&String::from(key)) else { return false };
        // The drag runs its own event loop until the drop: the tray's
        // refreshes wait for it to end.
        mirror_drag::set_dragging(true);
        let dropped = crate::bridge::native::ffi::start_external_drag(&path.to_string_lossy(), "");
        mirror_drag::set_dragging(false);
        dropped
    }

    pub fn dismiss_arrival(&self, device: &QString) {
        if let Some(device) = super::parse_device(device) {
            mirror_drag::dismiss_arrival(device);
        }
    }
}
