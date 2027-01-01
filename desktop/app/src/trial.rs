// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! `--trial`: a version that isn't installed yet shows that it runs on this PC.
//!
//! The version that's installed starts it, in the user's own session and never as SYSTEM, on a
//! copy of the user's data (`updater/trial.rs`). It upgrades the copied database, loads Qt,
//! draws with this PC's graphics driver and builds the main window without showing it, then
//! says [`READY`]. It doesn't start the core, so there's no network, and it makes no tray icon
//! and changes nothing outside the folder it's given.

use std::{
    io::Write,
    path::Path,
    process::ExitCode,
    sync::atomic::{AtomicBool, Ordering},
};

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
use cxx_qt_lib::QGuiApplication;
use cxx_qt_lib::{QQmlApplicationEngine, QString};

use crate::{bridge::native::ffi, core_host, graphics, i18n, settings};

pub const ARG: &str = "--trial";
/// The line that says it runs. A later version is asked by an earlier one: never change it.
pub const READY: &str = "ready";

static RUNNING: AtomicBool = AtomicBool::new(false);

/// Whether this is only a trial, which leaves no trace in the system.
pub fn running() -> bool {
    RUNNING.load(Ordering::Relaxed)
}

/// Says where the trial is, one line each: the last one before it ends is where it failed.
fn say(step: &str) {
    println!("{step}");
    let _ = std::io::stdout().flush();
}

/// Runs the trial on the copied data in `data_dir`.
pub fn run(data_dir: &Path) -> ExitCode {
    RUNNING.store(true, Ordering::Relaxed);
    say("database");
    if let Err(e) = nectarlink_core::upgrade_copy(data_dir) {
        tracing::error!(error = %e, "the trial can't use the database");
        return ExitCode::FAILURE;
    }
    say("interface");
    if let Err(e) = core_host::start_without_core(data_dir.to_path_buf(), "trial".into()) {
        tracing::error!(error = %e, "the trial can't start");
        return ExitCode::FAILURE;
    }
    let settings = settings::saved(data_dir);
    ffi::prepare_qt_without_log();
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    let mut app = ffi::create_qt_app();
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    let mut app = QGuiApplication::new();
    let Some(mut qt) = app.as_mut() else { return ExitCode::FAILURE };
    qt.as_mut().set_application_name(&QString::from("Nectarlink"));
    let language = i18n::install(&settings.language, &settings.layout_direction);
    i18n::apply_text_rendering(&settings.text_rendering, &language, settings.theme.name());
    ffi::load_bundled_fonts();
    say("graphics");
    graphics::choose_drawing(false);
    // Drawn by the processor, as the user asked for, there's no driver to try. Elsewhere than on
    // Windows there may be no screen to draw for, and nothing swaps versions by itself.
    if cfg!(windows) && graphics::drawing() == graphics::Drawing::Card && !ffi::graphics_work() {
        tracing::error!("the trial can't draw with this PC's graphics");
        return ExitCode::FAILURE;
    }
    say("window");
    let mut engine = QQmlApplicationEngine::new();
    let loaded = engine.as_mut().is_some_and(|mut engine| {
        ffi::register_qml_app_engine(engine.as_mut());
        ffi::loads_hidden(engine, "qrc:/qt/qml/app/nectarlink/qml/MainWindow.qml")
    });
    if !loaded {
        tracing::error!("the trial can't build the main window");
        return ExitCode::FAILURE;
    }
    say(READY);
    drop(engine);
    drop(app);
    ExitCode::SUCCESS
}
