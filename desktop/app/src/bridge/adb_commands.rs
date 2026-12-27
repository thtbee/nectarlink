// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! `AdbCommands`: QML singleton for the adb page and its switch in Settings
//! (crate::adb_commands): whether adb reaches the phone, the command that runs, and the
//! saved ones. The page reads the output itself, a few times a second while something runs.

use std::pin::Pin;

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use nectarlink_core::DeviceId;
use serde_json::{Value, json};

use crate::{
    adb_commands::{self, Last},
    core_host,
    i18n::tr,
    settings,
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
        /// Whether adb commands are on: `turn` changes it.
        #[qproperty(bool, enabled)]
        /// What the page shows of its phone, as JSON (see `state_json`).
        #[qproperty(QString, state)]
        /// The saved commands, as JSON: `[{ "id", "name", "command" }]`.
        #[qproperty(QString, saved)]
        /// The commands run on the page since the app started, the oldest first, as JSON.
        #[qproperty(QString, history)]
        type AdbCommands = super::AdbCommandsRust;
    }

    impl cxx_qt::Threading for AdbCommands {}
    impl cxx_qt::Initialize for AdbCommands {}

    unsafe extern "RustQt" {
        /// Turns adb commands on or off, and saves that.
        #[qinvokable]
        fn turn(self: &AdbCommands, on: bool);
        /// The page is open for `phone`: it's looked for in adb until `leave`.
        #[qinvokable]
        fn watch(self: Pin<&mut AdbCommands>, phone: &QString);
        /// The page closed: what it started is stopped.
        #[qinvokable]
        fn leave(self: Pin<&mut AdbCommands>);
        /// Runs `line` on `phone`. Why it can't, or "".
        #[qinvokable]
        fn run(self: &AdbCommands, phone: &QString, line: &QString) -> QString;
        #[qinvokable]
        fn stop(self: &AdbCommands, phone: &QString);
        #[qinvokable]
        #[cxx_name = "clearOutput"]
        fn clear_output(self: &AdbCommands, phone: &QString);
        #[qinvokable]
        #[cxx_name = "copyOutput"]
        fn copy_output(self: &AdbCommands, phone: &QString);
        /// Saves `line` as `name`. Why it can't, or "".
        #[qinvokable]
        fn save(self: &AdbCommands, name: &QString, line: &QString) -> QString;
        /// Removes a saved command.
        #[qinvokable]
        fn remove(self: &AdbCommands, id: &QString);
        /// All that's kept of the output. `outputUpdate` goes on from here.
        #[qinvokable]
        #[cxx_name = "wholeOutput"]
        fn whole_output(self: &AdbCommands, phone: &QString) -> QString;
        /// What's new in the output, as JSON: `{ "drop": characters gone from its start,
        /// "add": text after its end, "cut": whether any is gone }`, or "" for nothing.
        #[qinvokable]
        #[cxx_name = "outputUpdate"]
        fn output_update(self: &AdbCommands, phone: &QString) -> QString;
        /// Where a file goes that's pulled without saying where.
        #[qinvokable]
        fn folder(self: &AdbCommands) -> QString;
    }
}

#[derive(Default)]
pub struct AdbCommandsRust {
    enabled: bool,
    state: QString,
    saved: QString,
    history: QString,
    /// The phone the open page is for.
    phone: Option<DeviceId>,
}

impl cxx_qt::Initialize for qobject::AdbCommands {
    fn initialize(mut self: Pin<&mut Self>) {
        super::subscribe(
            self.qt_thread(),
            Changes::ADB_COMMANDS | Changes::DEVICES | Changes::PREFS,
            Self::refresh,
        );
        self.as_mut().refresh();
    }
}

impl qobject::AdbCommands {
    fn refresh(mut self: Pin<&mut Self>) {
        let enabled = adb_commands::enabled();
        if *self.enabled() != enabled {
            self.as_mut().set_enabled(enabled);
        }
        let state =
            QString::from(&self.rust().phone.map(state_json).unwrap_or_else(|| json!({})).to_string());
        if *self.state() != state {
            self.as_mut().set_state(state);
        }
        let saved = serde_json::to_string(&settings::adb_saved_commands()).unwrap_or_else(|_| "[]".into());
        let saved = QString::from(&saved);
        if *self.saved() != saved {
            self.as_mut().set_saved(saved);
        }
        let history = QString::from(&Value::from(adb_commands::history()).to_string());
        if *self.history() != history {
            self.as_mut().set_history(history);
        }
    }

    pub fn turn(&self, on: bool) {
        adb_commands::set_enabled(on);
    }

    pub fn watch(mut self: Pin<&mut Self>, phone: &QString) {
        let phone = super::parse_device(phone).filter(is_phone);
        self.as_mut().rust_mut().phone = phone;
        adb_commands::watch(phone);
        self.refresh();
    }

    pub fn leave(mut self: Pin<&mut Self>) {
        self.as_mut().rust_mut().phone = None;
        adb_commands::leave();
    }

    pub fn run(&self, phone: &QString, line: &QString) -> QString {
        let Some(phone) = super::parse_device(phone).filter(is_phone) else {
            return QString::from(&tr!("AdbCommands", "adb commands are for Android phones."));
        };
        reason(adb_commands::run(phone, &String::from(line)))
    }

    pub fn stop(&self, phone: &QString) {
        if let Some(phone) = super::parse_device(phone) {
            adb_commands::stop(&phone);
        }
    }

    pub fn clear_output(&self, phone: &QString) {
        if let Some(phone) = super::parse_device(phone) {
            adb_commands::clear(&phone);
        }
    }

    pub fn copy_output(&self, phone: &QString) {
        let Some(phone) = super::parse_device(phone) else { return };
        let text = adb_commands::output_text(&phone);
        if text.is_empty() {
            return;
        }
        super::app::show_message(match crate::platform::clipboard::write(&text) {
            Ok(()) => tr!("App", "Copied to clipboard."),
            Err(_) => tr!("App", "Couldn't copy to the clipboard."),
        });
    }

    pub fn save(&self, name: &QString, line: &QString) -> QString {
        reason(adb_commands::save(&String::from(name), &String::from(line)))
    }

    pub fn remove(&self, id: &QString) {
        adb_commands::remove(&String::from(id));
    }

    pub fn whole_output(&self, phone: &QString) -> QString {
        let text = super::parse_device(phone).map(|phone| adb_commands::whole_output(&phone));
        QString::from(&text.unwrap_or_default())
    }

    pub fn output_update(&self, phone: &QString) -> QString {
        let update = super::parse_device(phone).map(|phone| adb_commands::output_update(&phone));
        match update {
            Some((update, cut)) if !update.is_empty() => {
                QString::from(&json!({ "drop": update.drop, "add": update.add, "cut": cut }).to_string())
            }
            _ => QString::default(),
        }
    }

    pub fn folder(&self) -> QString {
        QString::from(&adb_commands::folder().display().to_string())
    }
}

fn reason(result: Result<(), String>) -> QString {
    QString::from(&result.err().unwrap_or_default())
}

/// Whether `device` is paired and one adb can reach: not another PC, and not an iPhone.
fn is_phone(device: &DeviceId) -> bool {
    core_host::try_host().is_some_and(|host| {
        host.hub.read(|s| s.device(device).is_some_and(|d| !d.is_pc() && d.info.os != "ios"))
    })
}

/// `{ phone, status: { kind, text, action }, run, running, started, cut, ended: { kind, code, text } }`.
/// `run` is another number for each command; `ended.kind` is "", "exit", "stopped" or "failed"; a code of -1 is none.
fn state_json(phone: DeviceId) -> Value {
    let view = adb_commands::view(&phone);
    let status = adb_commands::status_of(phone);
    let ended = match view.last {
        Last::Nothing => json!({ "kind": "" }),
        Last::Exit(code) => json!({ "kind": "exit", "code": code.unwrap_or(-1) }),
        Last::Stopped => json!({ "kind": "stopped" }),
        Last::Failed(text) => json!({ "kind": "failed", "text": text }),
    };
    json!({
        "phone": phone.to_string(),
        "status": { "kind": status.kind, "text": status.text, "action": status.action },
        "run": view.number,
        "running": view.running,
        "started": view.started,
        "cut": view.cut,
        "ended": ended,
    })
}
