// SPDX-License-Identifier: GPL-3.0-or-later
//! Share by QR code (#1229): this PC's side of
//! [`nectarlink_core::web_share`]. A phone or computer on the same network,
//! with no NectarLink on it, scans the code and takes the files picked here
//! in its browser, or sends files back into the received-files folder.
//!
//! One share at a time. It runs while its sheet is open: closing the sheet
//! stops it, and it ends by itself after ten minutes unless given more time.

use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
    time::UNIX_EPOCH,
};

use nectarlink_core::web_share::{
    Activity, ActivityState, Ended, PageText, StartError, Way, WebShare, WebShareConfig, WebShareStatus,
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
        ended: tr!("WebShare", "This share has ended. Ask for a new QR code."),
    }
}

/// Starts sharing `files` (and taking files sent back, when `receive`),
/// replacing any share already running.
pub fn start(files: Vec<PathBuf>, receive: bool) {
    let receive_dir = receive.then(core_host::downloads_dir);
    let generation = with_slot(|slot| {
        slot.share = None;
        slot.receive_dir = receive_dir.clone();
        slot.generation += 1;
        slot.starting = true;
        slot.problem = "";
        slot.address = 0;
        slot.code = None;
        slot.generation
    });
    changed();
    let config = WebShareConfig { files, receive_dir, text: page_text(), port: 0 };
    core_host::spawn(async move {
        let started = WebShare::start(config, Arc::new(changed)).await;
        with_slot(|slot| {
            if slot.generation != generation {
                return; // stopped or restarted meanwhile; dropping it ends it
            }
            slot.starting = false;
            match started {
                Ok(share) => slot.share = Some(share),
                Err(StartError::NoNetwork) => slot.problem = "noNetwork",
                Err(StartError::Io(e)) => {
                    tracing::warn!(error = %e, "can't start sharing by QR code");
                    slot.problem = "other";
                }
            }
        });
        changed();
    });
}

/// Starts a new link with the files and choice of the one that ended.
pub fn restart() {
    let previous = with_slot(|slot| {
        let share = slot.share.as_ref()?;
        let files = share.status().files.into_iter().map(|f| f.path).collect::<Vec<_>>();
        Some((files, slot.receive_dir.is_some()))
    });
    if let Some((files, receive)) = previous {
        start(files, receive);
    }
}

/// Offers more files on the running share.
pub fn add_files(files: Vec<PathBuf>) {
    with_slot(|slot| {
        if let Some(share) = &slot.share {
            share.add_files(&files);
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
///    accepts, receiveDir, files, activity }`.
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
        status_json(&status, state, &url, address, (&qr_path, qr_size), &receive_dir)
    })
}

fn status_json(
    status: &WebShareStatus,
    state: &str,
    url: &str,
    address: usize,
    (qr_path, qr_size): (&str, usize),
    receive_dir: &str,
) -> Value {
    let expires_at = status.expires_at.duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as f64;
    let ended = match status.ended {
        Some(Ended::Expired) => "expired",
        Some(Ended::Stopped) => "stopped",
        None => "",
    };
    let files: Vec<Value> =
        status.files.iter().map(|f| json!({ "id": f.id, "name": f.name, "size": f.size })).collect();
    let activity: Vec<Value> = status.activity.iter().map(activity_json).collect();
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
        "files": files,
        "activity": activity,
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

    use nectarlink_core::web_share::OfferedFile;

    use super::*;

    #[test]
    fn the_sheet_reads_files_and_transfers() {
        let status = WebShareStatus {
            urls: vec!["http://192.168.1.2:5000/t/".into(), "http://10.0.0.4:5000/t/".into()],
            expires_at: UNIX_EPOCH + Duration::from_secs(1_000),
            files: vec![OfferedFile { id: 3, name: "a.pdf".into(), size: 12, path: "a.pdf".into() }],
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
        };
        let v =
            status_json(&status, "ended", &status.urls[1], 1, ("M0 0h1v1h-1z", 21), "/home/bee/Downloads");
        assert_eq!(v["state"], "ended");
        assert_eq!(v["ended"], "expired");
        assert_eq!(v["url"], "http://10.0.0.4:5000/t/");
        assert_eq!(v["expiresAt"], 1_000_000.0);
        assert_eq!(v["files"][0]["name"], "a.pdf");
        assert_eq!(v["activity"][0]["id"], u64::MAX.to_string());
        assert_eq!(v["activity"][0]["way"], "in");
        assert_eq!(v["activity"][0]["state"], "running");
        assert_eq!(v["activity"][0]["saved"], false);
        assert_eq!(v["receiveDir"], "/home/bee/Downloads");
        assert_eq!(v["qrSize"], 21);
    }
}
