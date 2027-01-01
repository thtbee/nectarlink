// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! `Setup`: QML singleton behind the installer's and uninstaller's window
//! (`qml/setup/SetupWindow.qml`; see `crate::setup`).

use std::{
    path::PathBuf,
    pin::Pin,
    sync::{Mutex, OnceLock},
};

use cxx_qt::Threading;
use cxx_qt_lib::QString;

use crate::i18n::tr;
use crate::setup::{self, Event, Kind, Mode, Outcome, Who};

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
        /// "install" or "remove".
        #[qproperty(QString, mode)]
        /// "welcome", "working", "done" or "failed".
        #[qproperty(QString, phase)]
        /// For installs: "fresh", "update", "reinstall", "older" or "move" (from the other kind of
        /// install, see `onlyMe`).
        #[qproperty(QString, kind)]
        #[qproperty(QString, version)]
        #[qproperty(QString, installed_version, cxx_name = "installedVersion")]
        #[qproperty(bool, dark)]
        #[qproperty(bool, reduce_motion, cxx_name = "reduceMotion")]
        #[qproperty(f64, progress)]
        #[qproperty(QString, step)]
        #[qproperty(QString, message)]
        #[qproperty(QString, icon_url, cxx_name = "iconUrl")]
        #[qproperty(QString, qr_url, cxx_name = "qrUrl")]
        /// Windows: whether setup adds a desktop shortcut.
        #[qproperty(bool, desktop_shortcut, cxx_name = "desktopShortcut")]
        /// Windows: it installs for this account only, without an administrator (#901).
        #[qproperty(bool, only_me, cxx_name = "onlyMe")]
        /// Whether that can be chosen.
        #[qproperty(bool, can_choose_who, cxx_name = "canChooseWho")]
        /// Uninstalls: this account has another copy, which goes on using its data.
        #[qproperty(bool, other_copy_stays, cxx_name = "otherCopyStays")]
        /// Windows, first installs: whether the user can pick the folder.
        #[qproperty(bool, can_choose_dir, cxx_name = "canChooseDir")]
        /// Where the app goes.
        #[qproperty(QString, install_dir, cxx_name = "installDir")]
        /// About the folder picked: that updates will ask, or why it can't be used.
        #[qproperty(QString, dir_note, cxx_name = "dirNote")]
        /// Whether `dir_note` says the folder can't be used.
        #[qproperty(bool, dir_refused, cxx_name = "dirRefused")]
        /// Uninstalls: where the received files stay.
        #[qproperty(QString, received_folder, cxx_name = "receivedFolder")]
        /// Uninstalls: whether a backup of texts and calls goes too.
        #[qproperty(bool, has_texts_backup, cxx_name = "hasTextsBackup")]
        type Setup = super::SetupRust;
    }

    impl cxx_qt::Threading for Setup {}
    impl cxx_qt::Initialize for Setup {}

    unsafe extern "RustQt" {
        /// Install, or remove, depending on the mode.
        #[qinvokable]
        fn start(self: Pin<&mut Setup>);
        /// Installs for this account only (`only_me`), or for everyone on this PC.
        #[qinvokable]
        #[cxx_name = "chooseWho"]
        fn choose_who(self: Pin<&mut Setup>, only_me: bool);
        /// Checks a folder the user picked (a `file:` URL) and uses it if it's fine.
        #[qinvokable]
        #[cxx_name = "chooseDir"]
        fn choose_dir(self: Pin<&mut Setup>, url: &QString);
        #[qinvokable]
        #[cxx_name = "openApp"]
        fn open_app(self: &Setup);
        #[qinvokable]
        #[cxx_name = "openAndroidPage"]
        fn open_android_page(self: &Setup);
        /// Called when the window closes for good.
        #[qinvokable]
        fn finish(self: &Setup);
    }
}

#[derive(Default)]
pub struct SetupRust {
    mode: QString,
    phase: QString,
    kind: QString,
    version: QString,
    installed_version: QString,
    dark: bool,
    reduce_motion: bool,
    progress: f64,
    step: QString,
    message: QString,
    icon_url: QString,
    qr_url: QString,
    desktop_shortcut: bool,
    only_me: bool,
    can_choose_who: bool,
    other_copy_stays: bool,
    can_choose_dir: bool,
    install_dir: QString,
    dir_note: QString,
    dir_refused: bool,
    received_folder: QString,
    has_texts_backup: bool,
}

static MODE: OnceLock<Mode> = OnceLock::new();
/// Where the app ended up, for Open NectarLink.
static INSTALLED_DIR: Mutex<Option<PathBuf>> = Mutex::new(None);
/// The folder the user picked, when not Program Files.
static PLACEMENT: Mutex<Option<setup::Placement>> = Mutex::new(None);

/// Why the uninstall window runs from the installed folder, which it couldn't leave.
static NOT_HANDED_OVER: OnceLock<std::io::Error> = OnceLock::new();

/// The uninstall window opens with why it can't go on, before QML loads.
pub fn not_handed_over(error: std::io::Error) {
    let _ = NOT_HANDED_OVER.set(error);
}

/// Sets what the window is for, before QML loads.
pub fn set_mode(mode: Mode) {
    let _ = MODE.set(mode);
}

fn mode() -> Option<&'static Mode> {
    MODE.get()
}

impl cxx_qt::Initialize for qobject::Setup {
    fn initialize(mut self: Pin<&mut Self>) {
        let _step = crate::open_steps::step("Setup");
        let this_version = env!("CARGO_PKG_VERSION");
        self.as_mut().set_version(QString::from(this_version));
        self.as_mut().set_dark(crate::platform::system_dark());
        self.as_mut().set_reduce_motion(crate::platform::reduce_motion());
        self.as_mut().set_phase(QString::from("welcome"));
        self.as_mut().set_icon_url(QString::from(&setup::icon_url(192)));
        self.as_mut().set_qr_url(QString::from(&setup::android_qr([0x2C, 0x16, 0x00], [0xFF; 3])));
        match mode() {
            Some(Mode::Remove { installed }) => {
                *INSTALLED_DIR.lock().unwrap_or_else(|e| e.into_inner()) = Some(installed.clone());
                self.as_mut().set_received_folder(QString::from(&setup::received_folder_label()));
                self.as_mut().set_has_texts_backup(setup::has_texts_backup());
                self.as_mut().set_other_copy_stays(setup::other_copy_stays(installed));
                self.as_mut().set_mode(QString::from("remove"));
                if let Some(error) = NOT_HANDED_OVER.get() {
                    self.as_mut().set_message(QString::from(&setup::why_not_handed_over(error)));
                    self.as_mut().set_phase(QString::from("failed"));
                }
            }
            mode => {
                let (everyones, mine) = (setup::installed(), setup::installed_for_me());
                let asked = matches!(mode, Some(Mode::Install { everyone: true, .. }));
                self.as_mut().set_can_choose_who(setup::can_choose_who());
                let first = setup::first_choice(everyones.is_some(), mine.is_some(), asked);
                self.as_mut().show_choice(first);
                // A first install adds it; otherwise it stays as the user left it.
                let fresh = everyones.is_none() && mine.is_none();
                self.as_mut().set_desktop_shortcut(fresh || setup::has_desktop_shortcut());
                self.as_mut().set_mode(QString::from("install"));
            }
        }
        // Debug builds only: open on a given screen, to check how it looks.
        if cfg!(debug_assertions)
            && let Ok(phase) = std::env::var("NECTARLINK_SETUP_PREVIEW")
        {
            if let Ok(theme) = std::env::var("NECTARLINK_SETUP_THEME") {
                self.as_mut().set_dark(theme == "dark");
            }
            if let Ok(who) = std::env::var("NECTARLINK_SETUP_WHO") {
                self.as_mut().set_can_choose_who(true);
                self.as_mut().set_only_me(who == "me");
            }
            if let Ok(kind) = std::env::var("NECTARLINK_SETUP_KIND") {
                self.as_mut().set_can_choose_dir(cfg!(windows) && kind == "fresh");
                self.as_mut().set_kind(QString::from(&kind));
                self.as_mut().set_installed_version(QString::from("0.1.0"));
            }
            if phase == "working" {
                self.as_mut().set_step(QString::from(&setup::Step::Files.label()));
                self.as_mut().set_progress(0.45);
            }
            if phase == "failed" {
                self.as_mut().set_message(QString::from(&tr!("Setup", "Not enough space on the disk.")));
            }
            if phase == "declined" {
                self.as_mut().set_message(QString::from(&tr!(
                    "Setup",
                    "Setup needs your permission to install. Nothing was changed."
                )));
                self.as_mut().set_phase(QString::from("welcome"));
            } else {
                self.as_mut().set_phase(QString::from(&phase));
            }
        }
    }
}

impl qobject::Setup {
    /// What the window says about installing for `who`.
    fn show_choice(mut self: Pin<&mut Self>, who: Who) {
        let (everyones, mine) = (setup::installed(), setup::installed_for_me());
        let version = |copy: &Option<setup::Installed>| copy.as_ref().map(|copy| copy.version.clone());
        let (everyones_version, mines_version) = (version(&everyones), version(&mine));
        let (kind, about) = setup::kind_for(
            who,
            everyones_version.as_deref(),
            mines_version.as_deref(),
            matches!(mode(), Some(Mode::Install { everyone: true, .. })),
            env!("CARGO_PKG_VERSION"),
        );
        self.as_mut().set_only_me(who == Who::OnlyMe);
        self.as_mut().set_installed_version(QString::from(about.unwrap_or_default()));
        self.as_mut().set_kind(QString::from(match kind {
            Kind::Fresh => "fresh",
            Kind::Update => "update",
            Kind::Reinstall => "reinstall",
            Kind::Older => "older",
            Kind::Move => "move",
        }));
        self.as_mut().set_message(QString::default());
        // An installed copy is updated where it is, and one's own is always in the same folder.
        #[cfg(windows)]
        {
            use crate::platform::install_dir::{default_dir, own_dir};
            let dir = match who {
                Who::Everyone => everyones.as_ref().map_or_else(default_dir, |copy| copy.dir.clone()),
                Who::OnlyMe => own_dir().unwrap_or_default(),
            };
            self.as_mut().set_install_dir(QString::from(&dir.display().to_string()));
            self.as_mut().set_can_choose_dir(who == Who::Everyone && everyones.is_none());
            self.as_mut().set_dir_note(QString::default());
            self.as_mut().set_dir_refused(false);
            *PLACEMENT.lock().unwrap_or_else(|e| e.into_inner()) = None;
        }
    }

    pub fn choose_who(self: Pin<&mut Self>, only_me: bool) {
        if !*self.can_choose_who() || self.phase().to_string() == "working" || *self.only_me() == only_me {
            return;
        }
        self.show_choice(if only_me { Who::OnlyMe } else { Who::Everyone });
    }

    pub fn start(mut self: Pin<&mut Self>) {
        if self.phase().to_string() == "working" {
            return;
        }
        let Some(mode) = mode().cloned() else { return };
        self.as_mut().set_phase(QString::from("working"));
        self.as_mut().set_message(QString::default());
        self.as_mut().set_progress(0.02);
        let removing = matches!(mode, Mode::Remove { .. });
        let desktop_shortcut = *self.desktop_shortcut();
        let who = if *self.only_me() { Who::OnlyMe } else { Who::Everyone };
        let placement = PLACEMENT.lock().unwrap_or_else(|e| e.into_inner()).clone();
        // A copy of one's own is installed without asking anybody.
        let asks = match &mode {
            Mode::Install { .. } => who == Who::Everyone,
            Mode::Remove { installed } => !setup::is_mine(installed),
        };
        self.as_mut().set_step(QString::from(&if asks {
            tr!("Setup", "Waiting for permission")
        } else {
            setup::Step::Closing.label()
        }));
        let qt = self.qt_thread();
        let spawned = std::thread::Builder::new().name("setup".into()).spawn(move || {
            let report = |event: Event| {
                if let Event::Step(step) = event {
                    let _ = qt.queue(move |mut o| {
                        o.as_mut().set_step(QString::from(&step.label()));
                        let p = step.progress().max(*o.progress());
                        o.as_mut().set_progress(p);
                    });
                }
            };
            let outcome = match &mode {
                Mode::Install { installer, everyone } => setup::install_for(
                    who,
                    *everyone,
                    installer,
                    desktop_shortcut,
                    placement.as_ref(),
                    report,
                ),
                // From the installed folder only when that couldn't be left at the start.
                Mode::Remove { installed } => match setup::hand_over_removal(installed) {
                    Ok(true) => std::process::exit(0),
                    Ok(false) => setup::remove(installed, report),
                    Err(e) => Outcome::Failed(setup::why_not_handed_over(&e)),
                },
            };
            if outcome == Outcome::Done && !removing {
                let copy = match who {
                    Who::Everyone => setup::installed(),
                    Who::OnlyMe => setup::installed_for_me(),
                };
                *INSTALLED_DIR.lock().unwrap_or_else(|e| e.into_inner()) = copy.map(|copy| copy.dir);
            }
            let _ = qt.queue(move |mut o| match outcome {
                Outcome::Done => {
                    o.as_mut().set_progress(1.0);
                    o.as_mut().set_phase(QString::from("done"));
                }
                Outcome::Declined => {
                    o.as_mut().set_phase(QString::from("welcome"));
                    o.as_mut().set_message(QString::from(&if removing {
                        tr!("Setup", "Uninstalling needs your permission. Nothing was changed.")
                    } else {
                        tr!("Setup", "Setup needs your permission to install. Nothing was changed.")
                    }));
                }
                Outcome::Failed(reason) => {
                    tracing::warn!(reason, "setup failed");
                    o.as_mut().set_phase(QString::from("failed"));
                    o.as_mut().set_message(QString::from(&reason));
                }
            });
        });
        if let Err(e) = spawned {
            tracing::warn!(error = %e, "can't start a thread for setup");
            self.as_mut().set_phase(QString::from("failed"));
            self.as_mut().set_message(QString::from(&tr!("Setup", "Couldn't start setup: %1", e)));
        }
    }

    pub fn choose_dir(mut self: Pin<&mut Self>, url: &QString) {
        if !*self.can_choose_dir() {
            return;
        }
        let Some(chosen) = cxx_qt_lib::QUrl::from(url).to_local_file().map(|p| String::from(&p)) else {
            return;
        };
        #[cfg(windows)]
        {
            use crate::platform::install_dir;
            let chosen = PathBuf::from(chosen.replace('/', "\\"));
            let default = install_dir::default_dir();
            // Program Files: back to the installer's own default.
            let result = if install_dir::target_dir(&chosen).as_os_str().eq_ignore_ascii_case(&default) {
                Ok(None)
            } else {
                install_dir::check(&chosen).map(Some)
            };
            match result {
                Ok(placement) => {
                    let dir = placement.as_ref().map_or(&default, |p| &p.dir);
                    self.as_mut().set_install_dir(QString::from(&dir.display().to_string()));
                    self.as_mut().set_dir_refused(false);
                    self.as_mut().set_dir_note(if placement.as_ref().is_none_or(|p| p.admin_only) {
                        QString::default()
                    } else {
                        QString::from(&crate::i18n::tr!(
                            "Setup",
                            "Updates here will ask for your permission each time."
                        ))
                    });
                    *PLACEMENT.lock().unwrap_or_else(|e| e.into_inner()) = placement;
                }
                Err(reason) => {
                    self.as_mut().set_dir_refused(true);
                    self.as_mut().set_dir_note(QString::from(&reason));
                }
            }
        }
        #[cfg(not(windows))]
        let _ = (self.as_mut(), chosen);
    }

    pub fn open_app(&self) {
        let dir = INSTALLED_DIR.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if let Some(dir) = dir
            && let Err(e) = setup::open_app(&dir)
        {
            tracing::warn!(error = %e, "can't open NectarLink");
        }
    }

    pub fn open_android_page(&self) {
        let _ = crate::platform::shell::open_url(setup::ANDROID_URL);
    }

    pub fn finish(&self) {
        if matches!(mode(), Some(Mode::Remove { .. })) {
            setup::delete_own_copy_later();
        }
    }
}
