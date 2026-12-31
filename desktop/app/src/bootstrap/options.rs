// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use crate::*;

/// Command-line options (also used by shortcuts and autostart).
#[derive(Debug, Default)]
pub(crate) struct Options {
    /// Where to keep data (default: %LOCALAPPDATA%\Nectarlink).
    pub(crate) data_dir: Option<PathBuf>,
    /// Start in the tray without opening the window (autostart).
    pub(crate) minimized: bool,
    /// Started by the updater's relauncher, as the new version.
    pub(crate) updated: bool,
    /// Opened in place of a copy whose core stopped (`core_stop`), and why.
    pub(crate) reopened: Option<core_stop::Why>,
    /// `--send-to <device> <files…>`: Explorer's "Send to" menu.
    pub(crate) send_to: Option<(String, Vec<PathBuf>)>,
    /// `--share <targets…>`: Windows Share sheet or CLI share invocation.
    pub(crate) share: Option<platform::share_target::SharedPayload>,
    /// `share` is a link clicked in another app: ask which device gets it.
    pub(crate) ask_share: bool,
    /// `--task <action>`: Windows taskbar Jump List task.
    pub(crate) task: Option<String>,
    /// Windows call picker invocation: --tel <uri>.
    pub(crate) tel: Option<Result<String, ()>>,
    /// A text link (`sms:`, `smsto:`) clicked in another app (Linux, #1057).
    pub(crate) sms: Option<Result<launch::TextLink, ()>>,
    /// Ask the running app to quit (the installer, before an update).
    pub(crate) quit: bool,
    /// Quit the running app and undo what it set up in Windows (the
    /// uninstaller). Data is kept.
    pub(crate) uninstall: bool,
    /// The uninstaller's step with the user's own rights
    /// ([`REMOVE_USER_ENTRIES_ARG`]).
    #[cfg(windows)]
    pub(crate) remove_user_entries: bool,
    /// Elevated helper: register `nectarlink_vcam.dll` in `HKLM` and exit.
    pub(crate) register_vcam: bool,
    /// Elevated helper: unregister `nectarlink_vcam.dll` from `HKLM` and exit.
    pub(crate) unregister_vcam: bool,
    /// Unlock with phone: register or remove the credential provider (elevated).
    #[cfg(windows)]
    pub(crate) register_unlock: bool,
    #[cfg(windows)]
    pub(crate) unregister_unlock: bool,
    /// Start the optional Linux phone unlock relay in a disposable test profile.
    #[cfg(target_os = "linux")]
    pub(crate) linux_phone_unlock: bool,
    #[cfg(target_os = "linux")]
    pub(crate) linux_unlock_request: Option<Result<platform::phone_unlock::Request, &'static str>>,
    /// Run by a lock screen while it's locked: prints `start` when the phone asks to unlock.
    #[cfg(target_os = "linux")]
    pub(crate) linux_unlock_wait: bool,
    /// Elevated helper (Windows): register the sparse package and exit (#84).
    pub(crate) register_package: bool,
    /// Out-of-process Windows 11 Widget Board COM server (`--widget-provider`).
    pub(crate) widget_provider: bool,
    /// What the update task ran up to 0.1.7 (`--update-service`, see `updater`).
    pub(crate) update_service: bool,
    /// Phone control of admin prompts (Windows): the SYSTEM broker and helper,
    /// and the elevated setup steps (device ID, and the setup step's pipe name).
    #[cfg(windows)]
    pub(crate) secure_desktop_broker: bool,
    #[cfg(windows)]
    pub(crate) secure_desktop_helper: bool,
    #[cfg(windows)]
    pub(crate) secure_desktop_enroll: Option<(String, String)>,
    #[cfg(windows)]
    pub(crate) secure_desktop_disable: Option<String>,
    #[cfg(windows)]
    pub(crate) secure_desktop_repair_task: bool,
    /// The installer's window (`--setup --installer <setup.exe>`, see `setup`).
    pub(crate) setup: Option<PathBuf>,
    /// `--everyone` with it: it was opened to install for everyone on this PC.
    pub(crate) setup_everyone: bool,
    /// The uninstaller's window (`--remove [--installed <folder>]`).
    pub(crate) remove: bool,
    pub(crate) installed: Option<PathBuf>,
    /// `--ui-check` (needs `--data-dir`): open the main window, quit after
    /// [`UI_CHECK_SECONDS`], and fail if QML reported a warning or an error.
    /// Qt's messages go to stderr. For CI (`scripts/ui-check.ps1`).
    pub(crate) ui_check: bool,
    /// `--can-use-data`: whether this version can use the data that's there, see [`can_use`].
    pub(crate) can_use_data: bool,
    /// `--trial` (needs `--data-dir`): show that this version runs on this PC, see `trial`.
    pub(crate) trial: bool,
    /// `--version` / `-V`: print the version and exit.
    pub(crate) version: bool,
    /// `--qml-from <dir>` (debug builds only): load the app's QML from a
    /// folder instead of the compiled module, see `dev_qml`.
    #[cfg(debug_assertions)]
    pub(crate) qml_from: Option<PathBuf>,
    /// `--stop-core-after <seconds>` (debug builds only): stops the core that
    /// long after the start, as Windows running out of resources does.
    #[cfg(debug_assertions)]
    pub(crate) stop_core_after: Option<u64>,
}

#[cfg(windows)]
pub(crate) fn explorer_paths(mut input: impl std::io::BufRead) -> std::io::Result<Vec<PathBuf>> {
    let mut paths = Vec::new();
    let mut bytes = Vec::new();
    while input.read_until(0, &mut bytes)? != 0 {
        if bytes.pop() != Some(0) || bytes.is_empty() {
            return Err(std::io::ErrorKind::InvalidData.into());
        }
        let path = PathBuf::from(std::str::from_utf8(&bytes).map_err(std::io::Error::other)?);
        if !path.is_absolute() {
            return Err(std::io::ErrorKind::InvalidData.into());
        }
        paths.push(path);
        bytes.clear();
    }
    Ok(paths)
}

pub(crate) fn parse_options() -> Options {
    parse_options_from(std::env::args_os().skip(1))
}

pub(crate) fn parse_options_from<I: IntoIterator<Item = std::ffi::OsString>>(iter: I) -> Options {
    let mut options = Options::default();
    let mut paths = Vec::new();
    let mut share_targets = Vec::new();
    let mut in_share = false;
    let mut args = iter.into_iter();
    while let Some(arg) = args.next() {
        match arg.to_str() {
            #[cfg(target_os = "linux")]
            Some("--linux-phone-unlock") => {
                in_share = false;
                options.linux_phone_unlock = true;
            }
            #[cfg(target_os = "linux")]
            Some("--linux-unlock-devices") => {
                in_share = false;
                options.linux_unlock_request = Some(Ok(platform::phone_unlock::Request::Devices {}));
            }
            #[cfg(target_os = "linux")]
            Some("--linux-unlock-wait") => {
                in_share = false;
                options.linux_unlock_wait = true;
            }
            #[cfg(target_os = "linux")]
            Some("--linux-unlock-enroll") => {
                in_share = false;
                let phone = args.next().and_then(|arg| arg.to_str()?.parse().ok());
                options.linux_unlock_request = Some(
                    phone
                        .map(|phone| platform::phone_unlock::Request::Enroll { phone })
                        .ok_or("usage: nectarlink-desktop --linux-unlock-enroll <device-id>"),
                );
            }
            Some("--data-dir") => {
                in_share = false;
                options.data_dir = args.next().map(PathBuf::from);
            }
            Some("--tel") => {
                let number = args.next().and_then(|uri| launch::telephone_number(uri.to_str()?));
                // The URI is terminal: never interpret pieces of it as app flags.
                let tel = number.filter(|_| args.next().is_none()).ok_or(());
                return Options { tel: Some(tel), data_dir: options.data_dir, ..Options::default() };
            }
            Some("--minimized") => {
                in_share = false;
                options.minimized = true;
            }
            Some("--quit") => {
                in_share = false;
                options.quit = true;
            }
            Some("--uninstall") => {
                in_share = false;
                options.uninstall = true;
            }
            #[cfg(windows)]
            Some(REMOVE_USER_ENTRIES_ARG) => {
                in_share = false;
                options.remove_user_entries = true;
            }
            Some("--ui-check") => {
                in_share = false;
                options.ui_check = true;
            }
            Some(CAN_USE_DATA_ARG) => {
                in_share = false;
                options.can_use_data = true;
            }
            Some(trial::ARG) => {
                in_share = false;
                options.trial = true;
            }
            Some("--version" | "-V") => {
                in_share = false;
                options.version = true;
            }
            #[cfg(debug_assertions)]
            Some(dev_qml::ARG) => {
                in_share = false;
                options.qml_from = args.next().map(PathBuf::from);
            }
            #[cfg(debug_assertions)]
            Some(arg) if arg.strip_prefix(dev_qml::ARG).is_some_and(|rest| rest.starts_with('=')) => {
                in_share = false;
                options.qml_from = arg.split_once('=').map(|(_, dir)| PathBuf::from(dir));
            }
            Some(setup::SETUP_ARG) => {
                in_share = false;
                options.setup = Some(PathBuf::new());
            }
            Some(setup::INSTALLER_ARG) => {
                in_share = false;
                options.setup = args.next().map(PathBuf::from);
            }
            Some(setup::EVERYONE_ARG) => {
                in_share = false;
                options.setup_everyone = true;
            }
            Some(setup::REMOVE_ARG) => {
                in_share = false;
                options.remove = true;
            }
            Some(setup::INSTALLED_ARG) => {
                in_share = false;
                options.installed = args.next().map(PathBuf::from);
            }
            Some(updater::SERVICE_ARG) => {
                in_share = false;
                options.update_service = true;
            }
            #[cfg(windows)]
            Some(platform::secure_desktop_service::BROKER_ARG) => {
                in_share = false;
                options.secure_desktop_broker = true;
            }
            #[cfg(windows)]
            Some(platform::secure_desktop_service::HELPER_ARG) => {
                in_share = false;
                options.secure_desktop_helper = true;
            }
            #[cfg(windows)]
            Some(platform::secure_desktop_service::ENROLL_ARG) => {
                in_share = false;
                let dev = args.next().and_then(|a| a.into_string().ok()).unwrap_or_default();
                let pipe = args.next().and_then(|a| a.into_string().ok()).unwrap_or_default();
                options.secure_desktop_enroll = Some((dev, pipe));
            }
            #[cfg(windows)]
            Some(platform::secure_desktop_service::DISABLE_ARG) => {
                in_share = false;
                let dev = args.next().and_then(|a| a.into_string().ok()).unwrap_or_default();
                options.secure_desktop_disable = Some(dev);
            }
            #[cfg(windows)]
            Some(platform::secure_desktop_service::REPAIR_TASK_ARG) => {
                in_share = false;
                options.secure_desktop_repair_task = true;
            }
            Some(core_stop::REOPENED_ARG) => {
                in_share = false;
                options.reopened = Some(core_stop::Why::parse(
                    args.next().and_then(|a| a.into_string().ok()).as_deref().unwrap_or(""),
                ));
            }
            #[cfg(debug_assertions)]
            Some(core_stop::STOP_CORE_ARG) => {
                in_share = false;
                options.stop_core_after = args.next().and_then(|a| a.to_str()?.parse().ok());
            }
            Some(updater::UPDATED_ARG) => {
                in_share = false;
                options.updated = true;
            }
            Some(platform::vcam::REGISTER_ARG) => {
                in_share = false;
                options.register_vcam = true;
            }
            Some(platform::vcam::UNREGISTER_ARG) => {
                in_share = false;
                options.unregister_vcam = true;
            }
            #[cfg(windows)]
            Some(platform::unlock::REGISTER_ARG) => {
                in_share = false;
                options.register_unlock = true;
            }
            #[cfg(windows)]
            Some(platform::unlock::UNREGISTER_ARG) => {
                in_share = false;
                options.unregister_unlock = true;
            }
            Some("--register-package") => {
                in_share = false;
                options.register_package = true;
            }
            Some(platform::widget::ARG) => {
                in_share = false;
                options.widget_provider = true;
            }
            #[cfg(windows)]
            Some("--send-list") => {
                if let Some(device) = args.next()
                    && let Ok(list) = explorer_paths(std::io::stdin().lock())
                    && !list.is_empty()
                {
                    options.send_to = Some((device.to_string_lossy().into_owned(), Vec::new()));
                    paths = list;
                }
                break;
            }
            Some(send_to::ARG) => {
                in_share = false;
                let device = args.next().map(|d| d.to_string_lossy().into_owned()).unwrap_or_default();
                options.send_to = Some((device, Vec::new()));
            }
            Some(platform::jumplist::ARG) => {
                in_share = false;
                options.task =
                    args.next().map(|a| a.to_string_lossy().into_owned()).filter(|s| !s.is_empty());
            }
            Some(platform::share_target::ARG) => {
                in_share = true;
            }
            _ if in_share && !arg.to_string_lossy().starts_with('-') => {
                share_targets.push(arg.to_string_lossy().into_owned());
            }
            // Explorer adds the chosen files after the shortcut's arguments.
            _ if !arg.to_string_lossy().starts_with('-') => paths.push(PathBuf::from(arg)),
            // Qt reads its own options; ignore everything else.
            _ => {
                in_share = false;
            }
        }
    }
    // A phone number clicked in another app opens the dialer, as `--tel` does
    // on Windows, instead of going to the phone as a link (#611).
    #[cfg(target_os = "linux")]
    if options.send_to.is_none()
        && share_targets.is_empty()
        && let [uri] = paths.as_slice()
        && let Some(uri) = uri.to_str()
        && uri.get(..4).is_some_and(|scheme| scheme.eq_ignore_ascii_case("tel:"))
    {
        let tel = launch::telephone_number(uri).ok_or(());
        return Options { tel: Some(tel), data_dir: options.data_dir, ..Options::default() };
    }
    // A text link clicked in another app starts a text in Messages (#1057),
    // instead of going to the phone as a link.
    #[cfg(target_os = "linux")]
    if options.send_to.is_none()
        && share_targets.is_empty()
        && let [uri] = paths.as_slice()
        && let Some(uri) = uri.to_str()
        && ["sms:", "smsto:"]
            .iter()
            .any(|scheme| uri.get(..scheme.len()).is_some_and(|start| start.eq_ignore_ascii_case(scheme)))
    {
        let sms = launch::text_link(uri).ok_or(());
        return Options { sms: Some(sms), data_dir: options.data_dir, ..Options::default() };
    }
    // Picture message links (mms:) from an older registration: never sent on
    // to a phone as what's copied, which a web page could pick.
    #[cfg(target_os = "linux")]
    if options.send_to.is_none()
        && share_targets.is_empty()
        && let [uri] = paths.as_slice()
        && let Some(uri) = uri.to_str()
        && ["mms:", "mmsto:"]
            .iter()
            .any(|scheme| uri.get(..scheme.len()).is_some_and(|start| start.eq_ignore_ascii_case(scheme)))
    {
        paths.clear();
    }
    if let Some((_, files)) = &mut options.send_to {
        *files = paths;
        // Sending doesn't need the window.
        options.minimized = true;
    } else if share_targets.is_empty() && !paths.is_empty() {
        // Desktop entry `Exec=nectarlink-desktop %U` passes URLs or dropped files
        // as positional arguments without `--share`.
        share_targets = paths.into_iter().map(|p| p.to_string_lossy().into_owned()).collect();
        options.ask_share = share_targets.iter().any(|target| {
            ["geo:", "nectarlink:"].iter().any(|scheme| {
                target.get(..scheme.len()).is_some_and(|start| start.eq_ignore_ascii_case(scheme))
            })
        });
    }
    if matches!(options.task.as_deref(), Some("send-clipboard" | "find-phone" | "take-photo")) {
        options.minimized = true;
    }
    // A pin or shortcut of a phone's app or screen opens only that window.
    if options.task.as_deref().is_some_and(crate::app_shortcuts::is_task) {
        options.minimized = true;
    }
    if !share_targets.is_empty() {
        let payload = platform::share_target::parse_targets(&share_targets);
        if !payload.is_empty() {
            options.share = Some(payload);
            options.minimized = true;
        }
    }
    options
}

/// What an updater that wants to go back to this version runs first, from the folder the version
/// before is kept in. A newer version asks: never change the name or the exit codes.
pub(crate) const CAN_USE_DATA_ARG: &str = "--can-use-data";

/// Whether this version can use the data in `data_dir`, as an exit code: 0 as it is, 10 with its
/// copy from before the update, and 1 not at all. Changes nothing.
pub(crate) fn can_use(data_dir: &Path) -> ExitCode {
    match nectarlink_core::data_fit(data_dir) {
        Ok(nectarlink_core::DataFit::AsItIs) => ExitCode::SUCCESS,
        Ok(nectarlink_core::DataFit::FromCopy) => ExitCode::from(10),
        Ok(nectarlink_core::DataFit::No) | Err(_) => ExitCode::FAILURE,
    }
}

pub(crate) fn default_data_dir() -> PathBuf {
    dirs::data_local_dir().unwrap_or_else(std::env::temp_dir).join("Nectarlink")
}
