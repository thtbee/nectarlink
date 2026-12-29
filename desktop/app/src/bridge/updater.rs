// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! `Updater`: this copy's updates for QML (whether it updates itself, the
//! version on offer, checking and installing) and What's new (#461).
//!
//! QML makes it the first time a page reads it, which may be long after an
//! update started from its notification: the install's state lives here, in
//! Rust, and the object shows it once it's there.

use std::{
    pin::Pin,
    sync::{
        Mutex, MutexGuard, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
};

use cxx_qt::{CxxQtThread, Threading};
use cxx_qt_lib::QString;

use super::app::emit_toast;
use crate::{core_host, i18n::tr, state::Changes};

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
        /// Updated since What's new was last closed: it opens by itself (#461).
        #[qproperty(bool, whats_new_pending, cxx_name = "whatsNewPending")]
        /// This copy updates itself (it's installed).
        #[qproperty(bool, can_update)]
        #[qproperty(bool, can_install_unattended)]
        /// Another account on this PC keeps updates from installing by themselves.
        #[qproperty(bool, off_for_another_account)]
        /// A newer version that's available ("" when none).
        #[qproperty(QString, update_version)]
        /// Checking for or installing an update.
        #[qproperty(bool, update_busy)]
        /// How far the update's download is, 0 to 1 (-1: not downloading,
        /// or the size isn't known yet).
        #[qproperty(f64, update_progress)]
        /// What the update is doing, for Settings ("" when idle).
        #[qproperty(QString, update_status)]
        /// When the update feed last answered, Unix seconds (0: not yet).
        #[qproperty(f64, update_checked_at)]
        /// How the last update went, as JSON: `{ version, at, why, byHand }`,
        /// `why` empty when it worked, `byHand` when setup may still do it
        /// ("" when there was none).
        #[qproperty(QString, last_update)]
        /// The version before, while it's kept ("" when none is).
        #[qproperty(QString, go_back_to)]
        /// Until when it's kept, Unix seconds.
        #[qproperty(f64, go_back_until)]
        type Updater = super::UpdaterRust;

        /// Checks for an update now and says what it found.
        #[qinvokable]
        fn check_for_updates(self: Pin<&mut Updater>);
        /// Downloads and installs the update found.
        #[qinvokable]
        fn install_update(self: Pin<&mut Updater>);
        /// Asks the version before what it could do with the data, for
        /// `goBackAsked`.
        #[qinvokable]
        fn ask_about_going_back(self: Pin<&mut Updater>);
        /// What going back would keep: "everything", "copy" (this PC's data
        /// from before the update) or "nothing" (it can't).
        #[qsignal]
        fn go_back_asked(self: Pin<&mut Updater>, keeps: QString);
        /// Goes back to the version before. NectarLink reopens by itself.
        #[qinvokable]
        fn go_back(self: Pin<&mut Updater>);
        /// This build's release notes and the ones before, as JSON (#461), in
        /// Chinese where they're translated and the app is in it (#1164).
        #[qinvokable]
        #[cxx_name = "whatsNew"]
        fn whats_new(self: &Updater) -> QString;
        /// What's new was closed: all of this build's notes are seen.
        #[qinvokable]
        #[cxx_name = "markWhatsNewSeen"]
        fn mark_whats_new_seen(self: Pin<&mut Updater>);
        /// Opens What's new.
        #[qinvokable]
        #[cxx_name = "openWhatsNew"]
        fn open_whats_new(self: Pin<&mut Updater>);

        /// Show What's new.
        #[qsignal]
        #[cxx_name = "whatsNewRequested"]
        fn whats_new_requested(self: Pin<&mut Updater>);
    }

    impl cxx_qt::Threading for Updater {}
    impl cxx_qt::Initialize for Updater {}
}

#[derive(Default)]
pub struct UpdaterRust {
    whats_new_pending: bool,
    can_update: bool,
    can_install_unattended: bool,
    off_for_another_account: bool,
    update_version: QString,
    update_busy: bool,
    update_progress: f64,
    update_status: QString,
    update_checked_at: f64,
    last_update: QString,
    go_back_to: QString,
    go_back_until: f64,
}

/// The Updater's thread handle while QML has one.
static UPDATER: OnceLock<Mutex<Option<CxxQtThread<qobject::Updater>>>> = OnceLock::new();
/// Checking for or installing an update, whether or not QML has the Updater.
static BUSY: AtomicBool = AtomicBool::new(false);
/// The install that's running: how far its download is (as
/// `update_progress`) and what it's doing (as `update_status`).
static INSTALLING: Mutex<Option<(f64, String)>> = Mutex::new(None);
/// The install that's running started by itself. Until the user asks for it too, it isn't in
/// [`INSTALLING`] and nothing shows it.
static BY_ITSELF: Mutex<bool> = Mutex::new(false);

fn updater() -> Option<CxxQtThread<qobject::Updater>> {
    UPDATER.get()?.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

fn installing() -> MutexGuard<'static, Option<(f64, String)>> {
    INSTALLING.lock().unwrap_or_else(|e| e.into_inner())
}

fn by_itself() -> MutexGuard<'static, bool> {
    BY_ITSELF.lock().unwrap_or_else(|e| e.into_inner())
}

/// Runs `f` on the Updater, on the Qt thread, if QML has one.
fn with_updater(f: impl FnOnce(Pin<&mut qobject::Updater>) + Send + 'static) {
    if let Some(qt) = updater() {
        let _ = qt.queue(f);
    }
}

/// Whether an update is being checked for or installed now (any thread).
pub(crate) fn busy() -> bool {
    BUSY.load(Ordering::Acquire)
}

/// Downloads and starts the update (from the app or its notification),
/// showing how far the download is. The app quits for the installer only
/// once the download is checked; until then it keeps working.
/// One that installs by itself already goes on for the user.
pub fn install_update_in_background() {
    {
        // Held: it doesn't end in between.
        let by_itself = by_itself();
        if BUSY.swap(true, Ordering::AcqRel) {
            if *by_itself && installing().is_none() {
                show_install(-1.0, tr!("App", "Installing. NectarLink reopens by itself."));
            }
            return;
        }
    }
    show_install(-1.0, tr!("App", "Downloading the update…"));
    let spawned = nectarlink_core::threads::spawn("update-install", move || {
        // A panic would leave the update busy until a restart: it's a failure.
        let result = std::panic::catch_unwind(move || {
            crate::updater::install(move |done, total| {
                let fraction = if total > 0 { (done as f64 / total as f64).clamp(0.0, 1.0) } else { -1.0 };
                let text = if total > 0 {
                    tr!("App", "Downloading the update · %1 of %2", megabytes(done), megabytes(total))
                } else {
                    tr!("App", "Downloading the update…")
                };
                show_install(fraction, text);
            })
        })
        .unwrap_or_else(|_| Err(tr!("App", "The update couldn't be installed. Try again.")));
        match result {
            Ok(()) => show_install(-1.0, tr!("App", "Installing. NectarLink reopens by itself.")),
            Err(message) => {
                install_failed();
                emit_toast(message);
            }
        }
    });
    if spawned.is_none() {
        install_failed();
        emit_toast(tr!("App", "The update couldn't be installed. Try again."));
    }
}

/// An update starts to install by itself. False when something else is at work.
pub(crate) fn begin_by_itself() -> bool {
    let mut by_itself = by_itself();
    if BUSY.swap(true, Ordering::AcqRel) {
        return false;
    }
    *by_itself = true;
    true
}

/// That update stopped. Whether the user asked for it meanwhile.
pub(crate) fn end_by_itself() -> bool {
    let mut by_itself = by_itself();
    *by_itself = false;
    let asked = installing().is_some();
    install_failed();
    asked
}

/// The install's progress (-1: not known) and what it's doing, for the
/// Updater now and for one QML makes later.
fn show_install(progress: f64, status: String) {
    *installing() = Some((progress, status.clone()));
    with_updater(move |mut object| {
        object.as_mut().set_update_busy(true);
        object.as_mut().set_update_progress(progress);
        object.as_mut().set_update_status(QString::from(&status));
    });
}

/// The new version is unpacked, and tried before it's installed. Only shown when the user asked
/// for the update.
#[cfg(windows)]
pub(crate) fn trying() {
    if installing().is_some() {
        show_install(-1.0, tr!("App", "Trying the new version…"));
    }
}

/// Whether the user asked for the update that's being installed, and so gets the window back.
#[cfg(any(windows, test))]
pub(crate) fn asked_for() -> bool {
    installing().is_some()
}

/// The installer that was started stopped, and this copy goes on. `why`: for the user.
#[cfg(windows)]
pub(crate) fn installer_stopped(why: String) {
    install_failed();
    emit_toast(why);
}

/// The install stopped, or didn't start the installer.
fn install_failed() {
    *installing() = None;
    BUSY.store(false, Ordering::Release);
    with_updater(|mut object| {
        object.as_mut().set_update_busy(false);
        object.as_mut().set_update_progress(-1.0);
        object.as_mut().set_update_status(QString::default());
    });
}

/// `12.3 MB`, for download progress.
fn megabytes(bytes: u64) -> String {
    crate::i18n::size(&format!("{:.1}", bytes as f64 / 1_000_000.0), "MB")
}

/// Finds out whether this copy updates itself (on Linux, by asking the package
/// managers), away from the GUI thread, and tells Settings.
fn spawn_update_support_refresh(qt: CxxQtThread<qobject::Updater>) {
    core_host::host().runtime.spawn_blocking(move || {
        let can_update = crate::updater::can_update();
        let note = crate::updater::external_update_note();
        let _ = qt.queue(move |mut object| {
            if *object.can_update() != can_update {
                object.as_mut().set_can_update(can_update);
            }
            if let Some(note) = note {
                object.as_mut().set_update_status(QString::from(&note));
            }
        });
    });
}

impl cxx_qt::Initialize for qobject::Updater {
    fn initialize(mut self: Pin<&mut Self>) {
        self.as_mut().set_whats_new_pending(nectarlink_core::whats_new::pending(&core_host::host().data_dir));
        // On Linux, whether this copy updates itself takes a package manager
        // query: until it's answered, off this thread, it's taken to update.
        let can_update = crate::updater::can_update_known();
        self.as_mut().set_can_update(can_update.unwrap_or(true));
        self.as_mut().set_can_install_unattended(crate::updater::can_install_unattended());
        if can_update.is_some() {
            if let Some(note) = crate::updater::external_update_note() {
                self.as_mut().set_update_status(QString::from(&note));
            }
        } else {
            spawn_update_support_refresh(self.qt_thread());
        }
        self.as_mut().refresh_update();
        let qt = self.qt_thread();
        super::attach(&UPDATER, qt.clone(), || {
            // An install started from its notification before QML asked for
            // the Updater shows where it is; otherwise nothing is downloading
            // (0 would show an empty bar).
            // One that installs by itself isn't shown: Update can still be
            // clicked, and goes on with it. Each lock is let go before the next.
            let shown = installing().is_some();
            let unseen = *by_itself();
            self.as_mut().set_update_busy(shown || (busy() && !unseen));
            let install = installing().clone();
            match install {
                Some((progress, status)) => {
                    self.as_mut().set_update_progress(progress);
                    self.as_mut().set_update_status(QString::from(&status));
                }
                None => self.as_mut().set_update_progress(-1.0),
            }
        });
        super::subscribe(qt, Changes::UPDATE, Self::refresh_update);
    }
}

impl Drop for UpdaterRust {
    fn drop(&mut self) {
        if let Some(cell) = UPDATER.get() {
            *cell.lock().unwrap_or_else(|e| e.into_inner()) = None;
        }
    }
}

impl qobject::Updater {
    /// The update on offer and when the feed last answered.
    fn refresh_update(mut self: Pin<&mut Self>) {
        // Its name for people: "0.1.5", or "Nightly 7 (Amber Clover)".
        let version = crate::updater::available().map(|u| crate::updater::title(&u)).unwrap_or_default();
        self.as_mut().set_update_version(QString::from(&version));
        self.as_mut().set_update_checked_at(crate::updater::last_checked() as f64);
        let off = crate::updater::off_for_another_account();
        self.as_mut().set_off_for_another_account(off);
        let (version, until) = crate::updater::kept_version().unwrap_or_default();
        self.as_mut().set_go_back_to(QString::from(&version));
        self.as_mut().set_go_back_until(until as f64);
        self.as_mut().set_last_update(QString::from(&crate::updater::last_update_json()));
    }

    pub fn check_for_updates(mut self: Pin<&mut Self>) {
        if BUSY.swap(true, Ordering::AcqRel) {
            return;
        }
        self.as_mut().set_update_busy(true);
        let qt = self.qt_thread();
        let spawned = nectarlink_core::threads::spawn("update-check", move || {
            let message = std::panic::catch_unwind(|| crate::updater::check_now(true))
                .unwrap_or_else(|_| Some(tr!("App", "Couldn't check for updates. Try again.")));
            BUSY.store(false, Ordering::Release);
            let _ = qt.queue(move |mut object| {
                object.as_mut().set_update_busy(false);
                if let Some(message) = message {
                    emit_toast(message);
                }
            });
        });
        if spawned.is_none() {
            BUSY.store(false, Ordering::Release);
            self.as_mut().set_update_busy(false);
            emit_toast(tr!("App", "Couldn't check for updates. Try again."));
        }
    }

    pub fn install_update(self: Pin<&mut Self>) {
        install_update_in_background();
    }

    pub fn ask_about_going_back(self: Pin<&mut Self>) {
        let qt = self.qt_thread();
        nectarlink_core::threads::spawn("go-back-ask", move || {
            let keeps = crate::updater::what_going_back_keeps().as_str();
            let _ = qt.queue(move |object| object.go_back_asked(QString::from(keeps)));
        });
    }

    pub fn go_back(self: Pin<&mut Self>) {
        if BUSY.swap(true, Ordering::AcqRel) {
            // Nothing shows that one.
            if *by_itself() {
                emit_toast(crate::updater::couldnt_go_back());
            }
            return;
        }
        show_install(-1.0, tr!("App", "Going back. NectarLink reopens by itself."));
        let spawned = nectarlink_core::threads::spawn("go-back", || {
            if let Err(message) = crate::updater::go_back() {
                install_failed();
                emit_toast(message);
            }
        });
        if spawned.is_none() {
            install_failed();
        }
    }

    pub fn whats_new(&self) -> QString {
        let dir = &core_host::host().data_dir;
        let language = crate::i18n::effective(&crate::settings::saved(dir).language);
        QString::from(&nectarlink_core::whats_new::json(dir, &language))
    }

    pub fn open_whats_new(self: Pin<&mut Self>) {
        self.whats_new_requested();
    }

    pub fn mark_whats_new_seen(mut self: Pin<&mut Self>) {
        nectarlink_core::whats_new::mark_seen(&core_host::host().data_dir);
        self.as_mut().set_whats_new_pending(false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_install_the_user_asked_for_is_known_until_it_stops() {
        // One test: there's one install at a time.
        assert!(!asked_for());
        show_install(-1.0, String::new());
        assert!(asked_for());
        install_failed();
        assert!(!asked_for());

        assert!(begin_by_itself());
        assert!(busy() && !asked_for());
        assert!(!begin_by_itself(), "one at a time");
        // A click goes on with it, instead of starting another.
        install_update_in_background();
        assert!(asked_for());
        assert!(end_by_itself(), "the click isn't lost");
        assert!(!busy() && !asked_for());
        assert!(begin_by_itself());
        assert!(!end_by_itself(), "nobody asked");
    }
}
