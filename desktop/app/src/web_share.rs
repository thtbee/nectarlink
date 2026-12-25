// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Share by QR code (#1229): this PC's side of
//! [`nectarlink_core::web_share`]. A phone or computer on the same network,
//! with no NectarLink on it, scans the code and takes the files picked here
//! in its browser, or sends files back into the received-files folder. A
//! folder goes as one ZIP file, and text shows on the page to copy (#1351).
//!
//! One share at a time. It runs while its sheet is open: closing the sheet
//! stops it, and it ends by itself after ten minutes unless given more time.
//!
//! On Windows the sheet also says when other devices may be kept out: the
//! network is Public (the installer lets NectarLink in on Private and domain
//! networks only) or the firewall doesn't let NectarLink in (a portable copy
//! has no rule of its own), and points to the Connection Doctor.

use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::UNIX_EPOCH,
};

use nectarlink_core::web_share::{
    Activity, ActivityState, Ended, NotOffered, OfferedFile, OfferedKind, PageText, Rejected, StartError,
    Way, WebShare, WebShareConfig, WebShareStatus,
};
use serde_json::{Value, json};

use crate::{core_host, i18n::tr, qr, state::Changes};

/// The share and what the sheet shows about it.
#[derive(Default)]
struct Slot {
    share: Option<WebShare>,
    /// A start is on its way; bumped by each start and stop, so a start that
    /// finishes after a stop (or a newer start) is dropped.
    generation: u64,
    starting: bool,
    /// Why the last start failed: "noNetwork" or "other".
    problem: &'static str,
    /// Which of the share's links the QR code shows.
    address: usize,
    /// The QR code for the link shown, kept while the link stays the same.
    code: Option<(String, qr::QrPath)>,
    /// Where files sent back are saved, while the share takes them.
    receive_dir: Option<PathBuf>,
    /// Other devices may be kept out of the link (see the module's notes).
    kept_out: bool,
}

static SLOT: Mutex<Option<Slot>> = Mutex::new(None);

fn with_slot<T>(f: impl FnOnce(&mut Slot) -> T) -> T {
    let mut guard = SLOT.lock().unwrap_or_else(|e| e.into_inner());
    f(guard.get_or_insert_with(Slot::default))
}

fn changed() {
    core_host::host().hub.changed(Changes::WEB_SHARE);
}

/// The page's words, in this PC's language.
fn page_text() -> PageText {
    let name = core_host::own_name();
    PageText {
        title: tr!("WebShare", "Files from %1", name),
        files_heading: tr!("WebShare", "Files"),
        no_files: tr!("WebShare", "Nothing to download yet."),
        download: tr!("WebShare", "Download"),
        send_heading: tr!("WebShare", "Send files to %1", name),
        choose: tr!("WebShare", "Choose files"),
        drop: tr!("WebShare", "or drop them here"),
        sending: tr!("WebShare", "Sending…"),
        sent: tr!("WebShare", "Sent"),
        failed: tr!("WebShare", "Didn't go through"),
        no_room: tr!("WebShare", "Not enough room on %1", name),
        reconnecting: tr!("WebShare", "Reconnecting…"),
        ended: tr!("WebShare", "This share has ended. Ask for a new QR code."),
        text_heading: tr!("WebShare", "Text"),
        copy: tr!("WebShare", "Copy"),
        copied: tr!("WebShare", "Copied"),
        select_to_copy: tr!("WebShare", "Selected. Copy it from your browser's menu."),
    }
}

/// Starts sharing `files` (files and folders) and `texts` (and taking files
/// sent back, when `receive`), replacing any share already running.
pub fn start(files: Vec<PathBuf>, texts: Vec<String>, receive: bool) {
    let receive_dir = receive.then(core_host::downloads_dir);
    let (generation, previous) = with_slot(|slot| {
        let previous = slot.share.take();
        slot.receive_dir = receive_dir.clone();
        slot.generation += 1;
        slot.starting = true;
        slot.problem = "";
        slot.address = 0;
        slot.code = None;
        slot.kept_out = false;
        (slot.generation, previous)
    });
    // Ended outside the lock: ending reports the change, which reads the slot.
    drop(previous);
    changed();
    let staging = staging_dir(receive_dir.as_deref());
    let config =
        WebShareConfig { files, texts, receive_dir, staging_dir: staging, text: page_text(), port: 0 };
    core_host::spawn(async move {
        // Asking Windows about its networks and firewall can take seconds: the
        // code shows as soon as the link works, and the note when it's known.
        let asked = tokio::task::spawn_blocking(may_be_kept_out);
        let started = WebShare::start(config, Arc::new(changed)).await;
        let unused = with_slot(|slot| {
            if slot.generation != generation {
                return started.ok(); // stopped or restarted meanwhile; dropping it ends it
            }
            slot.starting = false;
            match started {
                Ok(share) => slot.share.replace(share),
                Err(StartError::NoNetwork) => {
                    slot.problem = "noNetwork";
                    None
                }
                Err(StartError::Io(e)) => {
                    tracing::warn!(error = %e, "can't start sharing by QR code");
                    slot.problem = "other";
                    None
                }
            }
        });
        drop(unused);
        changed();
        let kept_out = asked.await.unwrap_or(false);
        if kept_out
            && with_slot(|slot| {
                let current = slot.generation == generation;
                slot.kept_out |= current;
                current
            })
        {
            changed();
        }
    });
}

/// Where files sent from a browser wait until they're complete: on the
/// destination folder's own drive when writable, falling back to NectarLink's
/// data folder.
fn staging_dir(receive_dir: Option<&Path>) -> PathBuf {
    let fallback = core_host::host().data_dir.join("incoming");
    match receive_dir {
        Some(dest) => nectarlink_core::incoming_staging_sub_dir(dest, &fallback, "web-share"),
        None => fallback.join("web-share"),
    }
}

/// Whether devices nearby may be kept out of the link (asks Windows; call
/// on a worker thread).
#[cfg(windows)]
fn may_be_kept_out() -> bool {
    use crate::platform::doctor;
    let trusted: Vec<bool> =
        doctor::networks().map(|list| list.iter().map(|n| n.trusted).collect()).unwrap_or_default();
    let firewall = std::env::current_exe()
        .ok()
        .and_then(|exe| doctor::firewall(&exe).ok())
        .map(|f| FirewallView { on: f.on, allowed: f.allowed, blocked: f.blocked });
    kept_out(&trusted, firewall)
}

#[cfg(not(windows))]
fn may_be_kept_out() -> bool {
    false
}

/// What the firewall says about NectarLink, for [`kept_out`].
#[derive(Debug, Clone, Copy)]
#[cfg_attr(not(windows), allow(dead_code))]
struct FirewallView {
    on: bool,
    allowed: bool,
    blocked: bool,
}

/// Whether other devices may be kept out: one of the networks this PC is on
/// is Public (`trusted` lists each one's answer), or the firewall is on and
/// doesn't let NectarLink in. What can't be read says nothing.
#[cfg_attr(not(windows), allow(dead_code))]
fn kept_out(trusted: &[bool], firewall: Option<FirewallView>) -> bool {
    let public = trusted.iter().any(|t| !t);
    let shut = firewall.is_some_and(|f| f.on && (f.blocked || !f.allowed));
    public || shut
}

/// Files and folders, and texts, as `offered` has them.
fn split_offered(offered: Vec<OfferedFile>) -> (Vec<PathBuf>, Vec<String>) {
    let mut files = Vec::new();
    let mut texts = Vec::new();
    for item in offered {
        match item.kind {
            OfferedKind::Text(text) => texts.push(text),
            OfferedKind::File | OfferedKind::Folder { .. } => files.push(item.path),
        }
    }
    (files, texts)
}

/// Starts a new link with the files, folders, text and choice of the one
/// that ended.
pub fn restart() {
    let previous = with_slot(|slot| {
        let share = slot.share.as_ref()?;
        Some((split_offered(share.status().files), slot.receive_dir.is_some()))
    });
    if let Some(((files, texts), receive)) = previous {
        start(files, texts, receive);
    }
}

/// Offers more files and folders on the running share. A folder is walked
/// on a worker thread first.
pub fn add_files(files: Vec<PathBuf>) {
    if files.is_empty() {
        return;
    }
    let generation = with_slot(|slot| slot.generation);
    core_host::spawn(async move {
        let Ok((scanned, rejected)) =
            tokio::task::spawn_blocking(move || nectarlink_core::web_share::scan(&files)).await
        else {
            return;
        };
        with_slot(|slot| {
            if slot.generation == generation
                && let Some(share) = &slot.share
            {
                share.offer(scanned, rejected);
            }
        });
    });
}

/// Offers text on the running share.
pub fn add_text(text: &str) {
    with_slot(|slot| {
        if let Some(share) = &slot.share {
            share.add_text(text);
        }
    });
}

pub fn remove_file(id: u32) {
    with_slot(|slot| {
        if let Some(share) = &slot.share {
            share.remove_file(id);
        }
    });
}

/// Ten more minutes from now.
pub fn extend() {
    with_slot(|slot| {
        if let Some(share) = &slot.share {
            share.extend();
        }
    });
}

/// Ends the share and everything running through it.
pub fn stop() {
    let share = with_slot(|slot| {
        slot.generation += 1;
        slot.starting = false;
        slot.problem = "";
        slot.code = None;
        slot.share.take()
    });
    // Dropped outside the lock: it reports the change, which reads the slot.
    drop(share);
    changed();
}

/// Shows the share's link on another of this PC's networks.
pub fn use_address(index: usize) {
    with_slot(|slot| slot.address = index);
    changed();
}

/// Where a file received through the share was saved.
pub fn received_path(activity: u64) -> Option<PathBuf> {
    with_slot(|slot| {
        let status = slot.share.as_ref()?.status();
        status.activity.into_iter().find(|a| a.id == activity)?.saved
    })
}

/// Everything the sheet shows, as JSON:
/// `{ state, problem, url, urls, address, qrPath, qrSize, expiresAt, ended,
///    accepts, receiveDir, keptOut, files, activity }`.
pub fn json() -> Value {
    with_slot(|slot| {
        let status = slot.share.as_ref().map(WebShare::status);
        let state = match (&status, slot.starting) {
            (_, true) => "starting",
            (Some(s), _) if s.ended.is_some() => "ended",
            (Some(_), _) => "live",
            (None, _) if !slot.problem.is_empty() => "failed",
            (None, _) => "idle",
        };
        let Some(status) = status else {
            return json!({ "state": state, "problem": slot.problem });
        };
        let address = slot.address.min(status.urls.len().saturating_sub(1));
        let url = status.urls.get(address).cloned().unwrap_or_default();
        if slot.code.as_ref().is_none_or(|(shown, _)| *shown != url) {
            slot.code = match qr::encode(&url) {
                Ok(code) => Some((url.clone(), code)),
                Err(e) => {
                    tracing::error!(error = %e, "can't encode the share link");
                    None
                }
            };
        }
        let (qr_path, qr_size) =
            slot.code.as_ref().map_or((String::new(), 0), |(_, c)| (c.path.clone(), c.size));
        let receive_dir = slot.receive_dir.as_ref().map(|d| d.display().to_string()).unwrap_or_default();
        status_json(&status, state, &url, address, (&qr_path, qr_size), &receive_dir, slot.kept_out)
    })
}

fn status_json(
    status: &WebShareStatus,
    state: &str,
    url: &str,
    address: usize,
    (qr_path, qr_size): (&str, usize),
    receive_dir: &str,
    kept_out: bool,
) -> Value {
    let expires_at = status.expires_at.duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as f64;
    let ended = match status.ended {
        Some(Ended::Expired) => "expired",
        Some(Ended::Stopped) => "stopped",
        None => "",
    };
    let files: Vec<Value> = status.files.iter().map(offered_json).collect();
    let activity: Vec<Value> = status.activity.iter().map(activity_json).collect();
    let rejected: Vec<Value> = status.rejected.iter().map(rejected_json).collect();
    json!({
        "state": state,
        "problem": "",
        "url": url,
        "urls": status.urls,
        "address": address,
        "qrPath": qr_path,
        "qrSize": qr_size,
        "expiresAt": expires_at,
        "ended": ended,
        "accepts": status.accepts_uploads,
        "receiveDir": receive_dir,
        "keptOut": kept_out,
        "files": files,
        "activity": activity,
        "rejected": rejected,
    })
}

/// One shared item: `kind` "file", "folder" (with `count`, its files) or "text".
fn offered_json(f: &OfferedFile) -> Value {
    let (kind, count) = match f.kind {
        OfferedKind::File => ("file", 0),
        OfferedKind::Folder { files } => ("folder", files),
        OfferedKind::Text(_) => ("text", 0),
    };
    json!({ "id": f.id, "name": f.name, "size": f.size, "kind": kind, "count": count })
}

/// Something picked that isn't shared: `{ name, why }`, `why` "tooMany" or
/// "unreadable".
fn rejected_json(r: &Rejected) -> Value {
    let name =
        r.path.file_name().map_or_else(|| r.path.display().to_string(), |n| n.to_string_lossy().into_owned());
    json!({
        "name": name,
        "why": match r.why {
            NotOffered::TooMany => "tooMany",
            NotOffered::Unreadable => "unreadable",
        },
    })
}

fn activity_json(a: &Activity) -> Value {
    json!({
        // A string: QML numbers lose precision past 2^53, and ids are opaque.
        "id": a.id.to_string(),
        "way": match a.way {
            Way::ToBrowser => "out",
            Way::FromBrowser => "in",
        },
        "name": a.name,
        "peer": a.peer.to_string(),
        "done": a.done,
        "total": a.total,
        "state": match a.state {
            ActivityState::Running => "running",
            ActivityState::Done => "done",
            ActivityState::Failed => "failed",
        },
        "saved": a.saved.is_some(),
    })
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn the_sheet_reads_files_and_transfers() {
        let status = WebShareStatus {
            urls: vec!["http://192.168.1.2:5000/t/".into(), "http://10.0.0.4:5000/t/".into()],
            expires_at: UNIX_EPOCH + Duration::from_secs(1_000),
            files: vec![
                OfferedFile {
                    id: 3,
                    name: "a.pdf".into(),
                    size: 12,
                    path: "a.pdf".into(),
                    kind: OfferedKind::File,
                },
                OfferedFile {
                    id: 4,
                    name: "Trip.zip".into(),
                    size: 900,
                    path: "Trip".into(),
                    kind: OfferedKind::Folder { files: 7 },
                },
                OfferedFile {
                    id: 5,
                    name: "Door code".into(),
                    size: 14,
                    path: PathBuf::new(),
                    kind: OfferedKind::Text("Door code 1234".into()),
                },
            ],
            accepts_uploads: true,
            activity: vec![Activity {
                id: u64::MAX,
                way: Way::FromBrowser,
                name: "b.jpg".into(),
                peer: "192.168.1.9".parse().unwrap(),
                done: 5,
                total: 10,
                state: ActivityState::Running,
                saved: None,
            }],
            ended: Some(Ended::Expired),
            rejected: vec![Rejected {
                path: PathBuf::from("/home/bee/Everything"),
                why: NotOffered::TooMany,
            }],
        };
        let v = status_json(
            &status,
            "ended",
            &status.urls[1],
            1,
            ("M0 0h1v1h-1z", 21),
            "/home/bee/Downloads",
            true,
        );
        assert_eq!(v["state"], "ended");
        assert_eq!(v["ended"], "expired");
        assert_eq!(v["url"], "http://10.0.0.4:5000/t/");
        assert_eq!(v["expiresAt"], 1_000_000.0);
        assert_eq!(v["files"][0]["name"], "a.pdf");
        assert_eq!(v["files"][0]["kind"], "file");
        assert_eq!(
            (v["files"][1]["kind"].as_str(), v["files"][1]["count"].as_u64()),
            (Some("folder"), Some(7))
        );
        assert_eq!(v["files"][2]["kind"], "text");
        assert_eq!(v["activity"][0]["id"], u64::MAX.to_string());
        assert_eq!(v["activity"][0]["way"], "in");
        assert_eq!(v["activity"][0]["state"], "running");
        assert_eq!(v["activity"][0]["saved"], false);
        assert_eq!(v["receiveDir"], "/home/bee/Downloads");
        assert_eq!(v["qrSize"], 21);
        assert_eq!(v["keptOut"], true);
        assert_eq!(v["rejected"][0]["name"], "Everything");
        assert_eq!(v["rejected"][0]["why"], "tooMany");
    }

    #[test]
    fn share_again_keeps_files_folders_and_text() {
        let offered = vec![
            OfferedFile {
                id: 1,
                name: "a.pdf".into(),
                size: 1,
                path: "a.pdf".into(),
                kind: OfferedKind::File,
            },
            OfferedFile {
                id: 2,
                name: "x".into(),
                size: 1,
                path: PathBuf::new(),
                kind: OfferedKind::Text("x".into()),
            },
            OfferedFile {
                id: 3,
                name: "Trip.zip".into(),
                size: 1,
                path: "Trip".into(),
                kind: OfferedKind::Folder { files: 1 },
            },
        ];
        let (files, texts) = split_offered(offered);
        assert_eq!(files, [PathBuf::from("a.pdf"), PathBuf::from("Trip")]);
        assert_eq!(texts, ["x"]);
    }

    #[test]
    fn public_networks_and_a_closed_firewall_keep_devices_out() {
        let open = FirewallView { on: true, allowed: true, blocked: false };
        assert!(!kept_out(&[true], Some(open)));
        assert!(kept_out(&[true, false], Some(open)), "a Public network");
        assert!(
            kept_out(&[true], Some(FirewallView { allowed: false, ..open })),
            "no rule, as for a portable copy"
        );
        assert!(kept_out(&[true], Some(FirewallView { blocked: true, ..open })), "a blocking rule");
        assert!(!kept_out(&[true], Some(FirewallView { on: false, allowed: false, blocked: false })));
        assert!(!kept_out(&[], None), "what can't be read says nothing");
    }
}
