// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Linux on-demand phone storage mount (`~/Nectarlink/<Phone name>`, or in
//! another folder the user chose, see `place.rs`) via the
//! Linux kernel FUSE (`/dev/fuse` + `fusermount3`) protocol, plus GTK3
//! (`~/.config/gtk-3.0/bookmarks`) and KDE/freedesktop (`~/.local/share/user-places.xbel`)
//! file manager sidebar bookmarks.

#![allow(unsafe_code)]

use std::{
    collections::{HashMap, HashSet, VecDeque},
    fs,
    io::Write,
    os::{
        fd::{AsRawFd, FromRawFd, OwnedFd},
        unix::{
            fs::{FileExt, OpenOptionsExt},
            net::UnixStream,
        },
    },
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Arc, Condvar, Mutex, MutexGuard, OnceLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use nectarlink_core::{
    DeviceId, LinkState, NodeEvent, StorageEntry, StorageFetchOptions, StorageSpace, StorageVersion,
};

use crate::core_host;
use crate::state::{Changes, CoreStatus};
use crate::storage::{
    PhoneVersion, Program, Saved, Versions, base_sync_dir, find_named, folder_names, forget_versions,
    name_key, sanitize_folder_name, versions_of,
};

mod abi;
mod bookmarks;
mod kept;
mod mount;
mod place;
mod requests;
mod spool;
mod worker;

use abi::*;
use bookmarks::*;
use kept::*;
use mount::*;
use place::*;
pub use place::{phones_folder, phones_folder_chosen, phones_folder_passed_over, takes_phones};
use requests::*;
use spool::*;
use worker::*;

/// How long a mount that stopped working waits before another try.
const MOUNT_RETRY_AFTER: Duration = Duration::from_secs(30);

const STREAM_READ_CHUNK_BYTES: usize = 64 * 1024;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

struct MountedDevice {
    device_name: String,
    mount_path: PathBuf,
    stop: Arc<AtomicBool>,
    /// Writing to the first ends the worker's wait for a request on the second.
    /// Unmounting alone may not: a folder still in use stays connected.
    wake: (UnixStream, UnixStream),
    fuse_state: Arc<Mutex<FuseState>>,
    /// The state's own: its lock may be taken by a request that this ends.
    link: Arc<Link>,
    /// The phone said a folder changed. Only the mount's thread touches its
    /// state: it clears the cached listings before its next request.
    cache_stale: AtomicBool,
    worker: Mutex<Option<std::thread::JoinHandle<()>>>,
    /// When the mount stopped working on its own: it failed to start, or
    /// something else unmounted it.
    died_at: Mutex<Option<Instant>>,
    /// It never started: the system didn't mount it.
    refused: AtomicBool,
    /// The system mounted it.
    mounted: AtomicBool,
}

impl MountedDevice {
    fn retry_due(&self) -> bool {
        lock(&self.died_at).is_some_and(|at| at.elapsed() >= MOUNT_RETRY_AFTER)
    }

    fn is_dead(&self) -> bool {
        lock(&self.died_at).is_some()
    }

    /// Has a mount that ended be tried again with the next sync.
    fn try_now(&self) {
        let now = Instant::now();
        *lock(&self.died_at) = Some(now.checked_sub(MOUNT_RETRY_AFTER).unwrap_or(now));
    }

    /// Called with each core event: taking the state's lock here would wait
    /// for whatever request the mount is busy with, and that request may be
    /// waiting on the phone's answer, which this event holds up (#948).
    fn invalidate_cache(&self) {
        self.cache_stale.store(true, Ordering::Release);
    }

    /// Ends the mount. Files on their way to the phone get a moment to get
    /// there ([`time_to_save`]); what doesn't is kept on this PC.
    fn stop_and_join(&self) {
        let started = Instant::now();
        self.stop.store(true, Ordering::Release);
        self.link.reach(End::Stopping);
        let _ = (&self.wake.0).write_all(&[1]);
        unmount_fuse_path(&self.mount_path);
        if let Some(handle) = lock(&self.worker).take() {
            while !handle.is_finished() {
                if started.elapsed() >= time_to_save() {
                    self.link.reach(End::Over);
                    break;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            let _ = handle.join();
        }
        unmount_fuse_path(&self.mount_path);
        close_mount_point(&self.mount_path);
    }
}

static MOUNTS: OnceLock<Mutex<HashMap<DeviceId, Arc<MountedDevice>>>> = OnceLock::new();
static LINUX_RECONCILING: Mutex<()> = Mutex::new(());
/// A sync waits for the one before it. It looks at the devices only once it starts, so it does
/// for every change until then, and the last one always counts.
static SYNC_WAITS: AtomicBool = AtomicBool::new(false);
static SHUTTING_DOWN: AtomicBool = AtomicBool::new(false);
/// Whether each phone was connected when its link last changed. The link
/// also changes with every round-trip time update, which isn't worth a sync.
static LINK_ONLINE: Mutex<Option<HashMap<DeviceId, bool>>> = Mutex::new(None);

/// Whether a link change moved `device` between connected and not, noting where it is now.
fn online_changed(device: DeviceId, online: bool) -> bool {
    lock(&LINK_ONLINE).get_or_insert_with(HashMap::new).insert(device, online) != Some(online)
}

fn mounts() -> MutexGuard<'static, HashMap<DeviceId, Arc<MountedDevice>>> {
    let map = MOUNTS.get_or_init(|| Mutex::new(HashMap::new()));
    lock(map)
}

fn get_mounted_device(device: &DeviceId) -> Option<Arc<MountedDevice>> {
    mounts().get(device).cloned()
}

pub fn mounted_path_for(device: &DeviceId) -> Option<PathBuf> {
    get_mounted_device(device).filter(|m| !m.is_dead()).map(|m| m.mount_path.clone())
}

/// Whether this system has what mounting a phone takes.
fn has_fuse() -> bool {
    Path::new("/dev/fuse").exists() && find_fusermount_binary().is_some()
}

/// What to do so that phones can be mounted, when one should be and the system has no FUSE.
pub fn needs_fuse() -> Option<String> {
    let failed = mounts().values().any(|m| m.is_dead());
    (failed && !has_fuse()).then(crate::platform::doctor::fuse_hint)
}

/// Mounts `device` again if its mount ended, as after fuse3 was installed, and waits for that a
/// moment. Whether it's there, or on its way. Not to be called on the window's thread.
pub fn mount_again(device: DeviceId) -> bool {
    const LOOKS: u32 = 30;
    let ended = || get_mounted_device(&device).is_some_and(|m| m.is_dead());
    if !ended() {
        return true;
    }
    // The user waits for it now.
    if let Some(mounted) = get_mounted_device(&device) {
        mounted.try_now();
    }
    sync();
    // Going for a while: one that fails does so within that.
    let mut well = 0;
    for _ in 0..LOOKS {
        std::thread::sleep(Duration::from_millis(100));
        well = if ended() { 0 } else { well + 1 };
        if well == 4 {
            return true;
        }
    }
    false
}

/// Whether the folder of a phone that has one couldn't be mounted at the last try.
pub fn refused_to_mount() -> bool {
    mounts().values().any(|m| m.refused.load(Ordering::Acquire))
}

pub fn start() {
    SHUTTING_DOWN.store(false, Ordering::Release);
    drop(mounts());
    // Files from a run that ended before they were on the phone. Before any mount
    // puts new ones there.
    let left = set_aside(&core_host::host().data_dir);
    let looking = std::thread::Builder::new().name("storage-linux-unsaved".into());
    if let Err(error) = looking.spawn(move || bring_back(&left)) {
        tracing::warn!(%error, "files an earlier run left wait for the next start");
    }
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
    let spawned = std::thread::Builder::new().name("storage-linux-reconcile".into()).spawn(|| {
        let _guard = lock(&LINUX_RECONCILING);
        SYNC_WAITS.store(false, Ordering::Release);
        sync_now();
    });
    if spawned.is_err() {
        SYNC_WAITS.store(false, Ordering::Release);
    }
}

/// Mounts and unmounts what the devices and their switches say now. Under [`LINUX_RECONCILING`].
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

struct DesiredMount {
    device: DeviceId,
    name: String,
    folder: String,
    online: bool,
}

fn reconcile(desired: &[DesiredMount], disabled: &[(DeviceId, String)]) {
    if SHUTTING_DOWN.load(Ordering::Acquire) {
        return;
    }
    let Some(base) = find_base() else { return };

    for (id, folder) in disabled {
        unmount_device(*id, Some(folder), true);
    }

    let desired_ids: HashSet<DeviceId> = desired.iter().map(|d| d.device).collect();
    let stale: Vec<DeviceId> = mounts().keys().filter(|id| !desired_ids.contains(id)).copied().collect();
    for id in stale {
        unmount_device(id, None, true);
    }

    for DesiredMount { device, name, folder, online } in desired {
        let existing = get_mounted_device(device);
        let current = existing.as_ref().filter(|m| !m.is_dead()).map(|m| m.mount_path.as_path());
        let Some(mount_path) = mount_point(&base, folder, current) else {
            tracing::warn!("no free name for a phone in the folder chosen for them");
            continue;
        };
        if existing.as_ref().is_none_or(|m| m.retry_due()) {
            clear_stale_mount(&mount_path);
        }
        if let Err(e) = fs::create_dir_all(&mount_path) {
            tracing::warn!(error = %e, "can't create the phone storage folder");
            continue;
        }
        keep_from_search(&base, &mount_paths(&mount_path));
        register_sidebar_bookmarks(&mount_path, name);

        if let Some(mounted) = existing {
            let unchanged = mounted.mount_path == mount_path && mounted.device_name == *name;
            if unchanged && !mounted.retry_due() {
                if *online {
                    mounted.invalidate_cache();
                }
                continue;
            }
            unmount_device(*device, None, !unchanged);
        }

        let wake = match UnixStream::pair() {
            Ok(pair) => pair,
            Err(e) => {
                tracing::warn!(error = %e, "can't start the phone storage mount");
                continue;
            }
        };
        let stop = Arc::new(AtomicBool::new(false));
        let phone = core_host::host().hub.read(|s| s.name_of(device)).unwrap_or_else(|| name.clone());
        let mut link = Link::new(*device, phone, stage_dir());
        link.versions = versions_of(*device);
        let state = FuseState::new(link);
        let link = Arc::clone(&state.link);
        let fuse_state = Arc::new(Mutex::new(state));
        let mounted = Arc::new(MountedDevice {
            device_name: name.clone(),
            mount_path,
            stop,
            wake,
            fuse_state,
            link,
            cache_stale: AtomicBool::new(false),
            worker: Mutex::new(None),
            died_at: Mutex::new(None),
            refused: AtomicBool::new(false),
            mounted: AtomicBool::new(false),
        });
        let worker_mount = Arc::clone(&mounted);
        if let Ok(handle) = std::thread::Builder::new()
            .name(format!("storage-fuse-{}", &device.to_string()[..8]))
            .spawn(move || mount_worker(&worker_mount))
        {
            *lock(&mounted.worker) = Some(handle);
            mounts().insert(*device, mounted);
        }
    }
}

/// Where phones are mounted, and `next`, where one is about to be.
fn mount_paths(next: &Path) -> Vec<PathBuf> {
    let mut paths: Vec<PathBuf> = mounts().values().map(|m| m.mount_path.clone()).collect();
    paths.push(next.to_owned());
    paths
}

fn unmount_device(device: DeviceId, fallback_folder: Option<&str>, remove_bookmarks: bool) {
    let removed = mounts().remove(&device);
    if let Some(mounted) = removed {
        mounted.stop_and_join();
        if remove_bookmarks {
            unregister_sidebar_bookmarks(&mounted.mount_path);
            leave_place(&mounted.mount_path);
        }
    } else if remove_bookmarks
        && let Some(folder) = fallback_folder
        && let Some(base) = base_sync_dir()
    {
        let mount_path = base.join(folder);
        unregister_sidebar_bookmarks(&mount_path);
    }
}

pub fn on_event(event: &NodeEvent) {
    match event {
        NodeEvent::DeviceRemoved(device) => {
            let device = *device;
            let _ = std::thread::Builder::new().name("storage-linux-unpair".into()).spawn(move || {
                let _guard = lock(&LINUX_RECONCILING);
                unmount_device(device, None, true);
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
            crate::storage::listing_changed(*device, path);
            if let Some(mounted) = get_mounted_device(device) {
                mounted.invalidate_cache();
            }
        }
        _ => {}
    }
}

pub fn shutdown() {
    SHUTTING_DOWN.store(true, Ordering::Release);
    let _guard = lock(&LINUX_RECONCILING);
    let active: Vec<Arc<MountedDevice>> = mounts().drain().map(|(_, v)| v).collect();
    // All at once: together they have as long as one.
    std::thread::scope(|scope| {
        for mounted in &active {
            let ending = std::thread::Builder::new().name("storage-linux-end".into());
            if ending.spawn_scoped(scope, move || mounted.stop_and_join()).is_err() {
                mounted.stop_and_join();
            }
        }
    });
}

pub fn unregister_all() {
    shutdown();
    unregister_all_bookmarks();
    if let Some(base) = base_sync_dir() {
        leave_base(&base);
    }
}

#[cfg(test)]
mod tests;
