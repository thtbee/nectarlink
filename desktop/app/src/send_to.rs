// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Explorer's "Send to" menu: a shortcut per paired phone, which starts
//! NectarLink with `--send-to <device> <files…>`. On Windows the phones are
//! also in the menu's first level ([`crate::win::send_menu`]), which starts it
//! the same way. The running app sends the
//! files and follows the transfer in a Windows notification with a progress
//! bar, so nothing else needs to open.

use crate::i18n::tr;
use std::{
    collections::HashMap,
    io,
    path::{Path, PathBuf},
    sync::{
        Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use nectarlink_core::{DeviceId, Error, NodeEvent, Transfer, TransferFailure, TransferState};

use crate::{
    bridge::app::{describe, request_activation},
    core_host,
    launch::Request,
    platform::{
        shortcut::{self, Shortcut},
        toast::{self, Progress, Toast},
    },
    state::{Changes, CoreStatus},
};

/// The command-line option the shortcuts pass.
pub const ARG: &str = "--send-to";
/// The toast "device" for sends from Explorer; their key is the transfer ID.
pub const TOAST_GROUP: &str = "sends";
/// The toast's "Cancel" action.
pub const ACTION_CANCEL: &str = "cancel";

/// How long a send from Explorer waits for the app to start.
const START_TIMEOUT: Duration = Duration::from_secs(60);
/// How long a clicked text link waits, once the core is up, for its phones
/// to be listed, and how often it looks.
const READY_WAIT: Duration = Duration::from_secs(5);
const READY_POLL: Duration = Duration::from_millis(100);
/// Progress bars move at most this often (Windows animates in between).
const PROGRESS_INTERVAL: Duration = Duration::from_millis(500);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

// ---- Shortcuts ----

/// Whether this instance keeps the shortcuts: only the installed app with
/// its usual data folder, never a test instance with its own.
static MANAGED: AtomicBool = AtomicBool::new(false);
/// The "Show your phones in Send to" preference.
static ENABLED: AtomicBool = AtomicBool::new(true);
/// The devices the shortcuts should currently be made for, and what was last applied.
static DESIRED: Mutex<Option<Vec<(DeviceId, String)>>> = Mutex::new(None);
static APPLIED: Mutex<Option<Vec<(DeviceId, String)>>> = Mutex::new(None);
/// One update of the folder at a time.
static UPDATING: Mutex<()> = Mutex::new(());

/// Keeps the shortcuts in step with the paired devices from now on.
pub fn start() {
    MANAGED.store(true, Ordering::Relaxed);
    core_host::host().hub.subscribe(Changes::DEVICES | Changes::STATUS, || {
        sync();
        true
    });
}

pub fn set_enabled(on: bool) {
    ENABLED.store(on, Ordering::Relaxed);
    sync();
}

fn sync() {
    if !MANAGED.load(Ordering::Relaxed) {
        return;
    }
    let host = core_host::host();
    // Until the core is up, the device list is empty, not known.
    let desired = host.hub.read(|s| {
        matches!(s.status, Some(CoreStatus::Ready { .. }))
            .then(|| s.devices.iter().map(|d| (d.id, d.info.name.clone())).collect::<Vec<_>>())
    });
    let Some(mut desired) = desired else { return };
    if !ENABLED.load(Ordering::Relaxed) {
        desired.clear();
    }
    {
        let mut target = lock(&DESIRED);
        if target.as_ref() == Some(&desired) && lock(&APPLIED).as_ref() == Some(&desired) {
            return;
        }
        *target = Some(desired);
    }
    let spawned = std::thread::Builder::new().name("send-to".into()).spawn(|| {
        let _one = lock(&UPDATING);
        let (Some(dir), Ok(exe)) = (shortcut::send_to_dir(), std::env::current_exe()) else { return };
        loop {
            let next = lock(&DESIRED).clone();
            let Some(desired) = next else { return };
            if lock(&APPLIED).as_ref() == Some(&desired) {
                return;
            }
            #[cfg(windows)]
            if let Err(e) = crate::platform::send_menu::write(&desired) {
                tracing::warn!(error = %e, "can't update Explorer's Send with NectarLink entry");
            }
            match reconcile(&dir, &desired, &exe) {
                Ok(()) => *lock(&APPLIED) = Some(desired),
                Err(e) => {
                    tracing::warn!(error = %e, "can't update the Send to menu");
                    *lock(&APPLIED) = None;
                    return;
                }
            }
        }
    });
    if let Err(e) = spawned {
        tracing::warn!(error = %e, "can't update the Send to menu");
    }
}

/// Removes this app's shortcuts (when uninstalling).
pub fn remove_all() -> io::Result<()> {
    #[cfg(windows)]
    if let Err(e) = crate::platform::send_menu::clear() {
        tracing::warn!(error = %e, "can't remove Explorer's Send with NectarLink entry");
    }
    let res = match (shortcut::send_to_dir(), std::env::current_exe()) {
        (Some(dir), Ok(exe)) => reconcile(&dir, &[], &exe),
        _ => Ok(()),
    };
    #[cfg(target_os = "linux")]
    let _ = shortcut::remove_all_file_manager_menus();
    res
}

/// Makes `dir` hold exactly one shortcut per device in `desired` (named
/// after it) and none for any other; other apps' shortcuts are left alone.
fn reconcile(dir: &Path, desired: &[(DeviceId, String)], exe: &Path) -> io::Result<()> {
    let mut ours = Vec::new();
    let mut theirs = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        let path = entry?.path();
        let Some(name) = path.file_name().map(|n| n.to_string_lossy().to_lowercase()) else { continue };
        let is_ours = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk"))
            && shortcut::arguments(&path).is_some_and(|a| a.starts_with(&format!("{ARG} ")));
        if is_ours { ours.push(path) } else { theirs.push(name) }
    }

    let mut planned: Vec<(PathBuf, Shortcut)> = Vec::new();
    for (id, name) in desired {
        let base = file_name(name);
        let taken = |candidate: &str| {
            let lower = format!("{candidate}.lnk").to_lowercase();
            theirs.contains(&lower)
                || planned
                    .iter()
                    .any(|(p, _)| p.file_name().is_some_and(|n| n.to_string_lossy().to_lowercase() == lower))
        };
        let candidate = std::iter::once(base.clone())
            .chain(std::iter::once(format!("{base} (NectarLink)")))
            .chain((2..).map(|n| format!("{base} (NectarLink {n})")))
            .find(|c| !taken(c))
            .unwrap_or(base);
        planned.push((
            dir.join(format!("{candidate}.lnk")),
            Shortcut {
                target: exe.to_owned(),
                arguments: format!("{ARG} {id}"),
                description: tr!("SendTo", "Send to %1 with NectarLink", name),
            },
        ));
    }

    for path in ours {
        let lower = path.to_string_lossy().to_lowercase();
        if !planned.iter().any(|(p, _)| p.to_string_lossy().to_lowercase() == lower) {
            std::fs::remove_file(&path)?;
        }
    }
    // Always rewritten: keeps them pointing at this copy of the app.
    for (path, link) in &planned {
        shortcut::write(path, link).map_err(io::Error::other)?;
    }
    #[cfg(target_os = "linux")]
    if shortcut::send_to_dir().as_deref() == Some(dir) {
        let _ = shortcut::sync_file_manager_menus(dir);
    }
    Ok(())
}

/// A device name as a file name Explorer accepts, and shows as the device.
fn file_name(device: &str) -> String {
    let cleaned: String =
        device.chars().map(|c| if c.is_control() || r#"<>:"/\|?*"#.contains(c) { ' ' } else { c }).collect();
    let mut name = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    name = name.trim_end_matches(['.', ' ']).chars().take(64).collect();
    let stem = name.split('.').next().unwrap_or_default().to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || ((stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.len() == 4
            && stem.as_bytes()[3].is_ascii_digit());
    if name.is_empty() {
        "Phone".into()
    } else if reserved {
        format!("{name} phone")
    } else {
        name
    }
}

// ---- Sending ----

/// What another launch asked for.
pub fn handle(request: Request) {
    match request {
        Request::Show => request_activation(),
        Request::Quit => crate::bridge::app::request_quit(),
        Request::Send { device, paths } => send(device, paths),
        Request::Share { files, url, text, ask } => share(files, url, text, ask),
        Request::TaskNotify { device, task } => task_notify(device, task),
        Request::OpenDialer { number } => crate::bridge::app::open_dialer(None, &number),
        Request::OpenMessages { to, body } => open_text_link(to, body),
        Request::Task { action } => crate::bridge::app::handle_jump_task(&action),
    }
}

/// Starts a text from a clicked link once the phones are known: at launch,
/// they're listed a moment after the core starts.
fn open_text_link(to: Vec<String>, body: Option<String>) {
    core_host::spawn(async move {
        let Ok(Some(_)) = tokio::time::timeout(START_TIMEOUT, core_host::wait_for_node()).await else {
            tracing::warn!("text link wasn't handled: the core didn't start");
            request_activation();
            return;
        };
        devices_listed().await;
        crate::bridge::app::open_text_link(to, body);
    });
}

/// Waits, at launch, until the paired devices are listed: a moment after the
/// core starts.
async fn devices_listed() {
    let ready = || core_host::host().hub.read(|s| matches!(s.status, Some(CoreStatus::Ready { .. })));
    let mut waited = Duration::ZERO;
    while !ready() && waited < READY_WAIT {
        tokio::time::sleep(READY_POLL).await;
        waited += READY_POLL;
    }
}

/// What another app shared with NectarLink.
#[derive(Debug, Clone, Default, PartialEq)]
struct Shared {
    files: Vec<PathBuf>,
    url: Option<String>,
    text: Option<String>,
}

/// Shared with more than one device it could go to, or from a clicked link: it
/// waits for the user to pick one. A newer one takes its place.
static WAITING: Mutex<Option<Shared>> = Mutex::new(None);

/// Where something shared goes.
#[derive(Debug, Clone, PartialEq)]
enum Target {
    /// The only device it can be for: the one connected, or the one paired.
    One(DeviceId),
    /// The user picks.
    Ask,
    Nobody,
}

/// Where it goes when the user is to be asked in any case.
fn target_asked(devices: &[(DeviceId, bool)]) -> Target {
    if devices.is_empty() { Target::Nobody } else { Target::Ask }
}

/// `devices`: each paired device, and whether it's connected.
fn target_of(devices: &[(DeviceId, bool)]) -> Target {
    let mut online = devices.iter().filter(|(_, online)| *online);
    match (devices, online.next(), online.next()) {
        ([], ..) => Target::Nobody,
        (_, Some((id, _)), None) => Target::One(*id),
        ([(id, _)], ..) => Target::One(*id),
        _ => Target::Ask,
    }
}

fn share(files: Vec<PathBuf>, url: Option<String>, text: Option<String>, ask: bool) {
    core_host::spawn(async move {
        if !matches!(tokio::time::timeout(START_TIMEOUT, core_host::wait_for_node()).await, Ok(Some(_))) {
            tracing::warn!("share target wasn't handled: the core didn't start");
            return;
        }
        devices_listed().await;
        let devices: Vec<(DeviceId, bool)> = core_host::host().hub.read(|s| {
            s.devices
                .iter()
                .map(|d| (d.id, matches!(d.link, nectarlink_core::LinkState::Online { .. })))
                .collect()
        });
        let shared = Shared { files, url, text };
        let target = if ask { target_asked(&devices) } else { target_of(&devices) };
        match target {
            Target::One(device) => share_with(device, shared).await,
            Target::Ask => {
                *lock(&WAITING) = Some(shared);
                core_host::host().hub.changed(Changes::SHARE_TO);
                request_activation();
            }
            Target::Nobody => {
                request_activation();
                failed(
                    &tr!("SendTo", "No phone paired"),
                    &tr!("SendTo", "Pair your phone in NectarLink to share with it."),
                );
            }
        }
    });
}

/// What waits for a device and the devices to choose from, those connected
/// first, as JSON ("" when nothing waits).
pub fn waiting_json() -> String {
    let Some(shared) = lock(&WAITING).clone() else { return String::new() };
    let mut devices: Vec<(bool, serde_json::Value)> = core_host::host().hub.read(|s| {
        s.devices
            .iter()
            .map(|d| {
                let online = matches!(d.link, nectarlink_core::LinkState::Online { .. });
                let kind = if d.is_pc() {
                    "pc"
                } else if d.info.kind == nectarlink_core::DeviceKind::Tablet {
                    "tablet"
                } else {
                    "phone"
                };
                (
                    online,
                    serde_json::json!({
                        "id": d.id.to_string(),
                        "name": d.info.name,
                        "kind": kind,
                        "online": online,
                    }),
                )
            })
            .collect()
    });
    devices.sort_by_key(|(online, _)| !online);
    let devices: Vec<_> = devices.into_iter().map(|(_, device)| device).collect();
    serde_json::json!({ "what": what(&shared), "devices": devices }).to_string()
}

/// What was shared, in a line.
fn what(shared: &Shared) -> String {
    const MOST: usize = 120;
    match shared.files.as_slice() {
        [] => {}
        [one] => {
            return one
                .file_name()
                .map_or_else(|| one.to_string_lossy(), |n| n.to_string_lossy())
                .into_owned();
        }
        many => return tr!("SendTo", "%1 files", many.len()),
    }
    let text = shared.url.as_deref().or(shared.text.as_deref()).unwrap_or_default();
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() > MOST { line.chars().take(MOST).chain(['…']).collect() } else { line }
}

/// The user picked `device` for what waits.
pub fn send_waiting(device: DeviceId) {
    let Some(shared) = lock(&WAITING).take() else { return };
    core_host::host().hub.changed(Changes::SHARE_TO);
    core_host::spawn(share_with(device, shared));
}

/// The user closed the question: it goes nowhere.
pub fn drop_waiting() {
    if lock(&WAITING).take().is_some() {
        core_host::host().hub.changed(Changes::SHARE_TO);
    }
}

async fn share_with(device_id: DeviceId, shared: Shared) {
    let Shared { files, url, text } = shared;
    let (Some(node), Some(device_name)) =
        (core_host::node(), core_host::host().hub.read(|s| s.name_of(&device_id)))
    else {
        return failed(
            &tr!("SendTo", "Couldn't send"),
            &tr!("SendTo", "That device isn't paired with this PC anymore."),
        );
    };
    if !files.is_empty() {
        send(device_id.to_string(), files);
    }
    if let Some(url) = url.filter(|u| !u.trim().is_empty()) {
        crate::links::send_to(device_id, url);
    }
    if let Some(text) = text.filter(|t| !t.trim().is_empty()) {
        let (is_online, to_pc) = core_host::host().hub.read(|s| {
            let device = s.device(&device_id);
            (
                device.is_some_and(|d| matches!(d.link, nectarlink_core::LinkState::Online { .. })),
                device.is_some_and(|d| d.is_pc()),
            )
        });
        match node.send_clipboard(device_id, text).await {
            Ok(()) => {
                if is_online {
                    toast::show(Toast {
                        device: TOAST_GROUP.into(),
                        key: "share-text".into(),
                        title: tr!("SendTo", "Sent to %1", device_name),
                        body: if to_pc {
                            tr!("SendTo", "Copied to the clipboard there.")
                        } else {
                            tr!("SendTo", "Copied to your phone's clipboard.")
                        },
                        attribution: "NectarLink".into(),
                        icon: None,
                        image: None,
                        actions: Vec::new(),
                        reply: None,
                        silent: true,
                        progress: None,
                        call: false,
                        persistent: false,
                    });
                } else {
                    let _ = crate::bridge::app::show_offline_queued_toast(device_id, None);
                }
            }
            Err(e) => failed(&tr!("SendTo", "Couldn't share with %1", device_name), &describe(&e)),
        }
    }
}

fn task_notify(device: Option<String>, task: nectarlink_core::TaskNotify) {
    core_host::spawn(async move {
        let Ok(Some(node)) = tokio::time::timeout(START_TIMEOUT, core_host::wait_for_node()).await else {
            tracing::warn!("task notification wasn't sent: the core didn't start");
            return;
        };
        let query = device.as_deref().map(str::trim).filter(|s| !s.is_empty());
        match query {
            None => {
                let target = core_host::host().hub.read(|s| {
                    s.devices
                        .iter()
                        .find(|d| matches!(d.link, nectarlink_core::LinkState::Online { .. }))
                        .or_else(|| s.devices.first())
                        .map(|d| d.id)
                });
                if let Err(e) = node.task_notify(target, task).await {
                    tracing::debug!(error = %e, "task.notify wasn't delivered");
                }
            }
            Some(q) => {
                let Ok(devices) = node.paired_devices() else { return };
                let lower = q.to_lowercase();
                // The phone it names: its whole name or its id. Part of a
                // name counts only when it fits one phone, never every
                // phone whose name holds it.
                let exact: Vec<_> = devices
                    .iter()
                    .filter(|d| d.id.to_string().starts_with(&lower) || d.info.name.to_lowercase() == lower)
                    .cloned()
                    .collect();
                let partial: Vec<_> =
                    devices.into_iter().filter(|d| d.info.name.to_lowercase().contains(&lower)).collect();
                let targets = if !exact.is_empty() {
                    exact
                } else if partial.len() == 1 {
                    partial
                } else {
                    tracing::warn!(matches = partial.len(), "task.notify names no single phone");
                    Vec::new()
                };
                for d in targets {
                    if let Err(e) = node.task_notify(Some(d.id), task.clone()).await {
                        tracing::debug!(device = %d.id.short(), error = %e, "task.notify wasn't delivered");
                    }
                }
            }
        }
    });
}

/// A send from Explorer, followed in a notification.
#[derive(Debug)]
struct Tracked {
    device_name: String,
    shown: Option<(Instant, Progress)>,
}

static TRACKED: Mutex<Option<HashMap<String, Tracked>>> = Mutex::new(None);

fn send(device: String, paths: Vec<PathBuf>) {
    core_host::spawn(async move {
        let Ok(Some(node)) = tokio::time::timeout(START_TIMEOUT, core_host::wait_for_node()).await else {
            tracing::warn!("files from Explorer weren't sent: the core didn't start");
            return;
        };
        let name = device
            .parse::<DeviceId>()
            .ok()
            .and_then(|id| core_host::host().hub.read(|s| s.name_of(&id)).map(|name| (id, name)));
        let Some((id, name)) = name else {
            return failed(
                &tr!("SendTo", "Couldn't send"),
                &tr!("SendTo", "That device isn't paired with this PC anymore."),
            );
        };
        let outgoing =
            match tokio::task::spawn_blocking(move || nectarlink_core::outgoing_paths(&paths)).await {
                Ok(Ok(files)) if !files.is_empty() => files,
                Ok(Ok(_)) => {
                    return failed(
                        &tr!("SendTo", "Couldn't send to %1", crate::i18n::name(&name)),
                        &tr!("SendTo", "There's nothing to send in there."),
                    );
                }
                Ok(Err(Error::TooLarge)) => {
                    return failed(
                        &tr!("SendTo", "Couldn't send to %1", crate::i18n::name(&name)),
                        &tr!("SendTo", "That's too many files to send at once."),
                    );
                }
                Ok(Err(_)) | Err(_) => {
                    return failed(
                        &tr!("SendTo", "Couldn't send to %1", crate::i18n::name(&name)),
                        &tr!("SendTo", "Those files can't be read."),
                    );
                }
            };
        match node.send_files(id, outgoing).await {
            Ok(transfer_id) => {
                let _ = crate::bridge::app::show_offline_queued_toast(id, Some(transfer_id.clone()));
                track(transfer_id, name);
            }
            Err(Error::Denied) => failed(
                &tr!("SendTo", "Couldn't send to %1", crate::i18n::name(&name)),
                &tr!("SendTo", "Files are turned off for this device. Turn them on in NectarLink."),
            ),
            Err(e) => failed(&tr!("SendTo", "Couldn't send to %1", crate::i18n::name(&name)), &describe(&e)),
        }
    });
}

fn failed(title: &str, body: &str) {
    toast::show(Toast {
        device: TOAST_GROUP.into(),
        key: format!("failed-{title}"),
        title: title.into(),
        body: body.into(),
        attribution: "NectarLink".into(),
        icon: None,
        image: None,
        actions: Vec::new(),
        reply: None,
        silent: false,
        progress: None,
        call: false,
        persistent: false,
    });
}

fn track(id: String, device_name: String) {
    let mut tracked = lock(&TRACKED);
    let map = tracked.get_or_insert_default();
    map.insert(id.clone(), Tracked { device_name: device_name.clone(), shown: None });
    // Events before this point went to the hub only; catch up from there.
    let (now, queued_title) = core_host::host().hub.read(|s| {
        let tr = s.transfers.iter().find(|t| t.transfer.id == id).map(|t| t.transfer.clone());
        let qt = s.send_queue.iter().find(|q| q.id == id).map(|q| q.title.clone());
        (tr, qt)
    });
    if let Some(transfer) = now {
        update(map, &transfer);
    } else if let Some(title) = queued_title {
        toast::show(Toast {
            device: TOAST_GROUP.into(),
            key: id,
            title,
            body: tr!("SendTo", "%1 is offline. Will send when it's back.", crate::i18n::name(&device_name)),
            attribution: "NectarLink".into(),
            icon: None,
            image: None,
            actions: vec![(ACTION_CANCEL.into(), tr!("SendTo", "Cancel"))],
            reply: None,
            silent: true,
            progress: None,
            call: false,
            persistent: false,
        });
    }
}

/// Follows sends from Explorer in their notification.
pub fn on_event(event: &NodeEvent) {
    let NodeEvent::Transfer(transfer) = event else { return };
    let mut tracked = lock(&TRACKED);
    if let Some(map) = tracked.as_mut() {
        update(map, transfer);
    }
}

fn update(map: &mut HashMap<String, Tracked>, transfer: &Transfer) {
    let Some(tracked) = map.get_mut(&transfer.id) else { return };
    let title = crate::transfers::title(transfer);
    let device = crate::i18n::name(&tracked.device_name);
    let finished = |title: String, body: String| Toast {
        device: TOAST_GROUP.into(),
        key: transfer.id.clone(),
        title,
        body,
        attribution: "NectarLink".into(),
        icon: None,
        image: None,
        actions: Vec::new(),
        reply: None,
        silent: false,
        progress: None,
        call: false,
        persistent: false,
    };
    match &transfer.state {
        TransferState::Requested
        | TransferState::Waiting
        | TransferState::Running
        | TransferState::Paused => {
            let done = transfer.reading.unwrap_or(transfer.done);
            let progress = Progress {
                status: match transfer.state {
                    TransferState::Paused => tr!("SendTo", "Paused"),
                    TransferState::Waiting if transfer.reading.is_some() => tr!("SendTo", "Preparing…"),
                    TransferState::Waiting => {
                        tr!("SendTo", "%1 is offline. Will send when it's back.", device)
                    }
                    TransferState::Requested => tr!("SendTo", "Waiting for %1…", device),
                    _ => tr!("SendTo", "Sending to %1…", device),
                },
                value: (transfer.total > 0).then(|| done as f64 / transfer.total as f64),
                label: tr!("SendTo", "%1 of %2", size(done), size(transfer.total)),
            };
            match &tracked.shown {
                None => toast::show(Toast {
                    actions: vec![(ACTION_CANCEL.into(), tr!("SendTo", "Cancel"))],
                    progress: Some(progress.clone()),
                    ..finished(title, String::new())
                }),
                Some((at, last))
                    if *last != progress
                        && (at.elapsed() >= PROGRESS_INTERVAL || last.status != progress.status) =>
                {
                    toast::update_progress(TOAST_GROUP, &transfer.id, progress.clone());
                }
                Some(_) => return,
            }
            tracked.shown = Some((Instant::now(), progress));
        }
        TransferState::Done { .. } => {
            toast::show(finished(title, tr!("SendTo", "Sent to %1", device)));
            map.remove(&transfer.id);
        }
        TransferState::Failed(failure) => {
            let body = match failure {
                TransferFailure::Denied => tr!("SendTo", "%1 doesn't accept files from this PC.", device),
                TransferFailure::Unreachable => tr!("SendTo", "Couldn't reach %1.", device),
                TransferFailure::NoSpace => tr!("SendTo", "%1 is out of space.", device),
                TransferFailure::Integrity => {
                    tr!("SendTo", "The file arrived damaged. Send it again.")
                }
                TransferFailure::Interrupted
                | TransferFailure::ShareAgain
                | TransferFailure::NoSpaceToWait
                | TransferFailure::Other(_) => {
                    tr!("SendTo", "The transfer didn't go through.")
                }
            };
            toast::show(finished(tr!("SendTo", "Couldn't send %1", crate::i18n::name(&title)), body));
            map.remove(&transfer.id);
        }
        TransferState::Cancelled => {
            toast::remove(TOAST_GROUP, &transfer.id);
            map.remove(&transfer.id);
        }
    }
}

/// "4.0 MB": as the app's window, the phone and Explorer count it, 1024 bytes to a KB.
fn size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["bytes", "KB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    match unit {
        0 => crate::i18n::size(&bytes.to_string(), "bytes"),
        2.. if value < 10.0 => crate::i18n::size(&format!("{value:.1}"), UNITS[unit]),
        _ => crate::i18n::size(&format!("{value:.0}"), UNITS[unit]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_names_become_file_names() {
        assert_eq!(file_name("Pixel 9 Pro"), "Pixel 9 Pro");
        assert_eq!(file_name("Bee's \"phone\": <1/2>?"), "Bee's phone 1 2");
        assert_eq!(file_name("  phone.. "), "phone");
        assert_eq!(file_name("\u{7}"), "Phone");
        assert_eq!(file_name("CON"), "CON phone");
        assert_eq!(file_name("com1"), "com1 phone");
        assert_eq!(file_name("Combo"), "Combo");
        assert_eq!(file_name(&"x".repeat(100)).len(), 64);
    }

    #[test]
    fn sizes_read_like_explorer() {
        assert_eq!(size(0), "0 bytes");
        assert_eq!(size(999), "999 bytes");
        assert_eq!(size(1_500), "1 KB");
        assert_eq!(size(12_600_000), "12 MB");
        assert_eq!(size(4 << 20), "4.0 MB");
        assert_eq!(size(1_150_000_000), "1.1 GB");
    }

    #[test]
    fn something_shared_never_picks_a_device_by_itself() {
        let (a, b, c) = (DeviceId([1; 32]), DeviceId([2; 32]), DeviceId([3; 32]));
        assert_eq!(target_of(&[]), Target::Nobody);
        assert_eq!(target_of(&[(a, true)]), Target::One(a));
        assert_eq!(target_of(&[(a, false)]), Target::One(a), "the only one there is");
        assert_eq!(target_of(&[(a, false), (b, true), (c, false)]), Target::One(b), "the only one connected");
        assert_eq!(target_of(&[(a, true), (b, true)]), Target::Ask);
        assert_eq!(target_of(&[(a, false), (b, false)]), Target::Ask);
        assert_eq!(target_of(&[(a, true), (b, true), (c, false)]), Target::Ask);
        // A link clicked in another app: always the user's choice.
        assert_eq!(target_asked(&[(a, true)]), Target::Ask);
        assert_eq!(target_asked(&[]), Target::Nobody);
    }

    #[test]
    fn what_was_shared_reads_in_a_line() {
        let shared = |files: &[&str], url: Option<&str>, text: Option<&str>| Shared {
            files: files.iter().map(PathBuf::from).collect(),
            url: url.map(str::to_owned),
            text: text.map(str::to_owned),
        };
        assert_eq!(what(&shared(&["docs/Trip.pdf"], None, None)), "Trip.pdf");
        assert_eq!(what(&shared(&[], Some("https://example.com/a"), None)), "https://example.com/a");
        assert_eq!(what(&shared(&[], None, Some("two\nlines "))), "two lines");
        assert_eq!(what(&shared(&[], None, Some(&"é".repeat(500)))).chars().count(), 121);
    }

    fn names(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn shortcuts_follow_the_paired_devices() {
        let dir = tempfile::tempdir().unwrap();
        let exe = std::env::current_exe().unwrap();
        // Someone else's entry with a device's name is kept.
        std::fs::write(dir.path().join("Tab.lnk"), b"not ours").unwrap();
        let (a, b, c) = (DeviceId([1; 32]), DeviceId([2; 32]), DeviceId([3; 32]));

        reconcile(dir.path(), &[(a, "Pixel".into()), (b, "Tab".into()), (c, "Pixel".into())], &exe).unwrap();
        assert_eq!(
            names(dir.path()),
            ["Pixel (NectarLink).lnk", "Pixel.lnk", "Tab (NectarLink).lnk", "Tab.lnk"]
        );
        assert_eq!(shortcut::arguments(&dir.path().join("Pixel.lnk")).unwrap(), format!("{ARG} {a}"));
        assert_eq!(
            shortcut::arguments(&dir.path().join("Pixel (NectarLink).lnk")).unwrap(),
            format!("{ARG} {c}")
        );

        // Unpairing and renaming.
        reconcile(dir.path(), &[(c, "Pixel 9".into())], &exe).unwrap();
        assert_eq!(names(dir.path()), ["Pixel 9.lnk", "Tab.lnk"]);
        assert_eq!(shortcut::arguments(&dir.path().join("Pixel 9.lnk")).unwrap(), format!("{ARG} {c}"));

        // Turned off.
        reconcile(dir.path(), &[], &exe).unwrap();
        assert_eq!(names(dir.path()), ["Tab.lnk"]);
    }
}
