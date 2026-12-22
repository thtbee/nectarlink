// SPDX-License-Identifier: GPL-3.0-or-later
//! File transfers on this PC (docs/protocol/files.md): sending what the
//! user picks or drops, opening what arrived, and a Windows notification
//! when files from a phone are saved.

use crate::i18n::tr;
use std::path::{Path, PathBuf};

use nectarlink_core::{DeviceId, Direction, Error, NodeEvent, Transfer, TransferState};

use crate::{
    bridge::app::{describe, show_message},
    core_host,
    platform::toast::{self, Toast},
};

/// The toast "device" for received-file notifications; their key is the
/// saved file's path (or `req:<id>` for a pending incoming transfer request).
pub const TOAST_GROUP: &str = "files";
/// The "Open" toast action.
pub const ACTION_OPEN: &str = "open";
/// The "Show in folder" toast action.
pub const ACTION_SHOW: &str = "show";
/// The "Accept" toast action for an incoming LocalSend transfer request.
pub const ACTION_ACCEPT: &str = "accept";
/// The "Decline" toast action for an incoming LocalSend transfer request.
pub const ACTION_DECLINE: &str = "decline";

/// What a transfer is called: its file or folder's name, or how many.
pub fn title(t: &Transfer) -> String {
    match t.names.as_slice() {
        [one] => one.clone(),
        names if names.len() == t.files => tr!("Transfers", "%1 files", names.len()),
        names => tr!("Transfers", "%1 items", names.len()),
    }
}

/// Sends files and folders to a device; the transfer list shows how it goes.
pub fn send(device: DeviceId, paths: Vec<PathBuf>) {
    send_with_mode(device, paths, Arrival::Save, None);
}

/// Like [`send`], and once they're on their way to a device that's online,
/// shows `sent`: what to do on the phone (apps to install, #762).
pub fn send_saying(device: DeviceId, paths: Vec<PathBuf>, sent: String) {
    send_with_mode(device, paths, Arrival::Save, Some(sent));
}

/// Hands off a document to a device and asks the receiver to open it with its
/// default app once it arrives.
pub fn send_handoff(device: DeviceId, paths: Vec<PathBuf>) {
    send_with_mode(device, paths, Arrival::Open, None);
}

/// Sends the drop to the phone's system share chooser when it arrives.
#[cfg(windows)]
pub fn send_share(device: DeviceId, paths: Vec<PathBuf>) {
    send_with_mode(device, paths, Arrival::Share, None);
}

enum Arrival {
    Save,
    Open,
    #[cfg(windows)]
    Share,
}

fn send_with_mode(device: DeviceId, paths: Vec<PathBuf>, arrival: Arrival, sent: Option<String>) {
    let Some(node) = core_host::node() else { return };
    core_host::spawn(async move {
        let files = match tokio::task::spawn_blocking(move || nectarlink_core::outgoing_paths(&paths)).await {
            Ok(Ok(files)) if !files.is_empty() => files,
            Ok(Ok(_)) => return show_message(tr!("Transfers", "There's nothing to send in there.")),
            Ok(Err(Error::TooLarge)) => {
                return show_message(tr!("Transfers", "That's too many files to send at once."));
            }
            Ok(Err(e)) => return show_message(describe(&e)),
            Err(_) => return,
        };
        let res = match arrival {
            Arrival::Save => node.send_files(device, files).await,
            Arrival::Open => node.send_handoff_files(device, files).await,
            #[cfg(windows)]
            Arrival::Share => node.send_share_files(device, files).await,
        };
        match res {
            Ok(transfer_id) => {
                let queued = crate::bridge::app::show_offline_queued_toast(device, Some(transfer_id));
                if let Some(sent) = sent.filter(|_| !queued) {
                    show_message(sent);
                }
            }
            Err(Error::Denied) => show_message(tr!("Transfers", "Files are turned off for that device.")),
            Err(e) => show_message(describe(&e)),
        }
    });
}

/// Accepts an incoming transfer waiting in `TransferState::Requested`.
pub fn accept(id: &str) {
    if let Some(node) = core_host::node() {
        node.accept_transfer(id);
    }
}

pub fn cancel(id: &str) {
    if let Some(node) = core_host::node() {
        node.cancel_transfer(id);
    }
}

/// Cancels a single queued outgoing item by ID.
pub fn cancel_queue_item(id: &str) {
    let id_owned = id.trim();
    if id_owned.is_empty() {
        return;
    }
    cancel(id_owned);
}

/// Cancels the queued items still to go for `device` (or every device when
/// `None`): the ones the queue panel lists. An item already sending with its
/// own row in Transfers is left alone; that row has its own cancel button.
pub fn cancel_all_queued(device: Option<DeviceId>) {
    let Some(node) = core_host::node() else { return };
    let ids: Vec<String> = core_host::host().hub.read(|s| {
        s.send_queue
            .iter()
            .filter(|i| device.is_none_or(|d| i.peer == d) && counts_as_waiting(s, i))
            .map(|i| i.id.clone())
            .collect()
    });
    for id in ids {
        let _ = node.cancel_queue_item(&id);
    }
}

/// Retries a failed or expired queue item by ID.
pub fn retry_queue_item(id: &str) {
    let Some(node) = core_host::node() else { return };
    let id_trimmed = id.trim();
    if id_trimmed.is_empty() {
        return;
    }
    if let Err(e) = node.retry_queue_item(id_trimmed) {
        show_message(describe(&e));
    }
}

/// Clears all failed and expired items from the send queue (for `device`, or all peers when `None`).
pub fn clear_finished_queue(device: Option<DeviceId>) {
    if let Some(node) = core_host::node() {
        let _ = node.clear_finished_queue(device);
    }
}

/// How a file or folder picker went, from QML's `PickerOpener` (#1328):
/// `opened`, `fallback` (Qt's own picker, after Windows' didn't show or one
/// Qt still counted as open was closed) or `failed`.
/// Each goes to the log; a picker that never opened is also said in a toast.
pub fn picker_shown(what: &str, outcome: &str) {
    // Only names QML passes reach the log, whatever it's given.
    let what: String = what.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_').take(32).collect();
    match outcome {
        "opened" => tracing::info!(what, "opened the file picker"),
        "fallback" => tracing::warn!(what, "the system's file picker didn't show; opened Qt's"),
        _ => tracing::warn!(what, outcome, "the file picker didn't open"),
    }
    if let Some(message) = picker_problem(outcome) {
        show_message(message);
    }
}

/// What the person is told after a picker `outcome`: only when none opened.
fn picker_problem(outcome: &str) -> Option<String> {
    match outcome {
        "opened" | "fallback" => None,
        _ => Some(tr!(
            "Transfers",
            "The file picker didn't open. You can drag files onto this window instead."
        )),
    }
}

// Old queue rows carry the original English messages. Match only generated
// labels, keeping file names, links and other user text as supplied.
fn queue_reason(reason: &str) -> String {
    if let Some(name) = reason.strip_prefix("File was deleted before sending: ") {
        return tr!("Transfers", "File was deleted before sending: %1", name);
    }
    if let Some(name) = reason.strip_prefix("File was modified before sending: ") {
        return tr!("Transfers", "File was modified before sending: %1", name);
    }
    if let Some(name) = reason.strip_prefix("Cannot read source file: ") {
        return tr!("Transfers", "Cannot read source file: %1", name);
    }
    match reason {
        "Refused by receiving device" => tr!("Transfers", "Refused by receiving device"),
        "Device unreachable" => tr!("Transfers", "Device unreachable"),
        "Not enough storage space on receiving device" => {
            tr!("Transfers", "Not enough storage space on receiving device")
        }
        "Interrupted by shutdown" => tr!("Transfers", "Interrupted by shutdown"),
        "BLAKE3 integrity check failed" => tr!("Transfers", "BLAKE3 integrity check failed"),
        "File sharing is disabled for this device" => {
            tr!("Transfers", "File sharing is disabled for this device")
        }
        "Cannot read source files" => tr!("Transfers", "Cannot read source files"),
        "Failed to send" => tr!("Transfers", "Failed to send"),
        // A queued link that went out but got no answer: it may not have opened.
        "Sent, but the device didn't answer" => tr!("Errors", "The device didn't answer in time."),
        "Expired (camera requests expire after 2 minutes)" => {
            tr!("Transfers", "Expired (camera requests expire after 2 minutes)")
        }
        "Expired (waited more than 24 hours)" => tr!("Transfers", "Expired (waited more than 24 hours)"),
        "Expired (waited more than 7 days)" => tr!("Transfers", "Expired (waited more than 7 days)"),
        _ => reason.to_owned(),
    }
}

fn queue_labels(item: &nectarlink_core::QueueItem) -> (String, String) {
    use nectarlink_core::QueueKind;
    let title = match item.kind {
        QueueKind::Files if item.files.len() > 1 => {
            tr!("Transfers", "%1 (+%2 more)", item.files[0].name, item.files.len() - 1)
        }
        QueueKind::ClipboardImage => tr!("Transfers", "Copied image"),
        QueueKind::CameraRequest if item.title == "Take photo with phone" => {
            tr!("Transfers", "Take photo with phone")
        }
        QueueKind::CameraRequest if item.title == "Scan document with phone" => {
            tr!("Transfers", "Scan document with phone")
        }
        _ => item.title.clone(),
    };
    let detail = match item.kind {
        QueueKind::Files if item.files.len() == 1 => tr!("Transfers", "1 file"),
        QueueKind::Files => tr!("Transfers", "%1 files", item.files.len()),
        QueueKind::Folder if item.files.len() == 1 => tr!("Transfers", "Folder · 1 file"),
        QueueKind::Folder => tr!("Transfers", "Folder · %1 files", item.files.len()),
        QueueKind::Clipboard => tr!("Transfers", "Clipboard text"),
        QueueKind::HandoffDocument => tr!("Transfers", "Document handoff"),
        QueueKind::CameraRequest => tr!("Transfers", "Camera request"),
        QueueKind::TaskNotify if item.detail == "Task started" => tr!("Transfers", "Task started"),
        QueueKind::TaskNotify if item.detail == "Task finished" => tr!("Transfers", "Task finished"),
        QueueKind::Recording if item.detail == "Voice recording" => tr!("Transfers", "Voice recording"),
        QueueKind::Recording if item.detail == "Voice recording · 1 marker" => {
            tr!("Transfers", "Voice recording · 1 marker")
        }
        QueueKind::Recording => item
            .detail
            .strip_prefix("Voice recording · ")
            .and_then(|s| s.strip_suffix(" markers"))
            .map(|count| tr!("Transfers", "Voice recording · %1 markers", count))
            .unwrap_or_else(|| item.detail.clone()),
        _ => item.detail.clone(),
    };
    (title, detail)
}

/// Serializes the current `send_queue` into `(json, waiting_count, has_failed_or_expired)`.
pub fn send_queue_snapshot() -> (String, i32, bool) {
    core_host::host().hub.read(build_send_queue_snapshot)
}

/// Whether a queued item already has its own row in Transfers: it is being
/// sent and the transfer shows its progress there. Home and the queue panel
/// leave such items out of the queue.
pub(crate) fn has_live_row(s: &crate::state::AppState, item: &nectarlink_core::QueueItem) -> bool {
    matches!(item.status, nectarlink_core::QueueStatus::Sending)
        && s.transfers.iter().any(|t| t.transfer.id == item.id)
}

/// Whether a queued item counts as still to go: waiting, or being sent
/// without its own row in Transfers. The queue panel, the sync badge and
/// the tray all count with this.
pub(crate) fn counts_as_waiting(s: &crate::state::AppState, item: &nectarlink_core::QueueItem) -> bool {
    match item.status {
        nectarlink_core::QueueStatus::Waiting => true,
        nectarlink_core::QueueStatus::Sending => !has_live_row(s, item),
        _ => false,
    }
}

fn build_send_queue_snapshot(s: &crate::state::AppState) -> (String, i32, bool) {
    use nectarlink_core::{QueueKind, QueueStatus};

    let mut waiting_count: i32 = 0;
    let mut has_failed_or_expired = false;
    let mut arr = Vec::with_capacity(s.send_queue.len());

    for item in &s.send_queue {
        // The JSON flag stays true for any item with a transfer row, so
        // the panel's own filter keeps matching it.
        let live = s.transfers.iter().any(|t| t.transfer.id == item.id);
        if counts_as_waiting(s, item) {
            waiting_count = waiting_count.saturating_add(1);
        }
        let (status_str, reason) = match &item.status {
            QueueStatus::Waiting => ("waiting", ""),
            QueueStatus::Sending => ("sending", ""),
            QueueStatus::Failed { error } => {
                has_failed_or_expired = true;
                ("failed", error.as_str())
            }
            QueueStatus::Expired { error } => {
                has_failed_or_expired = true;
                ("expired", error.as_str())
            }
        };
        let (title, subtitle) = queue_labels(item);
        let icon = match item.kind {
            QueueKind::Folder => "folder",
            QueueKind::Files | QueueKind::HandoffDocument | QueueKind::Recording => "file",
            QueueKind::Clipboard | QueueKind::ClipboardImage => "clipboard",
            QueueKind::Link => "link",
            QueueKind::TaskNotify => "task",
            QueueKind::CameraRequest => "camera",
        };
        let device_name = s.name_of(&item.peer).filter(|n| !n.trim().is_empty()).unwrap_or_else(|| {
            if item.peer_name.trim().is_empty() { tr!("App", "your phone") } else { item.peer_name.clone() }
        });
        let progress = if item.bytes_total == 0 {
            0.0
        } else {
            (item.bytes_done as f64 / item.bytes_total as f64).clamp(0.0, 1.0)
        };
        let over_bluetooth = s
            .devices
            .iter()
            .find(|d| d.id == item.peer)
            .is_some_and(|d| waits_on_bluetooth(item.kind, &d.link));
        arr.push(serde_json::json!({
            "id": item.id,
            "deviceId": item.peer.to_string(),
            "deviceName": device_name,
            "kind": item.kind.as_str(),
            "icon": icon,
            "title": title,
            "subtitle": subtitle,
            "status": status_str,
            "reason": queue_reason(reason),
            "totalBytes": item.bytes_total,
            "doneBytes": item.bytes_done,
            "progress": progress,
            "filesTotal": item.files_total,
            "filesDone": item.files_done,
            "createdAt": item.created_at,
            "expiresAt": item.expires_at,
            "attempts": item.attempts,
            "live": live,
            "overBluetooth": over_bluetooth,
        }));
    }

    let json = serde_json::Value::Array(arr).to_string();
    (json, waiting_count, has_failed_or_expired)
}

/// Whether a queued item is held only because the device is reached over
/// Bluetooth, which carries light messages (clipboard text, links, tasks)
/// but no files, pictures or camera: those wait for Wi-Fi or a cable.
fn waits_on_bluetooth(kind: nectarlink_core::QueueKind, link: &nectarlink_core::LinkState) -> bool {
    use nectarlink_core::QueueKind;
    let heavy = !matches!(kind, QueueKind::Clipboard | QueueKind::Link | QueueKind::TaskNotify);
    heavy
        && matches!(
            link,
            nectarlink_core::LinkState::Online { path: nectarlink_core::ConnectionPath::Bluetooth, .. }
        )
}

/// Pauses an active transfer (`Waiting` or `Running`).
pub fn pause(id: &str) {
    if let Some(node) = core_host::node() {
        node.pause_transfer(id);
    }
}

/// Resumes a paused transfer (`TransferState::Paused`).
pub fn resume(id: &str) {
    if let Some(node) = core_host::node() {
        node.resume_transfer(id);
    }
}

/// Opens a received file with its app (or a folder in File Explorer).
pub fn open(path: &Path) {
    if path.to_str().is_some_and(|s| s.starts_with("req:")) {
        crate::bridge::app::request_activation();
        return;
    }
    #[cfg(windows)]
    if let Err(e) = std::process::Command::new("explorer").arg(native_windows_path(path)).spawn() {
        tracing::warn!(error = %e, "can't open a received file");
    }
    #[cfg(target_os = "macos")]
    {
        let mut cmd = std::process::Command::new("open");
        cmd.arg(path);
        if let Err(e) = crate::platform::spawn_and_reap(cmd) {
            tracing::warn!(error = %e, "can't open a received file");
        }
    }
    #[cfg(target_os = "linux")]
    if let Err(e) = crate::platform::shell::open_file(path) {
        tracing::warn!(error = %e, "can't open a received file");
    }
}

/// Shows a received file or folder in File Explorer, selected.
pub fn show_in_folder(path: &Path) {
    if path.to_str().is_some_and(|s| s.starts_with("req:")) {
        crate::bridge::app::request_activation();
        return;
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // raw_arg: a normal argument with a space in it gets quoted whole, and
        // Explorer then ignores it and opens Documents.
        if let Err(e) = std::process::Command::new("explorer").raw_arg(explorer_select_arg(path)).spawn() {
            tracing::warn!(error = %e, "can't show a received file");
        }
    }
    #[cfg(target_os = "macos")]
    {
        let mut cmd = std::process::Command::new("open");
        cmd.arg("-R").arg(path);
        if let Err(e) = crate::platform::spawn_and_reap(cmd) {
            tracing::warn!(error = %e, "can't show a received file");
        }
    }
    #[cfg(target_os = "linux")]
    if let Err(e) = crate::platform::shell::select_in_explorer(path) {
        tracing::warn!(error = %e, "can't show a received file");
    }
}

/// Most files selected at once by [`show_files_in_folder`]; a bigger batch
/// still opens its folder with this many picked out.
const MAX_SHOWN_FILES: usize = 200;

/// Shows copied files in their destination folder, selecting them where the
/// platform allows it (`SHOpenFolderAndSelectItems` on Windows, `open -R` on
/// macOS, `FileManager1.ShowItems` on Linux), or just opens `folder` when
/// none of them is there any more (#1342). Runs off the calling thread.
pub fn show_files_in_folder(folder: &Path, files: &[PathBuf]) {
    let folder = folder.to_path_buf();
    let files = files.to_vec();
    let _ = std::thread::Builder::new().name("show-files".into()).spawn(move || {
        let existing: Vec<&Path> =
            files.iter().map(PathBuf::as_path).filter(|p| p.exists()).take(MAX_SHOWN_FILES).collect();
        // Files a failed placement left elsewhere: show where they are.
        let target = match existing.first().and_then(|first| first.parent()) {
            Some(parent) if existing.iter().all(|p| p.parent() == Some(parent)) => parent.to_path_buf(),
            Some(_) => return show_in_folder(existing[0]),
            None => folder,
        };
        if !target.exists() {
            return;
        }
        if let Err(e) = crate::platform::shell::select_in_folder(&target, &existing) {
            tracing::warn!(error = %e, "can't show copied files");
        }
    });
}

/// Converts forward slashes in `path` to Windows backslashes (Explorer opens
/// Desktop when given `/`).
#[cfg(windows)]
fn native_windows_path(path: &Path) -> std::ffi::OsString {
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    let native: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .map(|c| if c == u16::from(b'/') { u16::from(b'\\') } else { c })
        .collect();
    std::ffi::OsString::from_wide(&native)
}

/// What Explorer needs to select `path`: `/select,"C:\folder\file"`, with the
/// quotes around the path only and backslashes (with `/` it opens the Desktop).
#[cfg(windows)]
fn explorer_select_arg(path: &Path) -> std::ffi::OsString {
    let mut arg = std::ffi::OsString::from("/select,\"");
    arg.push(native_windows_path(path));
    arg.push("\"");
    arg
}

#[cfg(all(test, windows))]
mod select_tests {
    use super::*;

    #[test]
    fn only_the_path_is_quoted() {
        let arg = explorer_select_arg(Path::new(r"C:\Users\me\My Files\final deck.pptx"));
        assert_eq!(arg, r#"/select,"C:\Users\me\My Files\final deck.pptx""#);
    }

    #[test]
    fn forward_slashes_become_backslashes() {
        let arg = explorer_select_arg(Path::new("C:/Users/me/Downloads/a.rar"));
        assert_eq!(arg, r#"/select,"C:\Users\me\Downloads\a.rar""#);
        assert_eq!(
            native_windows_path(Path::new("C:/Users/me/Downloads/a.rar")),
            r"C:\Users\me\Downloads\a.rar"
        );
    }
}

/// A Windows notification when files from a phone or LocalSend peer are requested or saved.
pub fn on_event(event: &NodeEvent) {
    let NodeEvent::Transfer(t) = event else { return };
    // Photos the user asked to open or copy say nothing about being saved.
    if t.direction != Direction::Incoming || crate::photos::handles(&t.id) || crate::photo_backup::claims(t) {
        return;
    }
    if t.state == TransferState::Requested {
        let device = core_host::host()
            .hub
            .read(|s| s.name_of(&t.device))
            .or_else(|| {
                core_host::node()
                    .and_then(|n| n.localsend_peers().into_iter().find(|p| p.id == t.device).map(|p| p.alias))
            })
            .unwrap_or_else(|| tr!("Transfers", "Nearby device"));
        toast::show(Toast {
            device: TOAST_GROUP.into(),
            key: format!("req:{}", t.id),
            title: tr!("Transfers", "%1 wants to send %2", device, title(t)),
            body: tr!(
                "Transfers",
                "Accept in NectarLink to save to %1",
                core_host::folder_label(&core_host::downloads_dir())
            ),
            attribution: "LocalSend".into(),
            icon: None,
            image: None,
            actions: vec![
                (ACTION_ACCEPT.into(), tr!("Transfers", "Accept")),
                (ACTION_DECLINE.into(), tr!("Transfers", "Decline")),
            ],
            reply: None,
            silent: false,
            progress: None,
            call: false,
            persistent: false,
        });
        return;
    }
    let TransferState::Done { saved } = &t.state else { return };
    if t.recording {
        return crate::recordings::on_done(t.clone());
    }
    let Some(first) = saved.first() else { return };
    if saved.len() <= 10 && !nectarlink_core::is_from_app(&t.id) {
        let _ = crate::clipboard::copy_received_files_to_clipboard(saved);
    }
    let auto_open = t.open_on_arrival
        && crate::settings::open_shared_files()
        && saved.len() == 1
        && first.is_file()
        && first.file_name().and_then(|n| n.to_str()).is_some_and(nectarlink_core::is_safe_handoff_document);
    if auto_open {
        open(first);
    }
    let device = core_host::host()
        .hub
        .read(|s| s.name_of(&t.device))
        .or_else(|| {
            core_host::node()
                .and_then(|n| n.localsend_peers().into_iter().find(|p| p.id == t.device).map(|p| p.alias))
        })
        .unwrap_or_else(|| tr!("App", "your phone"));
    let title = title(t);
    // Where these files went, which may not be where files go now.
    let folder = core_host::folder_label(first.parent().unwrap_or(first));
    if core_host::take_passed_over_notice() {
        show_message(tr!(
            "Transfers",
            "The folder chosen for received files isn't available, so they're saved in %1. Check Settings › Files.",
            folder
        ));
    }
    toast::show(Toast {
        device: TOAST_GROUP.into(),
        key: first.to_string_lossy().into_owned(),
        title,
        body: if auto_open {
            tr!("Transfers", "From %1, opened from %2", device, folder)
        } else {
            tr!("Transfers", "From %1, saved in %2", device, folder)
        },
        attribution: "NectarLink".into(),
        icon: None,
        image: None,
        actions: vec![
            (ACTION_OPEN.into(), tr!("Transfers", "Open")),
            (ACTION_SHOW.into(), tr!("Transfers", "Show in folder")),
        ],
        reply: None,
        silent: false,
        progress: None,
        call: false,
        persistent: false,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_picker_that_never_opened_is_told() {
        for shown in ["opened", "fallback"] {
            assert_eq!(picker_problem(shown), None, "{shown}");
        }
        for not_shown in ["failed", "", "anything else"] {
            let said = picker_problem(not_shown).expect("told");
            assert!(said.contains("didn't open") && said.contains("drag files"), "{said}");
        }
    }

    // PickerOpener never opens again a picker it closed while Qt still
    // counted it open: Windows' picker thread answers late, and opened again
    // at once Qt's next thread crashed with no picker (#1626). So each picker
    // needs Qt's own drawn one beside it, or a second press opens nothing.
    #[test]
    fn every_picker_opener_call_has_qts_own_picker_beside_it() {
        let sources = [
            ("HomePage.qml", include_str!("../qml/pages/HomePage.qml")),
            ("HomeLocalSendPeers.qml", include_str!("../qml/components/HomeLocalSendPeers.qml")),
        ];
        let mut calls = 0;
        for (name, source) in sources {
            for (at, _) in source.match_indices("pickers.open(") {
                let call = &source[at..];
                let call = &call[..call.find(')').expect("closed call") + 1];
                calls += 1;
                assert!(!call.contains("null)"), "{name}: {call} has no fallback");
                assert_eq!(call.matches(',').count(), 2, "{name}: {call}");
            }
        }
        assert!(calls >= 7, "found {calls} pickers.open calls");
    }

    #[test]
    fn only_heavy_items_over_bluetooth_wait_for_wifi_or_a_cable() {
        use nectarlink_core::{ConnectionPath, LinkState, QueueKind};
        let on = |path| LinkState::Online { path, rtt_ms: 40 };
        let bt = on(ConnectionPath::Bluetooth);
        for kind in [QueueKind::ClipboardImage, QueueKind::Files, QueueKind::Folder, QueueKind::CameraRequest]
        {
            assert!(waits_on_bluetooth(kind, &bt), "{kind:?}");
            assert!(!waits_on_bluetooth(kind, &on(ConnectionPath::Lan)), "{kind:?} over Wi-Fi");
            assert!(!waits_on_bluetooth(kind, &LinkState::Offline { last_seen: None }), "{kind:?} offline");
            assert!(!waits_on_bluetooth(kind, &LinkState::Connecting), "{kind:?} connecting");
        }
        for light in [QueueKind::Clipboard, QueueKind::Link, QueueKind::TaskNotify] {
            assert!(!waits_on_bluetooth(light, &bt), "{light:?} goes over Bluetooth");
        }
    }

    #[test]
    fn live_sending_items_do_not_increment_waiting_count() {
        use nectarlink_core::{QueueItem, QueueKind, QueueStatus};
        let peer = DeviceId([7; 32]);
        let make_item = |id: &str, status: QueueStatus| QueueItem {
            id: id.into(),
            seq: 1,
            peer,
            peer_name: "Pixel".into(),
            kind: QueueKind::Files,
            status,
            created_at: 1_700_000_000_000,
            expires_at: 1_700_600_000_000,
            attempts: 0,
            title: "photo.jpg".into(),
            detail: String::new(),
            bytes_total: 1024,
            bytes_done: 0,
            files_total: 1,
            files_done: 0,
            files: Vec::new(),
        };
        let make_transfer = |id: &str| crate::state::TransferView {
            transfer: Transfer {
                id: id.into(),
                device: peer,
                direction: Direction::Outgoing,
                names: vec!["photo.jpg".into()],
                files: 1,
                total: 1024,
                done: 128,
                state: TransferState::Running,
                recording: false,
                markers: Vec::new(),
                open_on_arrival: false,
                share_on_arrival: false,
            },
            rate: 0.0,
            sampled: std::time::Instant::now(),
        };

        // A live sending item has its own Transfer row and must not bump waiting_count.
        let mut s = crate::state::AppState::default();
        s.transfers.push(make_transfer("t-live"));
        s.send_queue.push(make_item("t-live", QueueStatus::Sending));
        let (json, waiting, has_failed) = build_send_queue_snapshot(&s);
        assert_eq!(waiting, 0);
        assert!(!has_failed);
        let parsed: serde_json::Value = serde_json::from_str(&json).expect("valid json");
        assert_eq!(parsed[0]["live"], serde_json::Value::Bool(true));

        // A non-live Sending item (e.g. clipboard/link) and a Waiting item (even with a
        // matching Transfer row) still count as waiting; Failed only sets has_failed.
        s.transfers.push(make_transfer("t-wait-live"));
        s.send_queue.push(make_item("t-sending-queue", QueueStatus::Sending));
        s.send_queue.push(make_item("t-wait-live", QueueStatus::Waiting));
        s.send_queue.push(make_item("t-failed", QueueStatus::Failed { error: "offline".into() }));
        let (_, waiting, has_failed) = build_send_queue_snapshot(&s);
        assert_eq!(waiting, 2);
        assert!(has_failed);
        // The tray counts with the same rule.
        assert_eq!(s.send_queue.iter().filter(|i| counts_as_waiting(&s, i)).count(), 2);
    }

    #[test]
    fn a_link_sent_without_an_answer_reads_as_no_answer() {
        assert_eq!(queue_reason("Sent, but the device didn't answer"), "The device didn't answer in time.");
    }

    /// One queued item as send_queue_snapshot writes it, without the hub:
    /// the item's own device name, no live transfer row, not held for
    /// Bluetooth.
    fn old_queue_item_json(item: &nectarlink_core::QueueItem) -> serde_json::Value {
        let (title, subtitle) = queue_labels(item);
        let progress = if item.bytes_total == 0 {
            0.0
        } else {
            (item.bytes_done as f64 / item.bytes_total as f64).clamp(0.0, 1.0)
        };
        serde_json::json!({
            "id": item.id,
            "deviceId": item.peer.to_string(),
            "deviceName": item.peer_name,
            "kind": item.kind.as_str(),
            "icon": "file",
            "title": title,
            "subtitle": subtitle,
            "status": "waiting",
            "reason": queue_reason(""),
            "totalBytes": item.bytes_total,
            "doneBytes": item.bytes_done,
            "progress": progress,
            "filesTotal": item.files_total,
            "filesDone": item.files_done,
            "createdAt": item.created_at,
            "expiresAt": item.expires_at,
            "attempts": item.attempts,
            "live": false,
            "overBluetooth": false,
        })
    }

    /// H5 measurement for TransferList.sendQueue: what TransferList's refresh
    /// spends on it. The refresh runs on every transfers, devices, LocalSend
    /// and queue change (a transfer's progress about five times a second)
    /// and send_queue_snapshot builds the whole queue's JSON every time; the
    /// setter's QString compare drops it when nothing changed. The tape is
    /// progress ticks of another transfer, and every 20th a queued item's
    /// progress moving.
    ///
    /// cargo test -p nectarlink-desktop --release send_queue_update_cost -- --ignored --nocapture
    ///
    /// NECTARLINK_BENCH_UPDATES (default 500) and NECTARLINK_BENCH_QUEUED (5).
    #[test]
    #[ignore = "a measurement: run it with --ignored --nocapture"]
    fn send_queue_update_cost() {
        use crate::bridge::bench::{env_or, spread, timed};
        use cxx_qt_lib::QString;
        use nectarlink_core::{QueueItem, QueueKind, QueueStatus};

        let updates = env_or("NECTARLINK_BENCH_UPDATES", 500).max(20);
        let queued = env_or("NECTARLINK_BENCH_QUEUED", 5).max(1);
        let mut items: Vec<QueueItem> = (0..queued)
            .map(|i| QueueItem {
                id: format!("queued-{i}"),
                seq: i as i64,
                peer: DeviceId([7; 32]),
                peer_name: "Pixel 9".into(),
                kind: QueueKind::Files,
                status: QueueStatus::Waiting,
                created_at: 1_765_000_000,
                expires_at: 1_765_086_400,
                attempts: 0,
                title: format!("holiday photo {i}.jpg"),
                detail: String::new(),
                bytes_total: 4_000_000,
                bytes_done: 0,
                files_total: 1,
                files_done: 0,
                files: Vec::new(),
            })
            .collect();

        let (mut refresh_ns, mut sent, mut bytes) = (Vec::with_capacity(updates), 0usize, 0usize);
        let mut last = QString::default();
        for update in 0..updates {
            if update % 20 == 19 {
                let at = update / 20 % queued;
                items[at].bytes_done = (items[at].bytes_done + 400_000).min(items[at].bytes_total);
            }
            let ((json, changed), ns) = timed(|| {
                let json =
                    serde_json::Value::Array(items.iter().map(old_queue_item_json).collect()).to_string();
                let q = QString::from(&json);
                let changed = q != last;
                last = q;
                (json, changed)
            });
            refresh_ns.push(ns);
            if changed {
                sent += 1;
                bytes += json.len();
            }
        }
        println!("[PERF] send queue: {updates} refreshes, {queued} queued items");
        println!(
            "[PERF] old  sendQueue: {}; {sent} of {updates} refreshes changed it, {} bytes per change",
            spread(&mut refresh_ns),
            bytes / sent.max(1)
        );
    }
}
