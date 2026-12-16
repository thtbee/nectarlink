// SPDX-License-Identifier: GPL-3.0-or-later
//! LAN FTP/FTPS folder sharing (#1362): desktop controller around
//! [`nectarlink_core::ftp::FtpServer`].
//!
//! Off by default and never auto-started on launch. Stops cleanly when turned
//! off, after 30 minutes of inactivity, or when NectarLink quits.

use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use nectarlink_core::{
    StorageFtpInfo,
    ftp::{
        DEFAULT_IDLE_TIMEOUT, DEFAULT_MAX_SESSION_UPLOAD_BYTES, DEFAULT_MAX_TOTAL_UPLOAD_BYTES,
        DEFAULT_MAX_UPLOAD_BYTES, DEFAULT_PASSIVE_PORT_END, DEFAULT_PASSIVE_PORT_START,
        DEFAULT_SERVER_IDLE_TIMEOUT, FtpConfig, FtpEnded, FtpFolder, FtpServer, FtpStartError, FtpStatus,
        FtpTlsStore, format_cert_fingerprint, sanitize_folders,
    },
};
use serde_json::{Value, json};

use crate::{
    core_host, qr,
    settings::{self, FtpShareFolder},
    state::Changes,
};

#[derive(Default)]
struct Slot {
    server: Option<Arc<FtpServer>>,
    generation: u64,
    starting: bool,
    /// Why the last start failed: "noFolders", "noNetwork", or "other".
    problem: &'static str,
    /// Why the last running server stopped on its own: "idle", or "".
    ended_reason: &'static str,
    /// Which of the PC's LAN addresses is shown in the QR code and URL.
    address: usize,
    /// Cached QR code for the currently displayed URL.
    code: Option<(String, qr::QrPath)>,
    /// Whether Windows Firewall or a Public network may block other devices.
    kept_out: bool,
}

static SLOT: Mutex<Option<Slot>> = Mutex::new(None);

fn with_slot<T>(f: impl FnOnce(&mut Slot) -> T) -> T {
    let mut guard = SLOT.lock().unwrap_or_else(|e| e.into_inner());
    f(guard.get_or_insert_with(Slot::default))
}

/// Never locks `SLOT`: `FtpServer` invokes this synchronously from mutators
/// (`rotate_credentials`, `set_require_tls`, `update_folders`, etc.). Idle-ended
/// servers are synced lazily inside `json()` and `storage_ftp_info()`, matching
/// `web_share.rs`.
fn changed() {
    if core_host::try_data_dir().is_some() {
        core_host::host().hub.changed(Changes::FTP_SHARE);
    }
}

/// Clears a server that ended on its own (e.g. idle timeout) and returns it to
/// be dropped outside `SLOT`.
fn sync_ended(slot: &mut Slot) -> Option<Arc<FtpServer>> {
    let status = slot.server.as_ref()?.status();
    if !status.running {
        slot.ended_reason = match status.ended {
            Some(FtpEnded::IdleTimeout) => "idle",
            _ => "",
        };
        slot.code = None;
        return slot.server.take();
    }
    None
}

fn to_core_folders(folders: &[FtpShareFolder]) -> Vec<FtpFolder> {
    sanitize_folders(
        folders
            .iter()
            .map(|f| FtpFolder { name: f.name.clone(), path: PathBuf::from(&f.path), writable: f.writable })
            .collect(),
    )
}

/// Starts the LAN FTP/FTPS server with the user's configured folders and
/// security preferences.
pub fn start() {
    let configured = settings::ftp_folders();
    if configured.is_empty() {
        with_slot(|slot| {
            slot.starting = false;
            slot.problem = "noFolders";
            slot.ended_reason = "";
        });
        changed();
        return;
    }

    let (generation, previous) = with_slot(|slot| {
        let previous = slot.server.take();
        slot.generation += 1;
        slot.starting = true;
        slot.problem = "";
        slot.ended_reason = "";
        slot.address = 0;
        slot.code = None;
        slot.kept_out = false;
        (slot.generation, previous)
    });
    drop(previous);
    changed();

    let data_dir = core_host::try_data_dir();
    let tls_store = data_dir.as_ref().map(|dir| FtpTlsStore {
        path: dir.join("ftp-tls.enc"),
        protector: nectarlink_core::default_protector(),
    });
    let blocked_paths = data_dir.map(std::path::Path::to_path_buf).into_iter().collect();

    let network_interface = {
        let iface = settings::network_interface();
        (!iface.is_empty()).then_some(iface)
    };

    let config = FtpConfig {
        folders: to_core_folders(&configured),
        port: settings::ftp_port(),
        fallback_ephemeral_port: true,
        passive_port_range: (DEFAULT_PASSIVE_PORT_START, DEFAULT_PASSIVE_PORT_END),
        require_tls: settings::ftp_require_tls(),
        only_paired_ips: settings::ftp_only_paired_ips(),
        allowed_ips: Some(Arc::new(core_host::paired_lan_ips)),
        idle_timeout: DEFAULT_IDLE_TIMEOUT,
        server_idle_timeout: Some(DEFAULT_SERVER_IDLE_TIMEOUT),
        max_upload_bytes: DEFAULT_MAX_UPLOAD_BYTES,
        max_session_upload_bytes: DEFAULT_MAX_SESSION_UPLOAD_BYTES,
        max_total_upload_bytes: DEFAULT_MAX_TOTAL_UPLOAD_BYTES,
        tls_store,
        blocked_paths,
        network_interface,
        bind_addresses: None,
    };

    core_host::spawn(async move {
        let (started, kept_out) = tokio::join!(
            FtpServer::start(config, Arc::new(changed)),
            tokio::task::spawn_blocking(may_be_kept_out)
        );
        let unused = with_slot(|slot| {
            if slot.generation != generation {
                return started.ok().map(Arc::new);
            }
            slot.starting = false;
            slot.kept_out = kept_out.unwrap_or(false);
            match started {
                Ok(server) => slot.server.replace(Arc::new(server)),
                Err(FtpStartError::NoNetwork) => {
                    slot.problem = "noNetwork";
                    None
                }
                Err(FtpStartError::Io(e)) => {
                    tracing::warn!(error = %e, "can't start LAN FTP server");
                    slot.problem = "other";
                    None
                }
                Err(FtpStartError::Tls(e)) => {
                    tracing::warn!(error = %e, "can't set up TLS for LAN FTP server");
                    slot.problem = "other";
                    None
                }
            }
        });
        drop(unused);
        changed();
    });
}

/// Stops the LAN FTP/FTPS server and drops all active connections.
pub fn stop() {
    let server = with_slot(|slot| {
        slot.generation += 1;
        slot.starting = false;
        slot.problem = "";
        slot.ended_reason = "";
        slot.code = None;
        slot.server.take()
    });
    if let Some(server) = server {
        server.stop();
        drop(server);
    }
    changed();
}

/// Rotates per-session credentials and FTPS certificate and disconnects
/// existing FTP sessions. No-op when the FTP server is not running.
pub fn rotate_credentials() {
    let server = with_slot(|slot| {
        let server = slot.server.clone();
        if server.is_some() {
            slot.code = None;
        }
        server
    });
    if let Some(server) = server {
        server.rotate_credentials();
    }
}

/// Selects which LAN interface address to display in the UI and QR code.
pub fn use_address(index: usize) {
    with_slot(|slot| {
        slot.address = index;
        slot.code = None;
    });
    changed();
}

/// Adds a local PC folder to the shared list (read-only by default).
/// Rejects NectarLink's own `data_dir` (and subdirectories inside it) so
/// identity keys and encrypted caches are never exposed directly.
pub fn add_folder(path: PathBuf) {
    if !is_usable_folder(&path) {
        return;
    }
    let data_dir = core_host::try_data_dir();
    if is_blocked_folder(&path, data_dir) {
        tracing::warn!("refused to share NectarLink data directory over FTP");
        return;
    }
    let path_str = path.to_string_lossy().into_owned();
    let mut folders = settings::ftp_folders();
    if folders.iter().any(|f| same_folder_path(&f.path, &path_str)) {
        return;
    }
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .filter(|n| !n.trim().is_empty())
        .unwrap_or_else(|| "Folder".into());
    folders.push(FtpShareFolder { name, path: path_str, writable: false });
    apply_folders(folders);
}

/// Removes the folder at `index` from the shared list.
pub fn remove_folder(index: usize) {
    let mut folders = settings::ftp_folders();
    if index >= folders.len() {
        return;
    }
    folders.remove(index);
    let empty = folders.is_empty();
    apply_folders(folders);
    if empty {
        stop();
    }
}

/// Toggles write access (`writable`) for the shared folder at `index`.
pub fn set_folder_writable(index: usize, writable: bool) {
    let mut folders = settings::ftp_folders();
    let Some(folder) = folders.get_mut(index) else {
        return;
    };
    if folder.writable == writable {
        return;
    }
    folder.writable = writable;
    apply_folders(folders);
}

/// Updates whether Explicit FTPS encryption is required.
pub fn set_require_tls(on: bool) {
    settings::set_ftp_require_tls(on);
    persist();
    let server = with_slot(|slot| {
        if slot.server.is_some() {
            slot.code = None;
        }
        slot.server.clone()
    });
    if let Some(server) = server {
        server.set_require_tls(on);
    } else {
        changed();
    }
}

/// Updates whether connections are restricted to paired phones' current IPs.
pub fn set_only_paired_ips(on: bool) {
    settings::set_ftp_only_paired_ips(on);
    persist();
    let server = with_slot(|slot| slot.server.clone());
    if let Some(server) = server {
        server.set_only_paired_ips(on);
    } else {
        changed();
    }
}

/// Returns the active session's FTP/FTPS details for a paired phone asking
/// over the encrypted QUIC channel (`storage.ftp_info`).
pub fn storage_ftp_info() -> Option<StorageFtpInfo> {
    let (info, ended) = with_slot(|slot| {
        let ended = sync_ended(slot);
        let Some(server) = slot.server.as_ref() else {
            return (None, ended);
        };
        let status = server.status();
        if !status.running || status.addresses.is_empty() {
            return (None, ended);
        }
        (
            Some(StorageFtpInfo {
                hosts: status.addresses.iter().map(ToString::to_string).collect(),
                port: status.port,
                username: status.username,
                password: status.password,
                urls: status.urls,
                require_tls: status.require_tls,
                cert_fingerprint: status.cert_fingerprint,
                passive_start: status.passive_port_range.0,
                passive_end: status.passive_port_range.1,
                folders: status.folders.into_iter().map(|f| f.name).collect(),
            }),
            ended,
        )
    });
    drop(ended);
    info
}

/// Serializes everything Settings › Files displays for LAN FTP sharing.
pub fn json() -> Value {
    let configured = settings::ftp_folders();
    let require_tls = settings::ftp_require_tls();
    let only_paired_ips = settings::ftp_only_paired_ips();

    let folders_json: Vec<Value> = configured
        .iter()
        .enumerate()
        .map(|(idx, f)| {
            json!({
                "index": idx,
                "name": f.name,
                "path": f.path,
                "writable": f.writable,
            })
        })
        .collect();

    let (value, ended) = with_slot(|slot| {
        let ended = sync_ended(slot);
        let status: Option<FtpStatus> = slot.server.as_ref().map(|s| s.status()).filter(|s| s.running);
        let running = status.is_some();
        let Some(status) = status else {
            return (
                json!({
                    "running": false,
                    "starting": slot.starting,
                    "problem": slot.problem,
                    "endedReason": slot.ended_reason,
                    "requireTls": require_tls,
                    "onlyPairedIps": only_paired_ips,
                    "folders": folders_json,
                    "urls": [],
                    "url": "",
                    "host": "",
                    "port": settings::ftp_port(),
                    "passiveStart": DEFAULT_PASSIVE_PORT_START,
                    "passiveEnd": DEFAULT_PASSIVE_PORT_END,
                    "username": "",
                    "password": "",
                    "certFingerprint": "",
                    "certFingerprintFormatted": "",
                    "address": 0,
                    "qrPath": "",
                    "qrSize": 0,
                    "keptOut": false,
                    "activeConnections": 0,
                    "tlsReuseRejected": false,
                }),
                ended,
            );
        };

        let address = slot.address.min(status.urls.len().saturating_sub(1));
        let url = status.urls.get(address).cloned().unwrap_or_default();
        let host = status.addresses.get(address).map(ToString::to_string).unwrap_or_default();
        if !url.is_empty() && slot.code.as_ref().is_none_or(|(shown, _)| *shown != url) {
            slot.code = match qr::encode(&url) {
                Ok(code) => Some((url.clone(), code)),
                Err(e) => {
                    tracing::error!(error = %e, "can't encode FTP link QR code");
                    None
                }
            };
        }
        let (qr_path, qr_size) =
            slot.code.as_ref().map_or((String::new(), 0), |(_, c)| (c.path.clone(), c.size));
        let cert_fingerprint_formatted = format_cert_fingerprint(&status.cert_fingerprint);

        (
            json!({
                "running": running,
                "starting": false,
                "problem": "",
                "endedReason": "",
                "requireTls": status.require_tls,
                "onlyPairedIps": status.only_paired_ips,
                "folders": folders_json,
                "urls": status.urls,
                "url": url,
                "host": host,
                "port": status.port,
                "passiveStart": status.passive_port_range.0,
                "passiveEnd": status.passive_port_range.1,
                "username": status.username,
                "password": status.password,
                "certFingerprint": status.cert_fingerprint,
                "certFingerprintFormatted": cert_fingerprint_formatted,
                "address": address,
                "qrPath": qr_path,
                "qrSize": qr_size,
                "keptOut": slot.kept_out,
                "activeConnections": status.active_connections,
                "tlsReuseRejected": status.tls_reuse_rejections > 0,
            }),
            ended,
        )
    });
    drop(ended);
    value
}

fn apply_folders(folders: Vec<FtpShareFolder>) {
    let core_folders = to_core_folders(&folders);
    settings::set_ftp_folders(folders);
    persist();
    let server = with_slot(|slot| {
        if slot.problem == "noFolders" && !core_folders.is_empty() {
            slot.problem = "";
        }
        slot.server.clone()
    });
    if let Some(server) = server {
        server.update_folders(core_folders);
    } else {
        changed();
    }
}

fn persist() {
    if let Some(dir) = core_host::try_data_dir() {
        settings::persist_ftp_settings(dir);
    }
}

fn is_usable_folder(path: &Path) -> bool {
    std::fs::metadata(path).is_ok_and(|m| m.is_dir())
}

fn is_blocked_folder(path: &Path, data_dir: Option<&Path>) -> bool {
    let Some(data_dir) = data_dir else {
        return false;
    };
    let Ok(canon_path) = std::fs::canonicalize(path) else {
        return false;
    };
    let Ok(canon_data) = std::fs::canonicalize(data_dir) else {
        return false;
    };
    canon_path.starts_with(&canon_data)
}

fn same_folder_path(a: &str, b: &str) -> bool {
    #[cfg(windows)]
    {
        a.eq_ignore_ascii_case(b)
    }
    #[cfg(not(windows))]
    {
        a == b
    }
}

/// Checks whether Windows Firewall or a Public network profile may prevent
/// phones from reaching the LAN FTP listener (same logic as `web_share.rs`).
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

#[derive(Debug, Clone, Copy)]
#[cfg_attr(not(windows), allow(dead_code))]
struct FirewallView {
    on: bool,
    allowed: bool,
    blocked: bool,
}

#[cfg_attr(not(windows), allow(dead_code))]
fn kept_out(trusted: &[bool], firewall: Option<FirewallView>) -> bool {
    let public = trusted.iter().any(|t| !t);
    let shut = firewall.is_some_and(|f| f.on && (f.blocked || !f.allowed));
    public || shut
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn firewall_and_public_network_check_matches_web_share() {
        let open = FirewallView { on: true, allowed: true, blocked: false };
        assert!(!kept_out(&[true], Some(open)));
        assert!(kept_out(&[false], Some(open)));
        assert!(kept_out(&[true], Some(FirewallView { allowed: false, ..open })));
        assert!(kept_out(&[true], Some(FirewallView { blocked: true, ..open })));
        assert!(!kept_out(&[true], Some(FirewallView { on: false, allowed: false, blocked: false })));
    }

    #[test]
    fn data_dir_and_subdirectories_are_blocked_from_sharing() {
        let dir = tempfile::tempdir().unwrap();
        let data_dir = dir.path().join("nectarlink-data");
        let nested = data_dir.join("cache");
        let sibling = dir.path().join("Photos");
        std::fs::create_dir_all(&nested).unwrap();
        std::fs::create_dir_all(&sibling).unwrap();

        assert!(is_blocked_folder(&data_dir, Some(&data_dir)));
        assert!(is_blocked_folder(&nested, Some(&data_dir)));
        assert!(!is_blocked_folder(&sibling, Some(&data_dir)));
        assert!(!is_blocked_folder(&sibling, None));
    }

    #[tokio::test]
    async fn live_revocation_mutators_do_not_deadlock_while_running() {
        let dir = tempfile::tempdir().unwrap();
        let shared = dir.path().join("Shared");
        std::fs::create_dir_all(&shared).unwrap();

        let cfg = FtpConfig {
            folders: vec![FtpFolder { name: "Shared".into(), path: shared.clone(), writable: true }],
            port: 0,
            fallback_ephemeral_port: true,
            passive_port_range: (0, 0),
            require_tls: true,
            only_paired_ips: false,
            allowed_ips: None,
            idle_timeout: DEFAULT_IDLE_TIMEOUT,
            server_idle_timeout: None,
            max_upload_bytes: DEFAULT_MAX_UPLOAD_BYTES,
            max_session_upload_bytes: DEFAULT_MAX_SESSION_UPLOAD_BYTES,
            max_total_upload_bytes: DEFAULT_MAX_TOTAL_UPLOAD_BYTES,
            tls_store: None,
            blocked_paths: Vec::new(),
            network_interface: None,
            bind_addresses: Some(vec![std::net::Ipv4Addr::LOCALHOST]),
        };
        let server = Arc::new(FtpServer::start(cfg, Arc::new(changed)).await.unwrap());
        let initial = server.status();
        with_slot(|slot| {
            slot.server = Some(server.clone());
            slot.starting = false;
            slot.problem = "";
            slot.ended_reason = "";
        });

        // None of these live-mutation calls may deadlock on SLOT even though
        // FtpServer synchronously invokes `changed()` inside them.
        // Password rotates immediately in memory; cert regeneration runs asynchronously off-thread (N7).
        rotate_credentials();
        let after_rotate = server.status();
        assert_ne!(after_rotate.password, initial.password);
        let mut cert_rotated = false;
        for _ in 0..200 {
            if server.status().cert_fingerprint != initial.cert_fingerprint {
                cert_rotated = true;
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        assert!(cert_rotated, "FTPS certificate must finish rotating asynchronously");

        set_require_tls(false);
        assert!(!server.status().require_tls);
        set_require_tls(true);
        assert!(server.status().require_tls);

        set_only_paired_ips(true);
        assert!(server.status().only_paired_ips);

        apply_folders(vec![FtpShareFolder {
            name: "Shared".into(),
            path: shared.to_string_lossy().into_owned(),
            writable: false,
        }]);
        assert!(!server.status().folders[0].writable);

        let snap = json();
        assert_eq!(snap["running"], true);
        assert!(!snap["certFingerprintFormatted"].as_str().unwrap_or("").is_empty());

        stop();
        assert!(!server.status().running);

        // Restore global defaults after testing.
        settings::set_ftp_require_tls(true);
        settings::set_ftp_only_paired_ips(true);
        settings::set_ftp_folders(Vec::new());
    }
}
