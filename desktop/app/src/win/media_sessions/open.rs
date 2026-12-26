// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

pub const CAN_OPEN_APP: bool = true;

fn activate_aumid(aumid: &str) -> bool {
    if aumid.trim().is_empty() {
        return false;
    }
    // SAFETY: initializes COM on this worker thread and invokes Windows Shell's local COM activation manager.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        let Ok(manager) = CoCreateInstance::<_, IApplicationActivationManager>(
            &ApplicationActivationManager,
            None,
            CLSCTX_LOCAL_SERVER,
        ) else {
            return false;
        };
        manager.ActivateApplication(&HSTRING::from(aumid), PCWSTR::null(), AO_NONE).is_ok()
    }
}

/// What kind of app ID a session has, for the log: never the ID itself,
/// which can be a path with the user's name in it.
pub(super) fn id_kind(aumid: &str) -> &'static str {
    let id = strip_instance_suffix(aumid.trim()).to_ascii_lowercase();
    if id.contains('!') {
        "packaged"
    } else if id.ends_with(".exe") && id.contains(['\\', '/']) {
        "exe_path"
    } else if id.ends_with(".exe") {
        "exe"
    } else {
        "name"
    }
}

/// A short hash of a session's app ID, so the log's lines about one player
/// can be told from another's without saying which it is.
pub(super) fn log_id(aumid: &str) -> String {
    let hash = fnv(aumid.as_bytes());
    format!("{:08x}", (hash ^ (hash >> 32)) as u32)
}

/// How Open the player's app went.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Opened {
    /// One of its shown windows came up.
    Window,
    /// Its hidden window (the app in the notification area) showed again.
    Restored,
    /// A window found by the media's title, for an ID that names no program.
    ByTitle,
    /// Windows activated the app by its ID.
    Activated,
    /// The app was started again, which brings up a running copy.
    Launched,
    Failed,
}

impl Opened {
    pub(super) fn as_str(self) -> &'static str {
        match self {
            Opened::Window => "window",
            Opened::Restored => "restored",
            Opened::ByTitle => "by_title",
            Opened::Activated => "activated",
            Opened::Launched => "launched",
            Opened::Failed => "failed",
        }
    }
}

/// Opens or brings to the front the app that owns this PC's media session
/// `player` (#868): one of its windows (`player_window`), its hidden main
/// window when it sits in the notification area (#1157), activation by its
/// ID for a packaged app, a window with the media's title for an ID that
/// names no program, else starting it again, which an app that only runs
/// once answers by showing itself.
pub fn open_app(player: &str, title: &str) -> bool {
    let player = player.trim();
    if player.is_empty() {
        return false;
    }
    let aumid = aumid_for(player);
    let (opened, front) = open_app_by(&aumid, title);
    tracing::debug!(
        kind = id_kind(&aumid),
        session = %log_id(&aumid),
        state = opened.as_str(),
        front,
        "open the player's app"
    );
    opened != Opened::Failed
}

/// [`open_app`] for app ID `aumid`; whether the window ended up in front,
/// where that's known.
fn open_app_by(aumid: &str, title: &str) -> (Opened, bool) {
    use super::player_window::{self, Bring};
    let found = player_window::find(aumid);
    if let Some(bring) = player_window::choose(&found.windows, title) {
        let (shows, front) = player_window::bring_up(bring);
        if shows {
            return (
                if matches!(bring, Bring::Restore(_)) { Opened::Restored } else { Opened::Window },
                front,
            );
        }
    }
    let packaged = aumid.contains('!');
    if packaged && activate_aumid(aumid) {
        return (Opened::Activated, false);
    }
    if found.process.is_none()
        && let Some(win) = crate::platform::browser::focus_window_for(aumid, title)
        && crate::platform::tray::focus_window(win.hwnd.0 as isize)
    {
        return (Opened::ByTitle, false);
    }
    let path = player_window::wanted(aumid).path.filter(|p| Path::new(p).is_file());
    let running = found.process.as_ref().map(|(pid, _)| *pid);
    if let Some(path) = path.or_else(|| found.process.map(|(_, path)| path)) {
        player_window::allow_front(running);
        if crate::platform::shell::launch_app(Path::new(&path)).is_ok() {
            return (Opened::Launched, false);
        }
    }
    if !packaged && activate_aumid(aumid) {
        return (Opened::Activated, false);
    }
    (Opened::Failed, false)
}
