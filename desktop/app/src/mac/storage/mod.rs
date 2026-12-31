// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! macOS on-demand phone storage mount (`~/Nectarlink/<Phone name>`) via a
//! local loopback WebDAV server mounted into Finder with `/sbin/mount_webdav`.
//!
//! Zero third-party kernel extensions (no macFUSE required): every Mac with
//! built-in WebDAV client (`NetFS`) can browse, read, write, rename, and delete
//! files on paired phones directly in Finder.

#![allow(unsafe_code)]

use std::{
    collections::{HashMap, HashSet},
    ffi::{CString, c_char, c_void},
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Arc, Mutex, MutexGuard, OnceLock,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};

use nectarlink_core::{DeviceId, LinkState, NodeEvent, StorageEntry};

use crate::{
    core_host,
    state::{Changes, CoreStatus},
    storage::{
        PhoneVersion, Versions, base_sync_dir, find_named, folder_names, forget_versions, in_trash,
        sanitize_folder_name, versions_of,
    },
};

/// How long a listing is used again. The phone says when a folder it listed
/// lately changes, and what's changed from here is dropped at once.
const DIR_CACHE_TTL: Duration = Duration::from_secs(15);
/// The most listings kept: a search through the whole phone keeps no more.
const MAX_CACHED_DIRS: usize = 64;
const MOUNT_RETRY_AFTER: Duration = Duration::from_secs(30);
const STREAM_READ_CHUNK_BYTES: usize = 64 * 1024;
const MAX_HEADER_BYTES: usize = 64 * 1024;
const MAX_CONTROL_BODY_BYTES: usize = 1024 * 1024;
const MAX_PUT_BODY_BYTES: u64 = 16 * 1024 * 1024 * 1024;
const MAX_CONNECTIONS: usize = 32;
/// Connections that haven't logged in yet are counted apart, so they can't
/// take Finder's places, and get this long for their first request.
const MAX_NEW_CONNECTIONS: usize = 16;
const LOGIN_TIMEOUT: Duration = Duration::from_secs(5);
const CONN_IO_TIMEOUT: Duration = Duration::from_secs(30);
/// How long **Open** waits for a folder that has to be mounted again.
const OPEN_WAIT: Duration = Duration::from_secs(10);

static SHUTTING_DOWN: AtomicBool = AtomicBool::new(false);
static MAC_RECONCILING: Mutex<()> = Mutex::new(());
/// A sync waits for the one before it. It looks at the devices only once it starts, so it does
/// for every change until then, and the last one always counts.
static SYNC_WAITS: AtomicBool = AtomicBool::new(false);
static MOUNTS: OnceLock<Mutex<HashMap<DeviceId, Arc<MountedDevice>>>> = OnceLock::new();
static LINK_ONLINE: Mutex<Option<HashMap<DeviceId, bool>>> = Mutex::new(None);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn mounts() -> MutexGuard<'static, HashMap<DeviceId, Arc<MountedDevice>>> {
    lock(MOUNTS.get_or_init(|| Mutex::new(HashMap::new())))
}

fn get_mounted_device(device: &DeviceId) -> Option<Arc<MountedDevice>> {
    mounts().get(device).cloned()
}

pub fn mounted_path_for(device: &DeviceId) -> Option<PathBuf> {
    get_mounted_device(device).filter(|m| !m.is_dead()).map(|m| m.mount_path.clone())
}

/// Mounts a phone's folder again when it was ejected or its first mount
/// failed, and waits a moment for it. Blocks: call it off the main thread.
pub fn bring_back(device: DeviceId) {
    let away = |m: &Arc<MountedDevice>| m.is_dead() || m.is_ejected();
    let Some(mounted) = get_mounted_device(&device).filter(away) else { return };
    // What the next sync takes for a folder to mount again.
    mounted.wanted_back.store(true, Ordering::Release);
    drop(mounted);
    sync();
    let deadline = Instant::now() + OPEN_WAIT;
    while Instant::now() < deadline {
        if get_mounted_device(&device).is_some_and(|m| m.is_there()) {
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn online_changed(device: DeviceId, online: bool) -> bool {
    let mut links = lock(&LINK_ONLINE);
    links.get_or_insert_with(HashMap::new).insert(device, online) != Some(online)
}

#[derive(Default)]
struct DirCache {
    dirs: HashMap<String, (Instant, Arc<Vec<StorageEntry>>)>,
    /// Which versions of the phone's files were read and saved here. Kept when listings go.
    versions: Arc<Mutex<Versions>>,
    /// The phone they're of.
    device: Option<DeviceId>,
}

impl DirCache {
    fn get_dir(&mut self, dir_rel: &str) -> Option<Arc<Vec<StorageEntry>>> {
        if let Some((fetched_at, entries)) = self.dirs.get(dir_rel)
            && fetched_at.elapsed() < DIR_CACHE_TTL
        {
            return Some(entries.clone());
        }
        self.dirs.remove(dir_rel);
        None
    }

    fn insert_dir(&mut self, dir_rel: String, entries: Arc<Vec<StorageEntry>>) {
        self.dirs.retain(|_, (fetched_at, _)| fetched_at.elapsed() < DIR_CACHE_TTL);
        while self.dirs.len() >= MAX_CACHED_DIRS {
            let oldest = self.dirs.iter().min_by_key(|(_, (at, _))| *at).map(|(dir, _)| dir.clone());
            let Some(oldest) = oldest else { break };
            self.dirs.remove(&oldest);
        }
        self.dirs.insert(dir_rel, (Instant::now(), entries));
    }

    fn invalidate(&mut self, rel_path: &str) {
        let trimmed = rel_path.trim_matches('/');
        if let Some(device) = self.device {
            crate::storage::listing_changed(device, trimmed);
        }
        if trimmed.is_empty() {
            self.dirs.clear();
            return;
        }
        self.dirs.remove(trimmed);
        let prefix = format!("{trimmed}/");
        self.dirs.retain(|k, _| !k.starts_with(&prefix));
        if let Some((parent, _)) = trimmed.rsplit_once('/') {
            self.dirs.remove(parent);
        } else {
            self.dirs.remove("");
        }
    }

    fn clear(&mut self) {
        self.dirs.clear();
    }
}

struct MountedDevice {
    device: DeviceId,
    device_name: String,
    mount_path: PathBuf,
    port: u16,
    auth_user: String,
    auth_pass: String,
    expected_auth: String,
    stop: Arc<AtomicBool>,
    dir_cache: Arc<Mutex<DirCache>>,
    worker: Mutex<Option<JoinHandle<()>>>,
    died_at: Mutex<Option<Instant>>,
    /// When macOS mounted it.
    mounted_at: Mutex<Option<Instant>>,
    /// The phone was connected at the last sync.
    online: AtomicBool,
    /// The user wants it open: mount it again at the next sync.
    wanted_back: AtomicBool,
}

/// Whether a phone's folder is mounted again. One the user ejected, or macOS
/// dropped, comes back when the phone connects, or when it's opened from the
/// app: not at every sync, which would undo the eject at once.
fn mounts_again(gone: bool, just_connected: bool, wanted: bool) -> bool {
    gone && (just_connected || wanted)
}

impl MountedDevice {
    fn is_dead(&self) -> bool {
        lock(&self.died_at).is_some()
    }

    fn is_there(&self) -> bool {
        lock(&self.mounted_at).is_some() && is_webdav_mount(&self.mount_path)
    }

    /// Mounted a while ago, and not there anymore.
    fn is_ejected(&self) -> bool {
        lock(&self.mounted_at).is_some_and(|at| at.elapsed() > Duration::from_secs(3))
            && !is_webdav_mount(&self.mount_path)
    }

    fn retry_due(&self) -> bool {
        lock(&self.died_at).is_some_and(|t| t.elapsed() >= MOUNT_RETRY_AFTER)
    }

    fn invalidate_cache(&self, path: &str) {
        lock(&self.dir_cache).invalidate(path);
    }

    fn clear_cache(&self) {
        lock(&self.dir_cache).clear();
    }

    fn stop_and_join(&self) {
        unmount_path(&self.mount_path);
        self.stop.store(true, Ordering::Release);
        wake_listener(self.port);
        if let Some(handle) = lock(&self.worker).take() {
            let _ = handle.join();
        }
        let _ = fs::remove_dir(&self.mount_path);
    }
}

struct DesiredMount {
    device: DeviceId,
    name: String,
    folder: String,
    online: bool,
}

pub fn start() {
    SHUTTING_DOWN.store(false, Ordering::Release);
    // Copies to a phone that a crash cut short.
    let _ = fs::remove_dir_all(core_host::host().data_dir.join("webdav-stage"));
    core_host::host().hub.subscribe(
        Changes::DEVICES | Changes::STATUS | Changes::CAPABILITIES | Changes::TOGGLES,
        || {
            sync();
            true
        },
    );
    sync();
}

pub fn sync() {
    if SHUTTING_DOWN.load(Ordering::Acquire) || SYNC_WAITS.swap(true, Ordering::AcqRel) {
        return;
    }
    let spawned = std::thread::Builder::new().name("storage-mac-reconcile".into()).spawn(|| {
        let _guard = lock(&MAC_RECONCILING);
        SYNC_WAITS.store(false, Ordering::Release);
        sync_now();
    });
    if spawned.is_err() {
        SYNC_WAITS.store(false, Ordering::Release);
    }
}

/// Mounts and unmounts what the devices and their switches say now. Under [`MAC_RECONCILING`].
fn sync_now() {
    let host = core_host::host();
    let Some(node) = core_host::node() else { return };
    let ready = host.hub.read(|s| matches!(s.status, Some(CoreStatus::Ready { .. })));
    if !ready {
        return;
    }
    let devices = host.hub.read(|s| {
        s.devices
            .iter()
            .map(|d| (d.id, d.info.name.clone(), matches!(d.link, LinkState::Online { .. })))
            .collect::<Vec<_>>()
    });
    let mut folders = folder_names(devices.iter().map(|(id, name, _)| (*id, name.as_str())));
    let mut desired: Vec<DesiredMount> = Vec::new();
    let mut disabled: Vec<(DeviceId, String)> = Vec::new();
    for (id, name, online) in devices {
        // Not being able to read the setting isn't the setting being off: leave
        // the mount and its open files alone.
        let Ok(toggles) = node.device_toggles(id) else {
            tracing::debug!(device = %id.short(), "can't read storage permission; skipping this sync");
            return;
        };
        let enabled = toggles.into_iter().find(|(k, _)| *k == "storage").is_some_and(|(_, on)| on);
        let folder = folders.remove(&id).unwrap_or_else(|| sanitize_folder_name(&name));
        if enabled {
            desired.push(DesiredMount { device: id, name, folder, online });
        } else {
            disabled.push((id, folder));
        }
    }

    reconcile(&desired, &disabled);
}

fn reconcile(desired: &[DesiredMount], disabled: &[(DeviceId, String)]) {
    if SHUTTING_DOWN.load(Ordering::Acquire) {
        return;
    }
    let Some(base) = base_sync_dir() else { return };

    for (id, folder) in disabled {
        unmount_device(*id, Some(folder));
    }

    let desired_ids: HashSet<DeviceId> = desired.iter().map(|d| d.device).collect();
    let stale: Vec<DeviceId> = mounts().keys().filter(|id| !desired_ids.contains(id)).copied().collect();
    for id in stale {
        unmount_device(id, None);
    }

    for DesiredMount { device, name, folder, online } in desired {
        let mount_path = base.join(folder);
        let existing = get_mounted_device(device);
        if let Some(mounted) = existing {
            let unchanged = mounted.mount_path == mount_path && mounted.device_name == *name;
            let just_connected = *online && !mounted.online.swap(*online, Ordering::AcqRel);
            if !*online {
                mounted.online.store(false, Ordering::Release);
            }
            let wanted = mounted.wanted_back.swap(false, Ordering::AcqRel);
            let gone = mounted.is_ejected() || (wanted && mounted.is_dead());
            if unchanged && !mounted.retry_due() && !mounts_again(gone, just_connected, wanted) {
                if *online {
                    mounted.clear_cache();
                }
                continue;
            }
            unmount_device(*device, None);
        } else {
            clear_stale_mount(&mount_path);
        }

        if let Err(e) = fs::create_dir_all(&mount_path) {
            tracing::warn!(error = %e, "can't create the phone storage folder");
            continue;
        }

        let listener = match TcpListener::bind(("127.0.0.1", 0)) {
            Ok(l) => l,
            Err(e) => {
                tracing::warn!(error = %e, "failed to bind local WebDAV listener");
                continue;
            }
        };
        let Ok(addr) = listener.local_addr() else { continue };
        let port = addr.port();
        let (auth_user, auth_pass) = generate_mount_credentials();
        let expected_auth = format_basic_auth(&auth_user, &auth_pass);
        let stop = Arc::new(AtomicBool::new(false));
        let versions = versions_of(*device);
        let dir_cache =
            Arc::new(Mutex::new(DirCache { versions, device: Some(*device), ..DirCache::default() }));
        let mounted = Arc::new(MountedDevice {
            device: *device,
            device_name: name.clone(),
            mount_path: mount_path.clone(),
            port,
            auth_user,
            auth_pass,
            expected_auth,
            stop,
            dir_cache,
            worker: Mutex::new(None),
            died_at: Mutex::new(None),
            mounted_at: Mutex::new(None),
            online: AtomicBool::new(*online),
            wanted_back: AtomicBool::new(false),
        });

        let worker_mount = Arc::clone(&mounted);
        let thread_name = format!("storage-webdav-{}", device.short());
        if let Ok(handle) = std::thread::Builder::new().name(thread_name).spawn(move || {
            serve_and_mount(listener, &worker_mount);
        }) {
            *lock(&mounted.worker) = Some(handle);
            mounts().insert(*device, mounted);
        }
    }
}

fn unmount_device(device: DeviceId, fallback_folder: Option<&str>) {
    let removed = mounts().remove(&device);
    if let Some(mounted) = removed {
        mounted.stop_and_join();
    } else if let Some(folder) = fallback_folder
        && let Some(base) = base_sync_dir()
    {
        let mount_path = base.join(folder);
        clear_stale_mount(&mount_path);
        let _ = fs::remove_dir(&mount_path);
    }
}

pub fn on_event(event: &NodeEvent) {
    match event {
        NodeEvent::DeviceRemoved(device) => {
            let device = *device;
            let _ = std::thread::Builder::new().name("storage-mac-unpair".into()).spawn(move || {
                let _guard = lock(&MAC_RECONCILING);
                unmount_device(device, None);
                forget_versions(device);
            });
        }
        NodeEvent::LinkChanged { device, link } => {
            if online_changed(*device, matches!(link, LinkState::Online { .. })) {
                sync();
            }
        }
        NodeEvent::DeviceAdded(_) | NodeEvent::PeerInfoChanged { .. } | NodeEvent::Capabilities(_) => {
            sync();
        }
        NodeEvent::StorageChanged { device, path } => {
            if let Some(mounted) = get_mounted_device(device) {
                mounted.invalidate_cache(path);
            }
        }
        _ => {}
    }
}

pub fn shutdown() {
    SHUTTING_DOWN.store(true, Ordering::Release);
    let _guard = lock(&MAC_RECONCILING);
    let active: Vec<Arc<MountedDevice>> = mounts().drain().map(|(_, v)| v).collect();
    for mounted in active {
        mounted.stop_and_join();
    }
}

pub fn unregister_all() {
    shutdown();
    if let Some(base) = base_sync_dir() {
        let _ = fs::remove_dir(&base);
    }
}

mod mount;
mod server;
mod webdav;

use mount::*;
use server::*;
use webdav::*;

#[cfg(test)]
mod tests;
