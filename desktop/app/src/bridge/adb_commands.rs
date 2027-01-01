// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! `AdbCommands`: QML singleton for the adb page and its switch in Settings
//! (crate::adb_commands): whether adb reaches the phone, the command that runs, and the
//! saved ones. The page reads the output itself, a few times a second while something runs.

use std::pin::Pin;

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::{QString, QUrl};
use nectarlink_core::DeviceId;
use nectarlink_desktop_logic::adb_command::Step;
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
        /// Whether a command runs on any phone, the page open or not.
        #[qproperty(bool, busy)]
        /// What the page shows of its phone, as JSON (see `state_json`).
        #[qproperty(QString, state)]
        /// The saved commands, as JSON: `[{ "id", "name", "command", "commands", "keys" }]`;
        /// only a list has `commands`, and its `command` is "", and only one with a shortcut `keys`.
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
        /// The page closed. What runs goes on.
        #[qinvokable]
        fn leave(self: Pin<&mut AdbCommands>);
        /// Runs `line` on `phone`. Why it can't, or "".
        #[qinvokable]
        fn run(self: &AdbCommands, phone: &QString, line: &QString) -> QString;
        #[qinvokable]
        fn stop(self: &AdbCommands, phone: &QString);
        /// Runs the saved command or list `id` on `phone`. Why it can't, or "".
        #[qinvokable]
        #[cxx_name = "runSaved"]
        fn run_saved(self: &AdbCommands, phone: &QString, id: &QString) -> QString;
        /// Runs what `ended.kind` "names" is about, whatever the file names. Why it can't, or "".
        #[qinvokable]
        #[cxx_name = "runAnyway"]
        fn run_anyway(self: &AdbCommands, phone: &QString) -> QString;
        /// Has adb connect to `phone`, at `address` or for "" where it can be found. What's
        /// wrong with the address, or "".
        #[qinvokable]
        #[cxx_name = "connectPhone"]
        fn connect_phone(self: &AdbCommands, phone: &QString, address: &QString) -> QString;
        /// Pairs adb with `phone` by the `code` it shows, then connects. What's wrong with what
        /// was typed, or "".
        #[qinvokable]
        #[cxx_name = "pairPhone"]
        fn pair_phone(self: &AdbCommands, phone: &QString, code: &QString, address: &QString) -> QString;
        /// Commands reach `phone` over Wi-Fi, or by the cable, when adb has both.
        #[qinvokable]
        #[cxx_name = "useWireless"]
        fn use_wireless(self: &AdbCommands, phone: &QString, wireless: bool);
        #[qinvokable]
        #[cxx_name = "clearOutput"]
        fn clear_output(self: &AdbCommands, phone: &QString);
        #[qinvokable]
        #[cxx_name = "copyOutput"]
        fn copy_output(self: &AdbCommands, phone: &QString);
        /// Saves `line` as `name`. Why it can't, or "".
        #[qinvokable]
        fn save(self: &AdbCommands, name: &QString, line: &QString) -> QString;
        /// Saves `text`, a command on each line, as `name`: in the place of the saved command
        /// `id`, or as a new one for "". Why it can't, or "".
        #[qinvokable]
        #[cxx_name = "saveList"]
        fn save_list(self: &AdbCommands, id: &QString, name: &QString, text: &QString) -> QString;
        /// Gives the saved command `id` a global shortcut (`"Ctrl+Alt+1"`), or none for "".
        #[qinvokable]
        #[cxx_name = "setKeys"]
        fn set_keys(self: &AdbCommands, id: &QString, keys: &QString);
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
        /// Shows only the lines of the output with `text` in them, all of them for "". Read
        /// `wholeOutput` after it.
        #[qinvokable]
        #[cxx_name = "setFilter"]
        fn set_filter(self: &AdbCommands, phone: &QString, text: &QString);
        /// Saves the output to the file at `url`, and all that still comes.
        #[qinvokable]
        #[cxx_name = "saveOutput"]
        fn save_output(self: &AdbCommands, phone: &QString, url: &QString);
        #[qinvokable]
        #[cxx_name = "stopSaving"]
        fn stop_saving(self: &AdbCommands, phone: &QString);
        /// How long the command has been running, or ran, in seconds.
        #[qinvokable]
        fn seconds(self: &AdbCommands, phone: &QString) -> i32;
        /// Whether the app's window is the one in front.
        #[qinvokable]
        #[cxx_name = "setInFront"]
        fn set_in_front(self: &AdbCommands, on: bool);
        /// Where a file goes that's pulled without saying where.
        #[qinvokable]
        fn folder(self: &AdbCommands) -> QString;
    }
}

#[derive(Default)]
pub struct AdbCommandsRust {
    enabled: bool,
    busy: bool,
    state: QString,
    saved: QString,
    history: QString,
    /// The phone the open page is for.
    phone: Option<DeviceId>,
}

impl cxx_qt::Initialize for qobject::AdbCommands {
    fn initialize(mut self: Pin<&mut Self>) {
        let _step = crate::open_steps::step("AdbCommands");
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
        let busy = !adb_commands::running_on().is_empty();
        if *self.busy() != busy {
            self.as_mut().set_busy(busy);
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
        on_phone(phone, |phone| adb_commands::run(phone, &String::from(line)))
    }

    pub fn run_saved(&self, phone: &QString, id: &QString) -> QString {
        on_phone(phone, |phone| adb_commands::run_from_page(phone, &String::from(id)))
    }

    pub fn run_anyway(&self, phone: &QString) -> QString {
        on_phone(phone, adb_commands::run_anyway)
    }

    pub fn connect_phone(&self, phone: &QString, address: &QString) -> QString {
        on_phone(phone, |phone| adb_commands::connect(phone, &String::from(address)))
    }

    pub fn pair_phone(&self, phone: &QString, code: &QString, address: &QString) -> QString {
        on_phone(phone, |phone| adb_commands::pair(phone, &String::from(code), &String::from(address)))
    }

    pub fn use_wireless(&self, phone: &QString, wireless: bool) {
        if let Some(phone) = super::parse_device(phone).filter(is_phone) {
            adb_commands::use_wireless(phone, wireless);
        }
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

    pub fn save_list(&self, id: &QString, name: &QString, text: &QString) -> QString {
        reason(adb_commands::save_list(&String::from(id), &String::from(name), &String::from(text)))
    }

    pub fn set_keys(&self, id: &QString, keys: &QString) {
        adb_commands::set_keys(&String::from(id), &String::from(keys));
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

    pub fn set_filter(&self, phone: &QString, text: &QString) {
        if let Some(phone) = super::parse_device(phone) {
            adb_commands::set_filter(&phone, &String::from(text));
        }
    }

    pub fn save_output(&self, phone: &QString, url: &QString) {
        let path = QUrl::from(url).to_local_file().map(|path| String::from(&path));
        if let (Some(phone), Some(path)) = (super::parse_device(phone), path.filter(|p| !p.is_empty())) {
            adb_commands::save_output(phone, path.into());
        }
    }

    pub fn stop_saving(&self, phone: &QString) {
        if let Some(phone) = super::parse_device(phone) {
            adb_commands::stop_saving(&phone);
        }
    }

    pub fn seconds(&self, phone: &QString) -> i32 {
        let time = super::parse_device(phone).map(|phone| adb_commands::time(&phone).as_secs());
        time.and_then(|seconds| i32::try_from(seconds).ok()).unwrap_or_default()
    }

    pub fn set_in_front(&self, on: bool) {
        adb_commands::set_in_front(on);
    }

    pub fn folder(&self) -> QString {
        QString::from(&adb_commands::folder().display().to_string())
    }
}

/// Does something with a phone adb can reach. Why it couldn't, or "".
fn on_phone(phone: &QString, act: impl FnOnce(DeviceId) -> Result<(), String>) -> QString {
    match super::parse_device(phone).filter(is_phone) {
        Some(phone) => reason(act(phone)),
        None => QString::from(&tr!("AdbCommands", "adb commands are for Android phones.")),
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

/// `{ phone, status: { kind, text, action }, reach: { linked, wireless, both, connecting,
/// problem }, run, running, started, printed, cut, saving, at, of,
/// progress: { step, done, total, speed }, ended: { kind, code, text, names, count } }`.
/// `run` is another number for each command; `at` of `of` is where in a list it is, both 0
/// when it isn't one; `ended.kind` is "", "exit", "stopped", "failed", or "names" when the
/// phone may not take `count` file names, the first of them in `names`, and nothing ran yet;
/// a code of -1 is none. `progress.step` is "", "toPhone", "toPc" or
/// "installing"; a `total` or `speed` of 0 isn't known. `saving` is the file that gets the
/// output, or "".
fn state_json(phone: DeviceId) -> Value {
    let view = adb_commands::view(&phone);
    let status = adb_commands::status_of(phone);
    let ended = match view.last {
        Last::Nothing => json!({ "kind": "" }),
        Last::Exit(code) => json!({ "kind": "exit", "code": code.unwrap_or(-1) }),
        Last::Stopped => json!({ "kind": "stopped" }),
        Last::Failed(text) => json!({ "kind": "failed", "text": text }),
        Last::Names(bad) => json!({ "kind": "names", "names": bad.shown, "count": bad.count }),
    };
    let reach = adb_commands::reach(&phone);
    let (at, of) = view.step.unwrap_or_default();
    let progress = match view.progress {
        None => json!({ "step": "" }),
        Some(shown) => json!({
            "step": match shown.progress.step {
                Step::CopyingToPhone => "toPhone",
                Step::CopyingToPc => "toPc",
                Step::Installing => "installing",
            },
            "done": shown.progress.done,
            "total": shown.progress.total.unwrap_or(0),
            "speed": shown.speed.unwrap_or(0),
        }),
    };
    json!({
        "phone": phone.to_string(),
        "status": { "kind": status.kind, "text": status.text, "action": status.action },
        "reach": {
            "linked": reach.linked,
            "wireless": reach.wireless,
            "both": reach.both,
            "connecting": reach.connecting,
            "problem": reach.problem,
        },
        "at": at,
        "of": of,
        "run": view.number,
        "running": view.running,
        "started": view.started,
        "printed": view.printed,
        "cut": view.cut,
        "saving": view.saving.map(|path| path.display().to_string()).unwrap_or_default(),
        "progress": progress,
        "ended": ended,
    })
}
