// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

#[cfg(windows)]
mod copies;
#[cfg(all(test, windows))]
mod explorer_tests;
#[cfg(windows)]
mod known;
#[cfg(windows)]
mod names;
#[cfg(windows)]
mod newer;
#[cfg(windows)]
mod owners;
#[cfg(windows)]
mod space;
#[cfg(test)]
mod tests;

use super::*;

#[cfg(windows)]
use known::KnownHere;
#[cfg(windows)]
use names::Names;
#[cfg(windows)]
pub use space::{copies_here, free_copies};

#[cfg(windows)]
use std::{
    collections::{HashMap, HashSet},
    ffi::{OsStr, c_void},
    os::windows::ffi::{OsStrExt, OsStringExt},
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

#[cfg(windows)]
use nectarlink_core::{LinkState, StorageEntry};

#[cfg(windows)]
use windows::{
    Security::Cryptography::{BinaryStringEncoding, CryptographicBuffer},
    Storage::{
        Provider::{
            StorageProviderHardlinkPolicy, StorageProviderHydrationPolicy,
            StorageProviderHydrationPolicyModifier, StorageProviderInSyncPolicy,
            StorageProviderPopulationPolicy, StorageProviderSyncRootInfo, StorageProviderSyncRootManager,
        },
        StorageFolder,
    },
    Win32::{
        Foundation::{
            CloseHandle, ERROR_CLOUD_FILE_METADATA_CORRUPT, GENERIC_READ, GENERIC_WRITE, HANDLE,
            INVALID_HANDLE_VALUE, NTSTATUS, STATUS_ACCESS_DENIED, STATUS_CLOUD_FILE_NETWORK_UNAVAILABLE,
            STATUS_CLOUD_FILE_UNSUCCESSFUL, STATUS_SUCCESS,
        },
        Storage::{
            CloudFilters::{
                CF_CALLBACK_DELETE_FLAG_IS_DIRECTORY, CF_CALLBACK_DELETE_FLAG_IS_UNDELETE, CF_CALLBACK_INFO,
                CF_CALLBACK_PARAMETERS, CF_CALLBACK_REGISTRATION, CF_CALLBACK_RENAME_FLAG_IS_DIRECTORY,
                CF_CALLBACK_RENAME_FLAG_SOURCE_IN_SCOPE, CF_CALLBACK_TYPE_FETCH_DATA,
                CF_CALLBACK_TYPE_FETCH_PLACEHOLDERS, CF_CALLBACK_TYPE_NONE, CF_CALLBACK_TYPE_NOTIFY_DELETE,
                CF_CALLBACK_TYPE_NOTIFY_DELETE_COMPLETION, CF_CALLBACK_TYPE_NOTIFY_RENAME,
                CF_CONNECT_FLAG_REQUIRE_FULL_FILE_PATH, CF_CONNECT_FLAG_REQUIRE_PROCESS_INFO,
                CF_CONNECTION_KEY, CF_CONVERT_FLAG_MARK_IN_SYNC, CF_CONVERT_FLAG_NONE, CF_FS_METADATA,
                CF_IN_SYNC_STATE_IN_SYNC, CF_IN_SYNC_STATE_NOT_IN_SYNC, CF_OPEN_FILE_FLAG_EXCLUSIVE,
                CF_OPEN_FILE_FLAG_WRITE_ACCESS, CF_OPERATION_INFO, CF_OPERATION_PARAMETERS,
                CF_OPERATION_PARAMETERS_0,
                CF_OPERATION_TRANSFER_PLACEHOLDERS_FLAG_DISABLE_ON_DEMAND_POPULATION, CF_OPERATION_TYPE,
                CF_OPERATION_TYPE_ACK_DELETE, CF_OPERATION_TYPE_ACK_RENAME, CF_OPERATION_TYPE_TRANSFER_DATA,
                CF_OPERATION_TYPE_TRANSFER_PLACEHOLDERS, CF_PIN_STATE_PINNED, CF_PLACEHOLDER_BASIC_INFO,
                CF_PLACEHOLDER_CREATE_FLAG_MARK_IN_SYNC, CF_PLACEHOLDER_CREATE_INFO,
                CF_PLACEHOLDER_INFO_BASIC, CF_PLACEHOLDER_INFO_STANDARD, CF_PLACEHOLDER_STANDARD_INFO,
                CF_PLACEHOLDER_STATE, CF_PLACEHOLDER_STATE_IN_SYNC, CF_PLACEHOLDER_STATE_INVALID,
                CF_PLACEHOLDER_STATE_PARTIAL, CF_PLACEHOLDER_STATE_PARTIALLY_ON_DISK,
                CF_PLACEHOLDER_STATE_PLACEHOLDER, CF_REVERT_FLAG_NONE, CF_SET_IN_SYNC_FLAG_NONE,
                CF_UPDATE_FLAG_CLEAR_IN_SYNC, CF_UPDATE_FLAG_DEHYDRATE, CF_UPDATE_FLAG_MARK_IN_SYNC,
                CF_UPDATE_FLAG_NONE, CF_UPDATE_FLAG_VERIFY_IN_SYNC, CF_UPDATE_FLAGS, CfCloseHandle,
                CfConnectSyncRoot, CfConvertToPlaceholder, CfCreatePlaceholders, CfDisconnectSyncRoot,
                CfExecute, CfGetPlaceholderInfo, CfGetPlaceholderStateFromAttributeTag, CfOpenFileWithOplock,
                CfReportProviderProgress, CfRevertPlaceholder, CfSetInSyncState, CfUpdatePlaceholder,
            },
            FileSystem::{
                BY_HANDLE_FILE_INFORMATION, CreateFileW, DELETE, FILE_ACTION_ADDED, FILE_ACTION_MODIFIED,
                FILE_ACTION_RENAMED_NEW_NAME, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL,
                FILE_BASIC_INFO, FILE_DISPOSITION_INFO, FILE_FLAG_BACKUP_SEMANTICS,
                FILE_FLAGS_AND_ATTRIBUTES, FILE_LIST_DIRECTORY, FILE_NOTIFY_CHANGE_ATTRIBUTES,
                FILE_NOTIFY_CHANGE_DIR_NAME, FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE,
                FILE_NOTIFY_CHANGE_SIZE, FILE_NOTIFY_INFORMATION, FILE_READ_ATTRIBUTES, FILE_READ_DATA,
                FILE_SHARE_DELETE, FILE_SHARE_MODE, FILE_SHARE_NONE, FILE_SHARE_READ, FILE_SHARE_WRITE,
                FILE_WRITE_ATTRIBUTES, FILE_WRITE_DATA, FileDispositionInfo, FindClose, FindFirstFileW,
                GetFileInformationByHandle, OPEN_EXISTING, ReadDirectoryChangesW, SetFileInformationByHandle,
                WIN32_FIND_DATAW, WRITE_DAC,
            },
        },
    },
    core::{HSTRING, PCWSTR},
};

#[cfg(windows)]
use crate::i18n::tr;

#[cfg(windows)]
use crate::state::{Changes, CoreStatus};

/// Provider prefix for sync root IDs (`NectarLink!<device_id>`).
#[cfg(windows)]
const PROVIDER_PREFIX: &str = "Nectarlink!";

/// Whether this PC has the Cloud Files API. Some trimmed Windows builds
/// remove `cldapi.dll`, so build.rs delay-loads it: without it the phone
/// folders stay off and the rest of the app still starts.
#[cfg(windows)]
fn cloud_files_available() -> bool {
    use windows::{
        Win32::System::LibraryLoader::{LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW},
        core::w,
    };
    static AVAILABLE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *AVAILABLE.get_or_init(|| {
        // SAFETY: loads a system DLL by name from System32 only; it stays
        // loaded for the delay-load stubs to use.
        let found = unsafe { LoadLibraryExW(w!("cldapi.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32) }.is_ok();
        if !found {
            tracing::warn!("cldapi.dll is missing from this Windows install; phone folders are off");
        }
        found
    })
}

/// Cloud file network unavailable NTSTATUS (`STATUS_CLOUD_FILE_NETWORK_UNAVAILABLE`).
#[cfg(windows)]
const STATUS_CLOUD_NETWORK_UNAVAILABLE: NTSTATUS = STATUS_CLOUD_FILE_NETWORK_UNAVAILABLE;

/// Cloud file unsuccessful / cancelled operation NTSTATUS (`STATUS_CLOUD_FILE_UNSUCCESSFUL`).
#[cfg(windows)]
const STATUS_CLOUD_UNSUCCESSFUL: NTSTATUS = STATUS_CLOUD_FILE_UNSUCCESSFUL;

/// Chunk size for hydrating files via `CF_OPERATION_TYPE_TRANSFER_DATA` (must be
/// a multiple of 4096 bytes for non-EOF chunks).
#[cfg(windows)]
const HYDRATE_CHUNK_BYTES: usize = 256 * 1024;

#[cfg(windows)]
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(windows)]
pub(super) struct ActiveRoot {
    device: DeviceId,
    name: String,
    pub(super) root_path: PathBuf,
    connection_key: CF_CONNECTION_KEY,
    stop_watcher: Arc<AtomicBool>,
    /// What's on its way to the phone, and what still has to go.
    uploads: Mutex<Uploads>,
    /// At most this many files go to the phone at once.
    upload_slots: tokio::sync::Semaphore,
    /// Files the phone has that Windows wouldn't mark so, as they were sent.
    unmarked: Mutex<HashMap<String, FileStamp>>,
    /// Which of the phone's versions the files here are made from ([`Known`]).
    known: Mutex<KnownHere>,
    /// Files that were the phone's copies when they were renamed here, by their new place
    /// ([`still_the_phones`]).
    renamed: Mutex<HashMap<String, Content>>,
    /// Folders a program tried to delete while something was in them, and when the last of it was
    /// deleted ([`finish_folder`]).
    trying: Mutex<HashMap<String, std::time::Instant>>,
    /// Files whose comparison with the phone's broke off once.
    uncompared: Mutex<HashSet<String>>,
    /// A note about waiting files is on its way, and how many the last said.
    telling: AtomicBool,
    told_waiting: std::sync::atomic::AtomicUsize,
    /// Reading the known folders again, and whether to once more after.
    refreshing: Mutex<(bool, bool)>,
    /// What this app removed here because the phone no longer has it, and
    /// when: Windows may report it well after.
    own_deletes: Mutex<HashMap<String, std::time::Instant>>,
    /// Folders to read again later, because a file in them was in use.
    rechecks: Mutex<HashSet<String>>,
    /// Folders looked through for files Windows calls corrupt ([`remove_corrupt`]).
    examined: Mutex<HashSet<String>>,
    /// What's being removed here, with whether the phone no longer has it:
    /// placeholders the phone deleted, and items leaving the phone's
    /// folder (gone as soon as they may leave: the phone deletes them right
    /// after, and nothing more of theirs is listed). Nothing at or in
    /// them reaches the phone or is changed for the phone's sake while
    /// they're here ([`is_removing`]).
    removing: Mutex<HashMap<String, bool>>,
    /// What was deleted or moved away here and the phone may still have.
    deletes: Arc<Deletes>,
    /// Deletes that were taken back, until Windows reports them done all the same.
    taken_back: Mutex<HashSet<String>>,
    /// Folders nobody opened that are being deleted, and whether File Explorer does it.
    unopened: Mutex<HashMap<String, bool>>,
    /// Hidden files and folders that left the phone from here ([`hidden_from_phone`]).
    hidden_left: Mutex<Names>,
    /// Folders at the top that the phone doesn't show, as when its SD card is out. Nothing goes
    /// there meanwhile ([`waits_for_its_card`]).
    away: Mutex<Names>,
    /// Downloaded files that stay here whatever the phone lists, until it's that very file
    /// ([`names::LEFT`]).
    left: Mutex<Names>,
    /// Folders that something new was sent into since they were read ([`names::MADE`]).
    made: Mutex<Names>,
    /// When a folder was last looked for on the phone before something was sent into it, and
    /// whether there were downloaded files to lose ([`note_lost_folders`]).
    seen_there: Mutex<HashMap<String, (std::time::Instant, bool)>>,
    /// Which storage each folder was on when it was read last ([`names::STORAGES`]).
    storages: Mutex<HashMap<String, String>>,
    /// Those are written down in a moment.
    noting_storages: AtomicBool,
    /// The ones among [`Self::left`] that only wait to be listed once more after the phone was
    /// turned off. On the storage they were, another version is the phone's newer one.
    unlisted: Mutex<HashSet<String>>,
    /// Normal files here that were the phone's copies before its folder went, and that aren't
    /// again yet ([`copies`]).
    copies: Mutex<copies::Copies>,
    /// How many folders became the phone's again, each to be read once more.
    folders_back: std::sync::atomic::AtomicUsize,
    /// What was kept outside the folder and nobody was told yet ([`note_aside`]).
    aside: Mutex<Vec<(String, PathBuf)>>,
    /// Files kept on this PC that the phone has a newer version of ([`newer`]).
    newer: Mutex<std::collections::BTreeMap<String, PhoneVersion>>,
    /// Held while a file's data is dropped, and while something is marked as leaving: a file
    /// freed on its way out would be deleted on the phone with nothing of it here.
    freeing: Mutex<()>,
    /// Doing what was picked for files in File Explorer ([`space::tend`]).
    tending: Mutex<space::Tending>,
    /// The phone was connected at the last sync: its folder is re-read
    /// only when it comes back, not on every sync.
    online: AtomicBool,
    /// The phone let the last folder a program asked for time out ([`list_for_program`]).
    silent: Arc<AtomicBool>,
}

#[cfg(windows)]
static ACTIVE_ROOTS: Mutex<Option<HashMap<DeviceId, Arc<ActiveRoot>>>> = Mutex::new(None);

#[cfg(windows)]
static INTERNED_DEVICES: Mutex<Option<HashMap<DeviceId, usize>>> = Mutex::new(None);

#[cfg(windows)]
static RECONCILING: Mutex<()> = Mutex::new(());

/// What the next reconcile should reach, and whether one is running. A
/// burst of syncs (a phone connecting sends several events at once) runs
/// one reconcile, then one more with the newest state, instead of a
/// thread each.
#[cfg(windows)]
static PENDING: Mutex<(bool, Option<Wanted>)> = Mutex::new((false, None));

#[cfg(windows)]
type Wanted = (Vec<(DeviceId, String, String, bool)>, Vec<(DeviceId, String, String)>);

/// Whether each phone was connected when its link last changed. Only a
/// change between connected and not matters here: the link also changes
/// with every round-trip time update.
#[cfg(windows)]
static LINK_ONLINE: Mutex<Option<HashMap<DeviceId, bool>>> = Mutex::new(None);

/// Phones whose folder couldn't be registered, and when to try again.
#[cfg(windows)]
static FAILED: Mutex<Option<HashMap<DeviceId, RetryLater>>> = Mutex::new(None);

/// Phones turned off whose folder was already cleared (by folder name).
#[cfg(windows)]
static CLEARED: Mutex<Option<HashMap<DeviceId, String>>> = Mutex::new(None);

/// Folders read from each phone at once. Explorer, an indexer walking the
/// phone's folders or a burst of changes waits its turn here, rather than
/// filling the phone's request slots so it turns away an app window, its
/// app list or the call log (#1283).
#[cfg(windows)]
const LISTINGS_PER_PHONE: usize = 4;

/// Files sent to each phone at once: a folder of thousands dropped in here
/// mustn't take all the phone's request slots either.
#[cfg(windows)]
const UPLOADS_PER_PHONE: usize = 3;

#[cfg(windows)]
static LISTINGS: Mutex<Option<HashMap<DeviceId, Arc<tokio::sync::Semaphore>>>> = Mutex::new(None);

/// The folders being read again because the phone said they changed.
#[cfg(windows)]
static REREADS: std::sync::LazyLock<Mutex<Rereads>> = std::sync::LazyLock::new(Mutex::default);

/// Waits until a folder of `device`'s may be read: at most [`LISTINGS_PER_PHONE`]
/// at once, each for as long as it holds this.
#[cfg(windows)]
async fn listing_turn(device: DeviceId) -> Option<tokio::sync::OwnedSemaphorePermit> {
    let limit = lock(&LISTINGS)
        .get_or_insert_with(HashMap::new)
        .entry(device)
        .or_insert_with(|| Arc::new(tokio::sync::Semaphore::new(LISTINGS_PER_PHONE)))
        .clone();
    // Never closed, so there's always a permit to wait for.
    limit.acquire_owned().await.ok()
}

/// Reads a folder of `device`'s when it's its turn ([`listing_turn`]).
#[cfg(windows)]
async fn list_folder(
    node: &nectarlink_core::Node,
    device: DeviceId,
    rel_path: &str,
) -> Result<Vec<StorageEntry>, nectarlink_core::Error> {
    list_whole(node, device, rel_path).await.map(|folder| folder.entries)
}

/// The same, with which storage it's on.
#[cfg(windows)]
async fn list_whole(
    node: &nectarlink_core::Node,
    device: DeviceId,
    rel_path: &str,
) -> Result<nectarlink_core::StorageFolder, nectarlink_core::Error> {
    let _turn = listing_turn(device).await;
    node.storage_list_folder(device, rel_path).await
}

/// Reads `folder` again after the phone said it changed ([`reread`]).
#[cfg(windows)]
async fn reread_changed(root: Arc<ActiveRoot>, folder: String) {
    reread(&REREADS, root.device, &folder, || refresh_folder(root.clone(), &folder)).await;
}

#[cfg(windows)]
fn intern_device_id(device: DeviceId) -> *const c_void {
    let mut guard = lock(&INTERNED_DEVICES);
    let map = guard.get_or_insert_with(HashMap::new);
    let addr = *map.entry(device).or_insert_with(|| Box::into_raw(Box::new(device)) as usize);
    addr as *const c_void
}

#[cfg(windows)]
fn active_roots() -> MutexGuard<'static, Option<HashMap<DeviceId, Arc<ActiveRoot>>>> {
    lock(&ACTIVE_ROOTS)
}

#[cfg(windows)]
pub(super) fn get_active_root(device: &DeviceId) -> Option<Arc<ActiveRoot>> {
    active_roots().as_ref().and_then(|m| m.get(device).cloned())
}

/// Where `device`'s folder is, also while it's turned off.
#[cfg(windows)]
pub(super) fn own_folder(device: DeviceId) -> Option<PathBuf> {
    if let Some(active) = get_active_root(&device) {
        return Some(active.root_path.clone());
    }
    owners::existing(device, &base_sync_dir()?)
}

/// Resolves a local file path inside an active Windows sync root to its
/// `(DeviceId, phone_relative_path)`. Refuses the root directory itself,
/// paths outside all active roots, and invalid storage paths.
#[cfg(windows)]
pub(crate) fn resolve_sync_root_file(full_path: &Path) -> Option<(DeviceId, String)> {
    let roots: Vec<(DeviceId, PathBuf)> = active_roots()
        .as_ref()
        .map(|m| m.values().map(|r| (r.device, r.root_path.clone())).collect())
        .unwrap_or_default();
    for (device, root_path) in roots {
        if let Some(rel) = relative_path_under_root(&root_path, full_path)
            && !rel.is_empty()
            && nectarlink_core::is_valid_storage_path(&rel)
        {
            return Some((device, rel));
        }
    }
    None
}

/// Starts watching paired devices and their `storage` toggles to register or
/// unregister File Explorer sync roots.
#[cfg(windows)]
pub fn start() {
    if !cloud_files_available() {
        return;
    }
    platform::thumb_pipe::start();
    {
        let mut map = active_roots();
        if map.is_none() {
            *map = Some(HashMap::new());
        }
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

/// Triggers a reconciliation of active sync roots (e.g. after a device toggle changes).
#[cfg(windows)]
pub fn sync() {
    if !cloud_files_available() {
        return;
    }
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
    let folders = folder_names(devices.iter().map(|(id, name, _)| (*id, name.as_str())));
    let mut desired: Vec<(DeviceId, String, String, bool)> = Vec::new();
    let mut disabled: Vec<(DeviceId, String, String)> = Vec::new();
    for (id, name, online) in devices {
        // A permission that can't be read right now isn't "off": turning a
        // phone off removes its folder, so try again on the next sync.
        let Ok(toggles) = node.device_toggles(id) else {
            tracing::debug!(device = %id.short(), "can't read storage permission; skipping this sync");
            return;
        };
        let enabled = toggles.into_iter().find(|(k, _)| *k == "storage").is_some_and(|(_, on)| on);
        let folder = folders.get(&id).cloned().unwrap_or_else(|| sanitize_folder_name(&name));
        if enabled {
            desired.push((id, name, folder, online));
        } else {
            disabled.push((id, name, folder));
        }
    }

    {
        let mut pending = lock(&PENDING);
        pending.1 = Some((desired, disabled));
        if pending.0 {
            // The running reconcile picks this up when it's done.
            return;
        }
        pending.0 = true;
    }
    let spawned = std::thread::Builder::new().name("storage-sync".into()).spawn(|| {
        loop {
            let next = {
                let mut pending = lock(&PENDING);
                let next = pending.1.take();
                if next.is_none() {
                    pending.0 = false;
                }
                next
            };
            let Some((desired, disabled)) = next else { return };
            let _guard = lock(&RECONCILING);
            platform::with_com(|| reconcile(&desired, &disabled));
        }
    });
    if spawned.is_err() {
        lock(&PENDING).0 = false;
    }
}

/// Whether a link change moved `device` between connected and not, noting
/// where it is now.
#[cfg(windows)]
fn online_changed(device: DeviceId, online: bool) -> bool {
    let mut links = lock(&LINK_ONLINE);
    links.get_or_insert_with(HashMap::new).insert(device, online) != Some(online)
}

/// Handles core events (`StorageChanged`, `DeviceRemoved`, `LinkChanged`).
#[cfg(windows)]
pub fn on_event(event: &NodeEvent) {
    if !cloud_files_available() {
        return;
    }
    match event {
        NodeEvent::DeviceRemoved(device) => {
            let device = *device;
            let _ = std::thread::Builder::new().name("storage-unpair".into()).spawn(move || {
                let _guard = lock(&RECONCILING);
                platform::with_com(|| remove_device_root(device, None, true));
                for what in [names::HIDDEN, names::AWAY, names::STORAGES, names::MADE, names::KNOWN] {
                    if let Some(file) = names::file_for(what, device) {
                        let _ = std::fs::remove_file(file);
                    }
                }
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
            listing_changed(*device, path);
            if let Some(root) = get_active_root(device) {
                core_host::spawn(reread_changed(root, path.clone()));
            }
        }
        _ => {}
    }
}

/// Disconnects active sync roots when the desktop app exits.
#[cfg(windows)]
pub fn shutdown() {
    platform::thumb_pipe::stop();
    let roots: Vec<Arc<ActiveRoot>> =
        active_roots().as_mut().map(|m| m.drain().map(|(_, v)| v).collect()).unwrap_or_default();
    for root in roots {
        root.stop_watcher.store(true, Ordering::Relaxed);
        // SAFETY: connection_key was obtained from CfConnectSyncRoot.
        let _ = unsafe { CfDisconnectSyncRoot(root.connection_key) };
        known::save(&root);
    }
}

/// Unregisters all `NectarLink!*` sync roots from Windows (`--uninstall`).
#[cfg(windows)]
pub fn unregister_all() {
    shutdown();
    platform::with_com(|| {
        for (id, path) in registered_roots() {
            let device = id.strip_prefix(PROVIDER_PREFIX).and_then(|device| device.parse().ok());
            copies::let_go(device, &path, true);
            if let Some(device) = device {
                known::clear(device, None);
            }
            if let Err(error) = StorageProviderSyncRootManager::Unregister(&HSTRING::from(id)) {
                tracing::warn!(%error, "couldn't take a phone's folder out of File Explorer");
            }
            cleanup_sync_root_dir(&path);
        }
        if let Some(base) = base_sync_dir() {
            let _ = std::fs::remove_dir(&base);
        }
    });
}

/// The sync roots this Windows user has from this app: each one's ID and folder.
/// Read from where Windows keeps them: `GetCurrentSyncRoots` leaves out every ID that
/// isn't `<provider>!<user's SID>!<account>`, and these never were.
#[cfg(windows)]
fn registered_roots() -> Vec<(String, PathBuf)> {
    use windows::{
        Win32::{
            Foundation::ERROR_SUCCESS,
            System::Registry::{
                HKEY, HKEY_LOCAL_MACHINE, KEY_READ, RegCloseKey, RegEnumKeyExW, RegOpenKeyExW,
            },
        },
        core::PWSTR,
    };
    const MANAGER: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\SyncRootManager";
    let Some(sid) = platform::unlock::current_user_sid() else { return Vec::new() };
    let mut key = HKEY::default();
    // SAFETY: valid strings and out pointer; closed below.
    let opened =
        unsafe { RegOpenKeyExW(HKEY_LOCAL_MACHINE, &HSTRING::from(MANAGER), None, KEY_READ, &mut key) };
    if opened != ERROR_SUCCESS {
        return Vec::new();
    }
    let mut roots = Vec::new();
    for index in 0.. {
        // The longest name a registry key can have, and its end.
        let mut name = [0u16; 256];
        let mut len = name.len() as u32;
        // SAFETY: name and len describe a valid writable buffer.
        let read = unsafe {
            RegEnumKeyExW(key, index, Some(PWSTR(name.as_mut_ptr())), &mut len, None, None, None, None)
        };
        if read != ERROR_SUCCESS {
            break;
        }
        let id = String::from_utf16_lossy(&name[..len as usize]);
        if !id.starts_with(PROVIDER_PREFIX) {
            continue;
        }
        // Another user's has no folder under this one's SID.
        let users = format!(r"{MANAGER}\{id}\UserSyncRoots");
        if let Some(path) = platform::reg_string(HKEY_LOCAL_MACHINE, &users, &sid) {
            roots.push((id, PathBuf::from(path)));
        }
    }
    // SAFETY: key was opened above and is closed once.
    let _ = unsafe { RegCloseKey(key) };
    roots
}

#[cfg(windows)]
fn sync_root_id(device: DeviceId) -> HSTRING {
    HSTRING::from(format!("{PROVIDER_PREFIX}{device}"))
}

#[cfg(windows)]
fn reconcile(desired: &[(DeviceId, String, String, bool)], disabled: &[(DeviceId, String, String)]) {
    /// A folder that couldn't go is tried again in a while.
    static AGAIN: AtomicBool = AtomicBool::new(false);
    // Unregister any disabled devices that belong to this instance. Once
    // cleared, a phone that stays off isn't unregistered and walked again
    // on every pass: each one did a Windows call and a folder walk.
    for (id, name, folder) in disabled {
        let active = get_active_root(id).is_some();
        let cleared = lock(&CLEARED).get_or_insert_with(HashMap::new).get(id) == Some(folder);
        if active || !cleared {
            // By whose it is, never by its name: that can be another phone's.
            let own = base_sync_dir().and_then(|base| owners::existing(*id, &base));
            if own.is_none() {
                tell_old(*id, name, folder);
            }
            if remove_device_root(*id, own.as_deref(), false) {
                lock(&CLEARED).get_or_insert_with(HashMap::new).insert(*id, folder.clone());
            } else if !AGAIN.swap(true, Ordering::Relaxed) {
                let _ = std::thread::Builder::new().name("storage-retry".into()).spawn(|| {
                    std::thread::sleep(RECHECK_AFTER);
                    AGAIN.store(false, Ordering::Relaxed);
                    sync();
                });
            }
        }
        // Turned off: turning it on again tries right away.
        lock(&FAILED).get_or_insert_with(HashMap::new).remove(id);
    }

    // Remove any active roots no longer in `desired`.
    let active_ids: Vec<DeviceId> =
        active_roots().as_ref().map(|m| m.keys().copied().collect()).unwrap_or_default();
    for id in active_ids {
        if !desired.iter().any(|(d, _, _, _)| *d == id) {
            remove_device_root(id, None, true);
        }
    }

    // Register and connect desired roots.
    for (id, name, folder, online) in desired {
        let already = get_active_root(id);
        if let Some(existing) = already {
            if existing.name == *name {
                let was_online = existing.online.swap(*online, Ordering::Relaxed);
                if *online && !was_online {
                    existing.silent.store(false, Ordering::Relaxed);
                    // Back after being away: what's on the phone may have changed.
                    catch_up(&existing);
                }
                continue;
            }
            // Another name: File Explorer shows it, and the folder stays where it is with all
            // that's in it. Windows moves none that a program has something open in.
            disconnect_device_root(*id);
        }

        let now = std::time::Instant::now();
        let waiting = lock(&FAILED)
            .as_ref()
            .and_then(|failed| failed.get(id))
            .is_some_and(|retry| retry.waits(name, folder, now));
        if waiting {
            continue;
        }
        let registered =
            base_sync_dir().ok_or_else(|| "no user home directory".to_owned()).and_then(|base| {
                let path = owners::settle(*id, folder, &base)?;
                if path.file_name() != Some(OsStr::new(folder)) {
                    tell_old(*id, name, folder);
                }
                register_and_connect(*id, name, &path, *online)
            });
        match registered {
            Ok(()) => {
                lock(&FAILED).get_or_insert_with(HashMap::new).remove(id);
                // Registered again: turning it off later clears it again.
                lock(&CLEARED).get_or_insert_with(HashMap::new).remove(id);
            }
            Err(e) => {
                let mut failed = lock(&FAILED);
                let retry = failed
                    .get_or_insert_with(HashMap::new)
                    .entry(*id)
                    .and_modify(|retry| retry.failed_again(name, folder, now))
                    .or_insert_with(|| RetryLater::new(name, folder, now));
                tracing::warn!(
                    device = %id.short(),
                    error = %e,
                    retry_in_s = retry.delay.as_secs(),
                    "can't register phone storage sync root"
                );
                // Nothing else may change meanwhile: try again once the wait is over.
                let delay = retry.delay;
                let _ = std::thread::Builder::new().name("storage-retry".into()).spawn(move || {
                    std::thread::sleep(delay);
                    sync();
                });
            }
        }
    }
}

/// While this lives, this thread sees which files are placeholders.
///
/// Windows shows that to a program only while it's connected to a sync root. To any other they
/// look like normal files, and so they do to this app once it let go of a phone's folder, and when
/// it's uninstalled: every downloaded file would count as added on the PC.
#[cfg(windows)]
struct SeesPlaceholders {
    was: Option<(SetPlaceholderMode, i8)>,
    /// It's the thread's.
    _stays: std::marker::PhantomData<*const ()>,
}

#[cfg(windows)]
type SetPlaceholderMode = unsafe extern "system" fn(i8) -> i8;

#[cfg(windows)]
impl SeesPlaceholders {
    fn here() -> Self {
        use windows::{
            Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress},
            core::{s, w},
        };
        const EXPOSE: i8 = 2; // PHCM_EXPOSE_PLACEHOLDERS
        // SAFETY: ntdll is in every process; the function has this signature (ntifs.h). A negative
        // answer is an error, and nothing was set.
        let was = unsafe {
            GetModuleHandleW(w!("ntdll.dll"))
                .ok()
                .and_then(|ntdll| GetProcAddress(ntdll, s!("RtlSetThreadPlaceholderCompatibilityMode")))
                .map(|set| {
                    std::mem::transmute::<unsafe extern "system" fn() -> isize, SetPlaceholderMode>(set)
                })
                .map(|set| (set, set(EXPOSE)))
        };
        let was = was.filter(|(_, was)| *was >= 0);
        if was.is_none() {
            tracing::warn!("can't tell a phone's downloaded files from others once its folder is let go");
        }
        Self { was, _stays: std::marker::PhantomData }
    }
}

#[cfg(windows)]
impl Drop for SeesPlaceholders {
    fn drop(&mut self) {
        if let Some((set, was)) = self.was {
            // SAFETY: as above, with what it was before.
            unsafe { set(was) };
        }
    }
}

/// Lets go of a phone's folder without changing anything in it. Returns what it was.
#[cfg(windows)]
fn disconnect_device_root(device: DeviceId) -> Option<Arc<ActiveRoot>> {
    let root = active_roots().as_mut().and_then(|m| m.remove(&device))?;
    root.stop_watcher.store(true, Ordering::Relaxed);
    // SAFETY: connection_key was obtained from CfConnectSyncRoot.
    let _ = unsafe { CfDisconnectSyncRoot(root.connection_key) };
    known::save(&root);
    Some(root)
}

/// Takes a phone's folder out of File Explorer. What's downloaded stays in it as normal files
/// ([`copies`]). Which files those are has to be noted first. If it can't be, as on a full drive,
/// the folder stays as it is and this gives false, unless it goes `whatever` comes of it.
#[cfg(windows)]
fn remove_device_root(device: DeviceId, own_folder: Option<&Path>, whatever: bool) -> bool {
    let removed = disconnect_device_root(device);
    let folder = removed.as_ref().map(|root| root.root_path.clone()).or(own_folder.map(Path::to_path_buf));
    let left = folder.as_deref().map(|path| copies::let_go(Some(device), path, whatever)).unwrap_or_default();
    if left.stopped {
        tracing::warn!("a phone's folder stays in File Explorer until its files can be noted");
        return false;
    }
    told("turned off, never sent", &left.unsent.to_string());
    known::clear(device, removed.as_deref());
    // Fails for one that isn't registered, as at each start for a phone that's turned off.
    if let Err(error) = StorageProviderSyncRootManager::Unregister(&sync_root_id(device))
        && removed.is_some()
    {
        tracing::warn!(%error, "couldn't take a phone's folder out of File Explorer");
    }
    if let Some(root) = &removed
        && let Some(file) = names::file_for(names::STORAGES, device)
        && let Err(error) = names::write_json(&file, &*lock(&root.storages))
    {
        tracing::debug!(%error, "can't note which storage a phone's folders were on");
    }
    // What its files are is noted with them now.
    if let Some(file) = names::file_for(names::LEFT, device) {
        let _ = std::fs::remove_file(file);
    }
    newer::clear_all(device);

    if let Some(path) = folder {
        cleanup_sync_root_dir(&path);
        // It was open until now: what's still there is easily forgotten.
        if let Some(root) = removed {
            if left.unsent > 0 {
                tell_kept(device, &root.name, left.unsent, &path);
            }
            if left.copies > 0 {
                tell_copies(device, &root.name, &path);
            }
        }
    }
    if let Some(base) = base_sync_dir() {
        let _ = std::fs::remove_dir(&base);
    }
    true
}

/// Says once that the folder a version before 0.1.9 used for this phone holds files that never
/// reached it. Nobody noted whose it is, so the phone gets another ([`owners`]).
#[cfg(windows)]
fn tell_old(device: DeviceId, name: &str, folder: &str) {
    if let Some((path, unsent)) = base_sync_dir().and_then(|base| owners::old_unsent(folder, &base)) {
        tell_kept(device, name, unsent, &path);
    }
}

/// Says where a phone's downloaded files are, now that its folder is a normal one.
#[cfg(windows)]
fn tell_copies(device: DeviceId, name: &str, folder: &Path) {
    platform::toast::show(platform::toast::Toast {
        device: crate::transfers::TOAST_GROUP.into(),
        key: format!("storage-copies-{device}"),
        title: tr!("Storage", "Downloaded files from %1 stay", name),
        body: tr!("Storage", "Still on this PC, in %1.", folder.display()),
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

/// Says where files are that never reached the phone.
#[cfg(windows)]
fn tell_kept(device: DeviceId, name: &str, kept: usize, folder: &Path) {
    platform::toast::remove(crate::transfers::TOAST_GROUP, &format!("storage-waiting-{device}"));
    platform::toast::show(platform::toast::Toast {
        device: crate::transfers::TOAST_GROUP.into(),
        key: format!("storage-kept-{device}"),
        title: if kept == 1 {
            tr!("Storage", "1 file never reached %1", name)
        } else {
            tr!("Storage", "%1 files never reached %2", kept, name)
        },
        body: tr!("Storage", "Still on this PC, in %1.", folder.display()),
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

/// Clears the phone's folder of what's only on the phone. Every file with
/// data here stays: one that never reached the phone, one that was
/// downloaded ([`copies::let_go`]), and one Windows can't say anything
/// about. Returns how many stay.
#[cfg(windows)]
fn cleanup_sync_root_dir(path: &Path) -> usize {
    let _sees = SeesPlaceholders::here();
    fn clear(dir: &Path) -> usize {
        let mut kept = 0;
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if entry.file_type().is_ok_and(|t| t.is_dir()) {
                kept += clear(&path);
                let _ = std::fs::remove_dir(&path);
            } else if local_state(&path) == LocalState::Mirror && file_data_at(&path) == FileData::OnPhone {
                let _ = std::fs::remove_file(&path);
            } else {
                kept += 1;
            }
        }
        kept
    }
    if !path.exists() {
        return 0;
    }
    let kept = clear(path);
    if kept > 0 {
        tracing::info!(kept, "kept the files that are on this PC in a phone's old folder");
    } else {
        let _ = std::fs::remove_dir(path);
    }
    kept
}

#[cfg(windows)]
fn register_and_connect(device: DeviceId, name: &str, root_path: &Path, online: bool) -> Result<(), String> {
    std::fs::create_dir_all(root_path).map_err(|e| format!("create sync root dir: {e}"))?;

    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let icon_resource = format!("{},0", exe.display());

    let info = StorageProviderSyncRootInfo::new().map_err(|e| format!("SyncRootInfo::new: {e}"))?;
    info.SetId(&sync_root_id(device)).map_err(|e| format!("SetId: {e}"))?;

    let folder = StorageFolder::GetFolderFromPathAsync(&HSTRING::from(root_path.as_os_str()))
        .map_err(|e| format!("GetFolderFromPathAsync: {e}"))?
        .join()
        .map_err(|e| format!("GetFolderFromPathAsync.join: {e}"))?;
    info.SetPath(&folder).map_err(|e| format!("SetPath: {e}"))?;
    info.SetDisplayNameResource(&HSTRING::from(name)).map_err(|e| format!("SetDisplayNameResource: {e}"))?;
    info.SetIconResource(&HSTRING::from(&icon_resource)).map_err(|e| format!("SetIconResource: {e}"))?;
    info.SetVersion(&HSTRING::from(env!("CARGO_PKG_VERSION"))).map_err(|e| format!("SetVersion: {e}"))?;
    info.SetHydrationPolicy(StorageProviderHydrationPolicy::Full)
        .map_err(|e| format!("SetHydrationPolicy: {e}"))?;
    info.SetHydrationPolicyModifier(StorageProviderHydrationPolicyModifier::None)
        .map_err(|e| format!("SetHydrationPolicyModifier: {e}"))?;
    info.SetPopulationPolicy(StorageProviderPopulationPolicy::Full)
        .map_err(|e| format!("SetPopulationPolicy: {e}"))?;
    info.SetInSyncPolicy(
        StorageProviderInSyncPolicy::FileCreationTime | StorageProviderInSyncPolicy::DirectoryCreationTime,
    )
    .map_err(|e| format!("SetInSyncPolicy: {e}"))?;
    info.SetHardlinkPolicy(StorageProviderHardlinkPolicy::None)
        .map_err(|e| format!("SetHardlinkPolicy: {e}"))?;
    info.SetShowSiblingsAsGroup(false).map_err(|e| format!("SetShowSiblingsAsGroup: {e}"))?;
    // "Always keep on this device" and "Free up space" in File Explorer's menu ([`space`]). The
    // folder is worth having without them.
    if let Err(error) = info.SetAllowPinning(true) {
        tracing::warn!(%error, "File Explorer won't offer to free up space in a phone's folder");
    }

    let context_buf = CryptographicBuffer::ConvertStringToBinary(
        &HSTRING::from(device.to_string()),
        BinaryStringEncoding::Utf8,
    )
    .map_err(|e| format!("ConvertStringToBinary: {e}"))?;
    info.SetContext(&context_buf).map_err(|e| format!("SetContext: {e}"))?;

    StorageProviderSyncRootManager::Register(&info).map_err(|e| format!("Register: {e}"))?;

    let id_str = format!("{PROVIDER_PREFIX}{device}");
    if let Err(error) = platform::thumb_pipe::register_sync_root_thumbnail_provider(&id_str) {
        tracing::warn!(
            device = %device.short(),
            %error,
            "can't register Explorer thumbnail provider on sync root"
        );
    }

    let callbacks = [
        CF_CALLBACK_REGISTRATION {
            Type: CF_CALLBACK_TYPE_FETCH_PLACEHOLDERS,
            Callback: Some(on_fetch_placeholders),
        },
        CF_CALLBACK_REGISTRATION { Type: CF_CALLBACK_TYPE_FETCH_DATA, Callback: Some(on_fetch_data) },
        CF_CALLBACK_REGISTRATION { Type: CF_CALLBACK_TYPE_NOTIFY_RENAME, Callback: Some(on_notify_rename) },
        CF_CALLBACK_REGISTRATION { Type: CF_CALLBACK_TYPE_NOTIFY_DELETE, Callback: Some(on_notify_delete) },
        CF_CALLBACK_REGISTRATION {
            Type: CF_CALLBACK_TYPE_NOTIFY_DELETE_COMPLETION,
            Callback: Some(on_notify_delete_completion),
        },
        CF_CALLBACK_REGISTRATION { Type: CF_CALLBACK_TYPE_NONE, Callback: None },
    ];

    // Keep one interned DeviceId allocation per paired device for the process
    // lifetime so async cfapi callbacks always read a valid DeviceId and
    // reconnects do not allocate a new Box each time.
    let ctx_ptr = intern_device_id(device);
    let wide_root = to_wide_null(root_path);
    // SAFETY: wide_root is null-terminated, callbacks ends with CF_CALLBACK_TYPE_NONE.
    let connection_key = unsafe {
        CfConnectSyncRoot(
            PCWSTR(wide_root.as_ptr()),
            callbacks.as_ptr(),
            Some(ctx_ptr),
            CF_CONNECT_FLAG_REQUIRE_PROCESS_INFO | CF_CONNECT_FLAG_REQUIRE_FULL_FILE_PATH,
        )
    }
    .map_err(|e| format!("CfConnectSyncRoot: {e}"))?;

    let stop_watcher = Arc::new(AtomicBool::new(false));
    let active = Arc::new(ActiveRoot {
        device,
        name: name.to_owned(),
        root_path: root_path.to_owned(),
        connection_key,
        stop_watcher: stop_watcher.clone(),
        uploads: Mutex::default(),
        upload_slots: tokio::sync::Semaphore::new(UPLOADS_PER_PHONE),
        unmarked: Mutex::default(),
        known: Mutex::new(KnownHere::load(device)),
        renamed: Mutex::default(),
        trying: Mutex::default(),
        uncompared: Mutex::default(),
        telling: AtomicBool::new(false),
        told_waiting: Default::default(),
        refreshing: Mutex::new((false, false)),
        own_deletes: Mutex::default(),
        rechecks: Mutex::default(),
        examined: Mutex::default(),
        removing: Mutex::new(HashMap::new()),
        deletes: Arc::default(),
        taken_back: Mutex::default(),
        unopened: Mutex::default(),
        hidden_left: Mutex::new(
            Names::load(names::file_for(names::HIDDEN, device)).at_most(names::MOST_HIDDEN),
        ),
        away: Mutex::new(Names::load(names::file_for(names::AWAY, device))),
        left: Mutex::new(Names::load(names::file_for(names::LEFT, device))),
        storages: Mutex::new(
            names::file_for(names::STORAGES, device).map(|f| names::read_json(&f)).unwrap_or_default(),
        ),
        noting_storages: AtomicBool::new(false),
        unlisted: Mutex::default(),
        copies: Mutex::new(copies::Copies::load(device)),
        folders_back: Default::default(),
        made: Mutex::new(Names::load(names::file_for(names::MADE, device))),
        seen_there: Mutex::default(),
        aside: Mutex::default(),
        newer: Mutex::default(),
        freeing: Mutex::default(),
        tending: Mutex::default(),
        online: AtomicBool::new(online),
        silent: Arc::default(),
    });

    // Before anybody looks for what has to be sent, and before the phone's next word is heard.
    copies::take_all_back(&active);
    if let Some(map) = active_roots().as_mut() {
        map.insert(device, active.clone());
    }

    start_directory_watcher(active.clone(), stop_watcher);
    // Also with the phone away: what's edited meanwhile is sent when it's back.
    let shown = active.clone();
    core_host::spawn(async move {
        let noting = tokio::task::spawn_blocking(move || {
            note_all_shown(&shown);
            known::forget_missing(&shown);
            known::save(&shown);
        });
        let _ = noting.await;
    });

    if online {
        core_host::spawn(async move {
            // Pre-populate top-level placeholders when connected so opening the
            // sync root in Explorer or inspecting it immediately shows folders,
            // and catch up on the folders shown before.
            refresh_known_folders(active).await;
        });
    }

    tracing::info!(device = %device.short(), "registered phone storage sync root");
    Ok(())
}

#[cfg(windows)]
fn to_wide_null(s: impl AsRef<OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain(std::iter::once(0)).collect()
}

/// A full path for a Windows call, null-terminated. `std::fs` makes long
/// paths work by itself; a direct call needs the `\\?\` form for them.
#[cfg(windows)]
fn wide_path(path: &Path) -> Vec<u16> {
    // A folder's path may need room for a short name after it.
    const LONGEST_PLAIN: usize = 247;
    let text = path.as_os_str();
    let plain = to_wide_null(text);
    if plain.len() <= LONGEST_PLAIN {
        return plain;
    }
    let shown = text.to_string_lossy();
    if shown.starts_with(r"\\?\") || !path.is_absolute() {
        return plain;
    }
    let (prefix, skip) = if shown.starts_with(r"\\") { (r"\\?\UNC\", 2) } else { (r"\\?\", 0) };
    let slash = u16::from(b'/');
    prefix
        .encode_utf16()
        .chain(plain[skip..].iter().map(|c| if *c == slash { u16::from(b'\\') } else { *c }))
        .collect()
}

/// Where the phone's `rel` is on this PC.
#[cfg(windows)]
fn local_path(root_path: &Path, rel: &str) -> PathBuf {
    if rel.is_empty() { root_path.to_path_buf() } else { root_path.join(rel.replace('/', "\\")) }
}

/// Files that never go to the phone by their name: hidden ones, and what
/// Office leaves beside an open document.
#[cfg(windows)]
fn stays_here(name: &str) -> bool {
    name.starts_with('.') || name.starts_with("~$")
}

/// Whether the file or folder at `rel` stays here by its name or that of a folder it's in.
#[cfg(windows)]
fn is_hidden(rel: &str) -> bool {
    rel.split('/').any(stays_here)
}

/// The hidden files among `items` that the phone had, with the hidden folders they're in.
/// One made on the PC never went to the phone, and isn't among them, nor is what was in the
/// phone's trash.
#[cfg(windows)]
fn hidden_from_phone(items: &[Item]) -> HashSet<String> {
    let mut found = HashSet::new();
    for item in items {
        let name = item.rel.rsplit('/').next().unwrap_or(&item.rel);
        if !matches!(item.kind, Kind::File(Some(_))) || is_trash_name(name) {
            continue;
        }
        let mut rel = item.rel.as_str();
        while is_hidden(rel) && found.insert(rel.to_owned()) {
            rel = parent_of(rel);
        }
    }
    found
}

#[cfg(windows)]
unsafe fn pcwstr_to_string(ptr: PCWSTR) -> String {
    if ptr.is_null() {
        return String::new();
    }
    // SAFETY: caller guarantees `ptr` is a valid null-terminated wide string.
    let slice = unsafe { ptr.as_wide() };
    std::ffi::OsString::from_wide(slice).to_string_lossy().into_owned()
}

#[cfg(windows)]
unsafe fn callback_root_and_path(
    info: *const CF_CALLBACK_INFO,
) -> Option<(Arc<ActiveRoot>, String, CF_CONNECTION_KEY, i64, i64)> {
    // SAFETY: Windows passes a valid CF_CALLBACK_INFO pointer to registered callbacks.
    let cb = unsafe { info.as_ref()? };
    if cb.CallbackContext.is_null() {
        return None;
    }
    // SAFETY: CallbackContext points to a leaked `Box<DeviceId>`.
    let device = unsafe { *(cb.CallbackContext as *const DeviceId) };
    let root = get_active_root(&device)?;
    // SAFETY: VolumeDosName and NormalizedPath are valid PCWSTRs in CF_CALLBACK_INFO.
    let vol = unsafe { pcwstr_to_string(cb.VolumeDosName) };
    // SAFETY: NormalizedPath is valid when CF_CONNECT_FLAG_REQUIRE_FULL_FILE_PATH is set.
    let norm = unsafe { pcwstr_to_string(cb.NormalizedPath) };
    let full = PathBuf::from(format!("{vol}{norm}"));
    let rel = relative_path_under_root(&root.root_path, &full)?;
    Some((root, rel, cb.ConnectionKey, cb.TransferKey, cb.RequestKey))
}

/// What a callback's answer needs, also when its phone or path isn't known
/// here. Unanswered, Windows would keep whoever asked waiting for a minute.
#[cfg(windows)]
unsafe fn callback_keys(info: *const CF_CALLBACK_INFO) -> Option<(CF_CONNECTION_KEY, i64, i64)> {
    // SAFETY: Windows passes a valid CF_CALLBACK_INFO pointer to registered callbacks.
    let cb = unsafe { info.as_ref()? };
    Some((cb.ConnectionKey, cb.TransferKey, cb.RequestKey))
}

/// The phone's version of the file the callback is about, as its placeholder
/// was made.
#[cfg(windows)]
unsafe fn callback_version(cb: &CF_CALLBACK_INFO) -> Option<PhoneVersion> {
    if cb.FileIdentity.is_null() {
        return None;
    }
    // SAFETY: Windows keeps the identity valid for the callback, this long.
    version_in(unsafe {
        std::slice::from_raw_parts(cb.FileIdentity.cast::<u8>(), cb.FileIdentityLength as usize)
    })
}

/// Whether this app itself caused what the callback is about.
#[cfg(windows)]
unsafe fn by_this_app(info: *const CF_CALLBACK_INFO) -> bool {
    // SAFETY: as above; ProcessInfo is set with CF_CONNECT_FLAG_REQUIRE_PROCESS_INFO, or null.
    unsafe { info.as_ref().and_then(|cb| cb.ProcessInfo.as_ref()) }
        .is_some_and(|process| process.ProcessId == std::process::id())
}

/// Whether File Explorer caused what the callback is about.
#[cfg(windows)]
unsafe fn by_explorer(info: *const CF_CALLBACK_INFO) -> bool {
    // SAFETY: as in `by_this_app`; the path is null or a null-terminated string.
    unsafe {
        info.as_ref()
            .and_then(|cb| cb.ProcessInfo.as_ref())
            .is_some_and(|process| is_explorer(&pcwstr_to_string(process.ImagePath)))
    }
}

#[cfg(windows)]
fn is_explorer(image: &str) -> bool {
    image.rsplit('\\').next().is_some_and(|name| name.eq_ignore_ascii_case("explorer.exe"))
}

/// Shows a test what Windows reported. File names never go to the log.
#[cfg(windows)]
fn told(_what: &str, _rel: &str) {
    #[cfg(test)]
    {
        println!("      [{_what}] {_rel}");
        lock(&TOLD).push((_what.to_owned(), _rel.to_owned()));
    }
}

/// All that [`told`] was given.
#[cfg(all(windows, test))]
static TOLD: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());

#[cfg(windows)]
fn make_op_info(
    connection_key: CF_CONNECTION_KEY,
    transfer_key: i64,
    request_key: i64,
    op_type: CF_OPERATION_TYPE,
) -> CF_OPERATION_INFO {
    CF_OPERATION_INFO {
        StructSize: std::mem::size_of::<CF_OPERATION_INFO>() as u32,
        Type: op_type,
        ConnectionKey: connection_key,
        TransferKey: transfer_key,
        CorrelationVector: std::ptr::null(),
        SyncStatus: std::ptr::null(),
        RequestKey: request_key,
    }
}

#[cfg(windows)]
fn catch_callback(f: impl FnOnce()) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
}

#[cfg(windows)]
unsafe extern "system" fn on_fetch_placeholders(
    callback_info: *const CF_CALLBACK_INFO,
    _callback_parameters: *const CF_CALLBACK_PARAMETERS,
) {
    catch_callback(|| {
        // SAFETY: callback_info is provided by Windows cfapi.
        let Some((root, rel_path, connection_key, transfer_key, request_key)) =
            (unsafe { callback_root_and_path(callback_info) })
        else {
            // SAFETY: as above.
            if let Some((connection, transfer, request)) = unsafe { callback_keys(callback_info) } {
                ack_placeholders_failed(connection, transfer, request, STATUS_CLOUD_NETWORK_UNAVAILABLE);
            }
            return;
        };
        told("Windows asks what's in", &rel_path);
        // Already gone from the phone (a folder on its way to the Recycle
        // Bin): what's on the PC is all there is to list.
        if is_gone(&root, &rel_path) {
            transfer_placeholders(connection_key, transfer_key, request_key, &[]);
            return;
        }

        core_host::spawn(async move {
            let Some(node) = core_host::node() else {
                ack_placeholders_failed(
                    connection_key,
                    transfer_key,
                    request_key,
                    STATUS_CLOUD_NETWORK_UNAVAILABLE,
                );
                return;
            };
            let (device, folder, silent) = (root.device, rel_path.clone(), root.silent.clone());
            let listing = async move {
                let listed = list_for_mount(&node, device, &folder, Some(silent)).await;
                listed.map_err(|e| match &*e {
                    nectarlink_core::Error::Timeout => nectarlink_core::Error::Timeout,
                    nectarlink_core::Error::Denied => nectarlink_core::Error::Denied,
                    nectarlink_core::Error::Unsupported => nectarlink_core::Error::Unsupported,
                    other => nectarlink_core::Error::Internal(other.to_string()),
                })
            };
            match list_for_program(root.silent.clone(), listing_turn(device), listing).await {
                Ok((listed, changed)) => {
                    transfer_placeholders(connection_key, transfer_key, request_key, &listed.entries);
                    // Windows finishes the folder once it has the answer.
                    tokio::time::sleep(Duration::from_millis(500)).await;
                    let (shown, folder) = (root.clone(), rel_path.clone());
                    let _ = tokio::task::spawn_blocking(move || note_shown(&shown, &folder)).await;
                    if changed {
                        reread_changed(root, rel_path).await;
                    }
                }
                Err(e) => {
                    tracing::debug!(
                        device = %root.device.short(),
                        error = %e,
                        "fetch placeholders failed"
                    );
                    let status = failure_status(root.device, &e);
                    ack_placeholders_failed(connection_key, transfer_key, request_key, status);
                }
            }
        });
    });
}

#[cfg(windows)]
fn transfer_placeholders(
    connection_key: CF_CONNECTION_KEY,
    transfer_key: i64,
    request_key: i64,
    entries: &[StorageEntry],
) {
    // One name Windows can't store fails the whole listing, and the
    // folder would stay empty.
    let entries: Vec<&StorageEntry> = entries.iter().filter(|e| shows_here(e)).collect();
    let mut wide_names: Vec<Vec<u16>> = Vec::with_capacity(entries.len());
    let mut identities: Vec<Vec<u8>> = Vec::with_capacity(entries.len());
    for entry in &entries {
        wide_names.push(to_wide_null(&entry.name));
        identities.push(identity_for(entry));
    }

    let mut create_infos: Vec<CF_PLACEHOLDER_CREATE_INFO> = entries
        .iter()
        .enumerate()
        .map(|(i, entry)| build_placeholder_create_info(entry, &wide_names[i], &identities[i]))
        .collect();

    let op_info =
        make_op_info(connection_key, transfer_key, request_key, CF_OPERATION_TYPE_TRANSFER_PLACEHOLDERS);
    let mut op_params = CF_OPERATION_PARAMETERS {
        ParamSize: std::mem::size_of::<CF_OPERATION_PARAMETERS>() as u32,
        Anonymous: CF_OPERATION_PARAMETERS_0 {
            TransferPlaceholders: windows::Win32::Storage::CloudFilters::CF_OPERATION_PARAMETERS_0_4 {
                Flags: CF_OPERATION_TRANSFER_PLACEHOLDERS_FLAG_DISABLE_ON_DEMAND_POPULATION,
                CompletionStatus: STATUS_SUCCESS,
                PlaceholderTotalCount: create_infos.len() as i64,
                PlaceholderArray: if create_infos.is_empty() {
                    std::ptr::null_mut()
                } else {
                    create_infos.as_mut_ptr()
                },
                PlaceholderCount: create_infos.len() as u32,
                EntriesProcessed: 0,
            },
        },
    };
    // SAFETY: op_info and op_params point to valid stack structures and buffers.
    if let Err(error) = unsafe { CfExecute(&op_info, &mut op_params) } {
        // The request stays open until it's answered, and Explorer waits
        // on it for a minute: answer it as failed instead.
        tracing::warn!(%error, count = entries.len(), "listing a phone folder failed");
        ack_placeholders_failed(connection_key, transfer_key, request_key, STATUS_CLOUD_UNSUCCESSFUL);
    } else {
        note_not_made(&create_infos, &Reasons::default());
    }
}

/// Logs what Windows didn't take of the placeholders it was given: it answers
/// for each on its own, and as a whole it may still say all went well.
///
/// `missing`: why each was thought not to be there, where that was looked up.
#[cfg(windows)]
fn note_not_made(made: &[CF_PLACEHOLDER_CREATE_INFO], missing: &Reasons) {
    let mut codes = Reasons::default();
    for result in made.iter().map(|info| info.Result).filter(|r| r.is_err()) {
        codes.add(code_text(result));
    }
    if !codes.0.is_empty() {
        tracing::warn!(
            failed = codes.0.values().sum::<usize>(),
            count = made.len(),
            %codes,
            %missing,
            "Windows didn't take some of a phone folder's files"
        );
    }
}

/// How many files each reason holds for, for the log: never which ones.
#[cfg(windows)]
#[derive(Default)]
struct Reasons(std::collections::BTreeMap<String, usize>);

#[cfg(windows)]
impl Reasons {
    fn add(&mut self, reason: impl Into<String>) {
        *self.0.entry(reason.into()).or_default() += 1;
    }
}

#[cfg(windows)]
impl std::fmt::Display for Reasons {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for (i, (reason, count)) in self.0.iter().enumerate() {
            write!(f, "{}{reason}: {count}", if i == 0 { "" } else { ", " })?;
        }
        Ok(())
    }
}

#[cfg(windows)]
fn code_text(code: windows::core::HRESULT) -> String {
    format!("{:#010X}", code.0)
}

/// What Explorer is told when the phone couldn't list or read something.
/// A refusal (storage access off, or no All files access) isn't a network
/// problem: it's "access denied", and NectarLink says what to turn on.
#[cfg(windows)]
fn failure_status(device: DeviceId, error: &nectarlink_core::Error) -> NTSTATUS {
    match error {
        nectarlink_core::Error::Denied | nectarlink_core::Error::Unsupported => {
            explain_refusal(device, matches!(error, nectarlink_core::Error::Unsupported), false);
            STATUS_ACCESS_DENIED
        }
        _ => STATUS_CLOUD_NETWORK_UNAVAILABLE,
    }
}

/// Says on this PC why the phone's folder won't open, or with `changing` why
/// it won't take a change, at most every ten minutes per phone (Explorer asks
/// again for every folder it shows).
#[cfg(windows)]
fn explain_refusal(device: DeviceId, no_all_files_access: bool, changing: bool) {
    static SHOWN: Mutex<Option<std::collections::HashMap<DeviceId, std::time::Instant>>> = Mutex::new(None);
    {
        let mut shown = lock(&SHOWN);
        let shown = shown.get_or_insert_with(Default::default);
        if shown.get(&device).is_some_and(|at| at.elapsed() < std::time::Duration::from_secs(600)) {
            return;
        }
        shown.insert(device, std::time::Instant::now());
    }
    let name = core_host::host().hub.read(|s| s.name_of(&device)).unwrap_or_else(|| tr!("App", "your phone"));
    let is_pc = core_host::host().hub.read(|s| {
        s.devices.iter().find(|d| d.id == device).is_some_and(|d| {
            use nectarlink_core::DeviceKind;
            matches!(d.info.kind, DeviceKind::Desktop | DeviceKind::Laptop | DeviceKind::Server)
        })
    });
    let title = if is_pc && changing {
        tr!("Storage", "%1's folders can't be changed from here", name)
    } else {
        tr!("Storage", "%1's files aren't shared with this PC", name)
    };
    let body = if is_pc && changing {
        tr!("Storage", "You can open and copy its files. What you add or change stays on this PC.")
    } else if is_pc {
        tr!(
            "Storage",
            "On that PC, open Settings › Files. Turn on “Your PC in your pocket”, and “See this PC's folders” for this one."
        )
    } else if no_all_files_access {
        tr!("Storage", "On the phone, allow All files access for NectarLink.")
    } else {
        tr!("Storage", "On the phone, turn on Browse this phone's storage for this PC in NectarLink.")
    };
    crate::platform::toast::show(crate::platform::toast::Toast {
        device: crate::transfers::TOAST_GROUP.into(),
        key: format!("storage-refused-{device}"),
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
    });
}

#[cfg(windows)]
fn ack_placeholders_failed(
    connection_key: CF_CONNECTION_KEY,
    transfer_key: i64,
    request_key: i64,
    status: NTSTATUS,
) {
    let op_info =
        make_op_info(connection_key, transfer_key, request_key, CF_OPERATION_TYPE_TRANSFER_PLACEHOLDERS);
    let mut op_params = CF_OPERATION_PARAMETERS {
        ParamSize: std::mem::size_of::<CF_OPERATION_PARAMETERS>() as u32,
        Anonymous: CF_OPERATION_PARAMETERS_0 {
            TransferPlaceholders: windows::Win32::Storage::CloudFilters::CF_OPERATION_PARAMETERS_0_4 {
                Flags: windows::Win32::Storage::CloudFilters::CF_OPERATION_TRANSFER_PLACEHOLDERS_FLAGS(0),
                CompletionStatus: status,
                PlaceholderTotalCount: 0,
                PlaceholderArray: std::ptr::null_mut(),
                PlaceholderCount: 0,
                EntriesProcessed: 0,
            },
        },
    };
    // SAFETY: op_info and op_params are valid.
    let _ = unsafe { CfExecute(&op_info, &mut op_params) };
}

#[cfg(windows)]
fn placeholder_metadata(is_dir: bool, size: u64, modified: i64) -> CF_FS_METADATA {
    let ticks = unix_ms_to_filetime_ticks(modified);
    CF_FS_METADATA {
        BasicInfo: FILE_BASIC_INFO {
            CreationTime: ticks,
            LastAccessTime: ticks,
            LastWriteTime: ticks,
            ChangeTime: ticks,
            FileAttributes: if is_dir { FILE_ATTRIBUTE_DIRECTORY.0 } else { FILE_ATTRIBUTE_NORMAL.0 },
        },
        FileSize: if is_dir { 0 } else { size as i64 },
    }
}

/// What the placeholder of a listed file or folder carries.
#[cfg(windows)]
fn identity_for(entry: &StorageEntry) -> Vec<u8> {
    if entry.is_dir {
        return identity_of(None);
    }
    let version = PhoneVersion::listed(entry);
    identity_with_size(Some(version), version.size)
}

#[cfg(windows)]
fn build_placeholder_create_info(
    entry: &StorageEntry,
    wide_name: &[u16],
    identity: &[u8],
) -> CF_PLACEHOLDER_CREATE_INFO {
    CF_PLACEHOLDER_CREATE_INFO {
        RelativeFileName: PCWSTR(wide_name.as_ptr()),
        FsMetadata: placeholder_metadata(entry.is_dir, entry.size, entry.modified),
        FileIdentity: identity.as_ptr().cast(),
        FileIdentityLength: identity.len() as u32,
        Flags: CF_PLACEHOLDER_CREATE_FLAG_MARK_IN_SYNC,
        Result: windows::core::HRESULT(0),
        CreateUsn: 0,
    }
}

#[cfg(windows)]
unsafe extern "system" fn on_fetch_data(
    callback_info: *const CF_CALLBACK_INFO,
    callback_parameters: *const CF_CALLBACK_PARAMETERS,
) {
    catch_callback(|| {
        // SAFETY: callback_info and callback_parameters are provided by Windows cfapi.
        let Some((root, rel_path, connection_key, transfer_key, request_key)) =
            (unsafe { callback_root_and_path(callback_info) })
        else {
            // SAFETY: as above.
            if let Some((connection, transfer, request)) = unsafe { callback_keys(callback_info) } {
                ack_data_failed(connection, transfer, request, 0, STATUS_CLOUD_NETWORK_UNAVAILABLE);
            }
            return;
        };
        let Some(params) = (unsafe { callback_parameters.as_ref() }) else {
            return;
        };
        // SAFETY: Union variant matches CF_CALLBACK_TYPE_FETCH_DATA.
        let fetch = unsafe { params.Anonymous.FetchData };
        let required_offset = fetch.RequiredFileOffset.max(0) as u64;
        let required_length = fetch.RequiredLength.max(0) as u64;
        // SAFETY: callback_info is valid, as above, for the whole callback.
        let (shown_size, shown_version) = unsafe { callback_info.as_ref() }
            .map_or((0, None), |cb| (cb.FileSize.max(0) as u64, unsafe { callback_version(cb) }));

        core_host::spawn(async move {
            // The new version of a file that's kept here came before the old one went.
            if let Some(version) = shown_version
                && let Some(came) = newer::ready(root.device, &rel_path, version)
            {
                let keys = (connection_key, transfer_key, request_key);
                let given = tokio::task::spawn_blocking(move || {
                    newer::hand_over(keys, &came, required_offset, required_length)
                });
                if given.await.unwrap_or(false) {
                    lock(&root.known).note(&rel_path, version);
                    return;
                }
            }
            let Some(node) = core_host::node() else {
                ack_data_failed(
                    connection_key,
                    transfer_key,
                    request_key,
                    required_offset as i64,
                    STATUS_CLOUD_NETWORK_UNAVAILABLE,
                );
                return;
            };

            let (meta, mut recv) = match node
                .storage_read_stream(root.device, &rel_path, required_offset, Some(required_length))
                .await
            {
                Ok(res) => res,
                Err(e) => {
                    tracing::debug!(
                        device = %root.device.short(),
                        error = %e,
                        "fetch data stream failed"
                    );
                    ack_data_failed(
                        connection_key,
                        transfer_key,
                        request_key,
                        required_offset as i64,
                        failure_status(root.device, &e),
                    );
                    return;
                }
            };
            let total_size = meta.size;

            // Edited on the phone since this folder was read: with another
            // size it would arrive cut off or short, and in part it would mix
            // two versions. The folder is read again, and the next try gets
            // the new one.
            let current = PhoneVersion { size: meta.size, modified: meta.modified.max(0) };
            let whole = required_offset == 0 && required_length >= shown_size;
            let same = shown_version.is_none_or(|shown| shown == current);
            if meta.size != shown_size || (!same && !whole) {
                ack_data_failed(
                    connection_key,
                    transfer_key,
                    request_key,
                    required_offset as i64,
                    STATUS_CLOUD_UNSUCCESSFUL,
                );
                // Whoever asked still has the file open for a moment.
                tokio::time::sleep(Duration::from_secs(1)).await;
                let folder = parent_of(&rel_path).to_owned();
                reread_changed(root, folder).await;
                return;
            }

            if required_length == 0 {
                let _ = transfer_data_chunk(
                    connection_key,
                    transfer_key,
                    request_key,
                    &[],
                    required_offset as i64,
                    STATUS_SUCCESS,
                );
                return;
            }

            let mut current_offset = required_offset;
            let mut remaining = required_length;
            let mut buf = Vec::with_capacity(HYDRATE_CHUNK_BYTES);

            while remaining > 0 {
                let want = (remaining as usize).min(HYDRATE_CHUNK_BYTES);
                buf.clear();
                while buf.len() < want {
                    match recv.read_chunk(want - buf.len()).await {
                        Ok(Some(chunk)) => buf.extend_from_slice(&chunk),
                        Ok(None) => break,
                        Err(e) => {
                            tracing::debug!(error = %e, "hydration stream read error");
                            ack_data_failed(
                                connection_key,
                                transfer_key,
                                request_key,
                                current_offset as i64,
                                STATUS_CLOUD_NETWORK_UNAVAILABLE,
                            );
                            return;
                        }
                    }
                }
                if buf.is_empty() {
                    break;
                }
                moving::FOLDER.moved();
                let len = buf.len() as u64;
                let completed = (current_offset + len).min(total_size);
                // SAFETY: valid connection_key and transfer_key during active fetch.
                let _ = unsafe {
                    CfReportProviderProgress(
                        connection_key,
                        transfer_key,
                        total_size as i64,
                        completed as i64,
                    )
                };
                if !transfer_data_chunk(
                    connection_key,
                    transfer_key,
                    request_key,
                    &buf,
                    current_offset as i64,
                    STATUS_SUCCESS,
                ) {
                    return;
                }
                current_offset += len;
                remaining = remaining.saturating_sub(len);
            }
            // All of a newer version by the same size: that's the one shown now.
            if remaining == 0 && !same {
                set_version(&local_path(&root.root_path, &rel_path), current);
            }
            if remaining == 0 && whole {
                lock(&root.known).note(&rel_path, current);
            }
            // The phone's stream ended short: Explorer hears it now, instead
            // of waiting out its own timeout.
            if remaining > 0 {
                ack_data_failed(
                    connection_key,
                    transfer_key,
                    request_key,
                    current_offset as i64,
                    STATUS_CLOUD_NETWORK_UNAVAILABLE,
                );
            }
        });
    });
}

#[cfg(windows)]
fn transfer_data_chunk(
    connection_key: CF_CONNECTION_KEY,
    transfer_key: i64,
    request_key: i64,
    data: &[u8],
    offset: i64,
    status: NTSTATUS,
) -> bool {
    let op_info = make_op_info(connection_key, transfer_key, request_key, CF_OPERATION_TYPE_TRANSFER_DATA);
    let mut op_params = CF_OPERATION_PARAMETERS {
        ParamSize: std::mem::size_of::<CF_OPERATION_PARAMETERS>() as u32,
        Anonymous: CF_OPERATION_PARAMETERS_0 {
            TransferData: windows::Win32::Storage::CloudFilters::CF_OPERATION_PARAMETERS_0_0 {
                Flags: windows::Win32::Storage::CloudFilters::CF_OPERATION_TRANSFER_DATA_FLAGS(0),
                CompletionStatus: status,
                Buffer: if data.is_empty() { std::ptr::null() } else { data.as_ptr().cast() },
                Offset: offset,
                Length: data.len() as i64,
            },
        },
    };
    // SAFETY: op_info and op_params reference valid memory for the duration of CfExecute.
    unsafe { CfExecute(&op_info, &mut op_params) }.is_ok()
}

#[cfg(windows)]
fn ack_data_failed(
    connection_key: CF_CONNECTION_KEY,
    transfer_key: i64,
    request_key: i64,
    offset: i64,
    status: NTSTATUS,
) {
    let _ = transfer_data_chunk(connection_key, transfer_key, request_key, &[], offset, status);
}

#[cfg(windows)]
unsafe extern "system" fn on_notify_rename(
    callback_info: *const CF_CALLBACK_INFO,
    callback_parameters: *const CF_CALLBACK_PARAMETERS,
) {
    catch_callback(|| {
        // SAFETY: callback_info and callback_parameters are provided by Windows cfapi.
        let Some((root, old_rel, connection_key, transfer_key, request_key)) =
            (unsafe { callback_root_and_path(callback_info) })
        else {
            // SAFETY: as above.
            if let Some((connection, transfer, request)) = unsafe { callback_keys(callback_info) } {
                ack_rename(connection, transfer, request, STATUS_CLOUD_NETWORK_UNAVAILABLE);
            }
            return;
        };
        let Some(cb) = (unsafe { callback_info.as_ref() }) else { return };
        let Some(params) = (unsafe { callback_parameters.as_ref() }) else { return };
        // SAFETY: Union variant matches CF_CALLBACK_TYPE_NOTIFY_RENAME.
        let rename = unsafe { params.Anonymous.Rename };
        // SAFETY: VolumeDosName and TargetPath are valid PCWSTRs.
        let vol = unsafe { pcwstr_to_string(cb.VolumeDosName) };
        let target_norm = unsafe { pcwstr_to_string(rename.TargetPath) };
        let target_full = PathBuf::from(format!("{vol}{target_norm}"));
        let new_rel = relative_path_under_root(&root.root_path, &target_full);
        let flags = rename.Flags;
        // SAFETY: as above.
        let version = unsafe { callback_version(cb) };
        let is_dir = (flags.0 & CF_CALLBACK_RENAME_FLAG_IS_DIRECTORY.0) != 0;
        // Out of the phone's folder, like into the Recycle Bin: the PC keeps
        // it, so it leaves the phone.
        let moving_out = new_rel.is_none()
            && !old_rel.is_empty()
            && (flags.0 & CF_CALLBACK_RENAME_FLAG_SOURCE_IN_SCOPE.0) != 0;
        let to_recycle_bin = in_recycle_bin(&target_full);

        core_host::spawn(async move {
            let Some(node) = core_host::node() else {
                ack_rename(connection_key, transfer_key, request_key, STATUS_CLOUD_NETWORK_UNAVAILABLE);
                return;
            };
            let (status, left) = match new_rel {
                Some(new_rel) if !old_rel.is_empty() && !new_rel.is_empty() => {
                    // Never replacing: a phone file this folder hasn't listed yet
                    // must not be overwritten unseen. What was just deleted goes first, or
                    // it would be looked for under the old name, or be in the way.
                    let settled = async {
                        for rel in [&old_rel, &new_rel] {
                            root.deletes.none_in(rel).await;
                            root.deletes.none_over(rel).await;
                        }
                    };
                    let _ = tokio::time::timeout(RENAME_WAIT, settled).await;
                    if parent_of(&new_rel) != parent_of(&old_rel)
                        && let Err(error) = note_lost_folders(&root, &node, &new_rel).await
                    {
                        tracing::debug!(%error, "can't look at the folder something moves into");
                    }
                    // Renamed, Windows doesn't call it in sync any more.
                    let copy = if is_dir {
                        None
                    } else {
                        let (root, rel) = (root.clone(), old_rel.clone());
                        let look = move || phones_copy(&root, &rel, &local_path(&root.root_path, &rel));
                        tokio::task::spawn_blocking(look).await.ok().flatten()
                    };
                    let status = match node.storage_rename(root.device, &old_rel, &new_rel, false).await {
                        Ok(()) => {
                            note_renamed(&mut lock(&root.renamed), &old_rel, &new_rel, copy);
                            let mut known = lock(&root.known);
                            known.moved(&old_rel, &new_rel);
                            lock(&root.left).moved(&old_rel, &new_rel);
                            lock(&root.made).moved(&old_rel, &new_rel);
                            // Read again before anything there counts as deleted.
                            lock(&root.storages).retain(|rel, _| !is_within(rel, &old_rel));
                            if let Some(version) = version {
                                known.note(&new_rel, version);
                            }
                            STATUS_SUCCESS
                        }
                        Err(nectarlink_core::Error::Offline) => STATUS_CLOUD_NETWORK_UNAVAILABLE,
                        Err(nectarlink_core::Error::Denied) => STATUS_ACCESS_DENIED,
                        Err(nectarlink_core::Error::Unsupported) => {
                            explain_refusal(root.device, true, true);
                            STATUS_ACCESS_DENIED
                        }
                        Err(e) => {
                            tracing::warn!(error = %e, "the phone couldn't move or rename a file");
                            STATUS_CLOUD_UNSUCCESSFUL
                        }
                    };
                    (status, None)
                }
                None if moving_out => {
                    match leave_phone_folder(&root, &node, &old_rel, is_dir, to_recycle_bin).await {
                        Ok(left) => (STATUS_SUCCESS, Some(left)),
                        Err(status) => (status, None),
                    }
                }
                _ => (STATUS_ACCESS_DENIED, None),
            };
            ack_rename(connection_key, transfer_key, request_key, status);
            if let Some(left) = left {
                left.delete_once_moved(&node).await;
            }
        });
    });
}

/// What a file is, to tell later whether anybody wrote to it since.
#[cfg(windows)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Content {
    id: u64,
    size: u64,
    written: u64,
    /// How many bytes Windows counts as changed here.
    changed: i64,
}

#[cfg(windows)]
fn content_in(handle: HANDLE) -> Option<Content> {
    let FileStamp { size, written, .. } = stamp_of(handle)?;
    // As in `read_placeholder_info`.
    let mut buffer = [0u64; 520];
    let mut returned = 0u32;
    // SAFETY: handle is open; buffer and returned are valid for the call.
    unsafe {
        CfGetPlaceholderInfo(
            handle,
            CF_PLACEHOLDER_INFO_STANDARD,
            buffer.as_mut_ptr().cast(),
            std::mem::size_of_val(&buffer) as u32,
            Some(&mut returned),
        )
    }
    .ok()?;
    // SAFETY: Windows filled in at least the struct's fixed part.
    let info = unsafe { &*buffer.as_ptr().cast::<CF_PLACEHOLDER_STANDARD_INFO>() };
    Some(Content { id: id_of(handle)?, size, written, changed: info.ModifiedDataSize })
}

/// The file at `path` (`rel` on the phone) as it is, if it's the phone's copy: nobody has changed
/// it here, whether it's downloaded or not. Also one that was, and was only renamed since.
#[cfg(windows)]
fn phones_copy(root: &ActiveRoot, rel: &str, path: &Path) -> Option<Content> {
    // Before its state: a write after this makes it another one, and one before shows in the state.
    let handle = open_shared(path)?;
    let now = content_in(handle);
    // SAFETY: handle came from CreateFileW.
    let _ = unsafe { CloseHandle(handle) };
    let now = now?;
    let same = local_state(path) == LocalState::Mirror
        || lock(&root.renamed).get(&Known::key(rel)).is_some_and(|before| *before == now);
    same.then_some(now)
}

/// Notes that `from`, a file that was `copy` or a folder, is at `to` now.
#[cfg(windows)]
fn note_renamed(renamed: &mut HashMap<String, Content>, from: &str, to: &str, copy: Option<Content>) {
    let (from, to) = (Known::key(from), Known::key(to));
    let inside: Vec<String> = renamed.keys().filter(|key| is_within(key, &from)).cloned().collect();
    for key in inside {
        if let Some(content) = renamed.remove(&key)
            && key != from
        {
            renamed.insert(format!("{to}{}", &key[from.len()..]), content);
        }
    }
    // Whatever was there before isn't any more.
    renamed.remove(&to);
    if let Some(copy) = copy {
        renamed.insert(to, copy);
    }
}

/// Whether the file at `path` was only renamed, here and on the phone: it's marked as the phone's
/// copy again. Sending it would download it first, and bring nothing new.
///
/// It has to be the same file with the same size and date, and as many changed bytes by Windows'
/// own count, with no program that could write to it. Otherwise it's sent like any other.
#[cfg(windows)]
fn still_the_phones(root: &ActiveRoot, rel: &str, path: &Path) -> bool {
    let Some(before) = lock(&root.renamed).remove(&Known::key(rel)) else { return false };
    let Some(handle) = open_unwritten(path) else { return false };
    let marked = content_in(handle) == Some(before)
        && placeholder_info(handle).zip(stamp_of(handle)).is_some_and(|(info, stamp)| {
            let version = info.version.or_else(|| lock(&root.known).get(rel));
            !info.appended_to(stamp) && mark_open_file_sent(handle, true, stamp, version) == Marked::Yes
        });
    // SAFETY: handle came from CreateFileW.
    let _ = unsafe { CloseHandle(handle) };
    marked
}

/// How long a rename in the phone's folder waits for deletes on their way.
#[cfg(windows)]
const RENAME_WAIT: Duration = Duration::from_secs(5);

/// How long the phone gets to answer before something may leave its folder. Windows
/// holds up whoever moves it meanwhile, and gives up after a minute.
#[cfg(windows)]
const LEAVE_WAIT: Duration = Duration::from_secs(10);

/// The same for a folder moved somewhere else, which is read on the phone first, with
/// the folders in it.
#[cfg(windows)]
const LEAVE_FOLDER_WAIT: Duration = Duration::from_secs(20);

/// Lets a file or folder move out of the phone's folder: what leaves is made
/// of plain files, so it opens and can be restored without NectarLink. The
/// phone deletes it once Windows has moved it ([`Left::delete_once_moved`]).
///
/// Explorer deletes for good what's only on the phone and sends the rest
/// to the Recycle Bin, a folder after the files in it. Anything in a
/// folder that's still only on the phone is dropped before it goes, or it
/// would land in the Bin empty. Moved anywhere else, a file or folder
/// must be all here, or the rest would be lost, and the phone must have
/// nothing in it that isn't shown here: the move is refused, and the folder
/// read again. On the way to the Recycle Bin, that stays on the phone and
/// shows up here again.
///
/// The phone has everything until the end: whatever goes wrong before,
/// the files are made placeholders again.
#[cfg(windows)]
async fn leave_phone_folder(
    root: &Arc<ActiveRoot>,
    node: &nectarlink_core::Node,
    rel: &str,
    is_dir: bool,
    to_recycle_bin: bool,
) -> Result<Left, NTSTATUS> {
    if !root.online.load(Ordering::Relaxed) {
        return Err(STATUS_CLOUD_NETWORK_UNAVAILABLE);
    }
    if !node.peer_offers(root.device, nectarlink_core::STORAGE_WRITE) {
        explain_refusal(root.device, true, true);
        return Err(STATUS_ACCESS_DENIED);
    }
    // Marked before the phone is asked: the change it reports for the
    // parent folder then leaves this one be. Something in it that left just
    // before may still have its own mark.
    let mut leaving = Leaving::start(root, rel);
    if leaving.is_none() {
        let _ = tokio::time::timeout(LEAVE_WAIT, root.deletes.none_in(rel)).await;
        leaving = Leaving::start(root, rel);
    }
    let Some(leaving) = leaving else {
        tracing::debug!("already being removed from the phone's folder");
        return Err(STATUS_CLOUD_UNSUCCESSFUL);
    };
    let path = leaving.path();
    let (walk_root, walk, walk_rel) = (root.clone(), path.clone(), rel.to_owned());
    let items = tokio::task::spawn_blocking(move || {
        if !may_leave(is_dir, to_recycle_bin, || all_here(&walk, is_dir)) {
            tracing::warn!("only what's downloaded can be moved out of the phone's folder");
            return Err(STATUS_ACCESS_DENIED);
        }
        items_at(&walk_root.known, &walk, &walk_rel, is_dir).map_err(|e| {
            tracing::warn!(error = %e, "can't read what leaves the phone's folder");
            STATUS_CLOUD_UNSUCCESSFUL
        })
    })
    .await
    .unwrap_or(Err(STATUS_CLOUD_UNSUCCESSFUL))?;

    let asked = async {
        if to_recycle_bin {
            // Only whether it answers: each file is compared before it's deleted.
            return phone_version(node, root.device, rel).await.map(|_| true);
        }
        root.deletes.none_in(rel).await;
        phone_has_only(node, root.device, &root.deletes, &items).await
    };
    let wait = if is_dir && !to_recycle_bin { LEAVE_FOLDER_WAIT } else { LEAVE_WAIT };
    let only_shown = tokio::time::timeout(wait, asked).await.unwrap_or(Err(nectarlink_core::Error::Timeout));
    match only_shown {
        Ok(true) => {}
        Ok(false) => {
            tracing::warn!("the phone has more in what's moved out of its folder than is shown here");
            drop(leaving);
            let mut folders = vec![parent_of(rel).to_owned()];
            let listed = Kind::Folder { listed: true };
            folders.extend(items.into_iter().filter(|item| item.kind == listed).map(|item| item.rel));
            let root = root.clone();
            core_host::spawn(async move {
                // Whoever moved it still has it open for a moment.
                tokio::time::sleep(Duration::from_secs(1)).await;
                for folder in folders {
                    reread_changed(root.clone(), folder).await;
                }
            });
            return Err(STATUS_CLOUD_UNSUCCESSFUL);
        }
        Err(e) => return Err(delete_status(Err(e))),
    }

    let walk = path.clone();
    let made_plain = tokio::task::spawn_blocking(move || {
        make_files_plain(&walk, is_dir, to_recycle_bin).map_err(|e| {
            tracing::warn!(error = %e, "couldn't turn files leaving the phone's folder into plain files");
            STATUS_CLOUD_UNSUCCESSFUL
        })
    })
    .await
    .unwrap_or(Err(STATUS_CLOUD_UNSUCCESSFUL))?;

    leaving.mark_gone();
    let left = Left { deleting: root.deletes.begin(rel), leaving, items, made_plain };
    // Windows may report what's dropped well after.
    note_own_delete(root, rel);
    let ready = tokio::task::spawn_blocking(move || {
        if is_dir && to_recycle_bin {
            drop_cloud_only(&path)?;
        }
        revert_tree(&path, is_dir)
    })
    .await;
    match ready {
        Ok(Ok(())) => Ok(left),
        failed => {
            if let Ok(Err(e)) = failed {
                tracing::warn!(error = %e, "couldn't ready an item to leave the phone's folder");
            }
            left.stay().await;
            Err(STATUS_CLOUD_UNSUCCESSFUL)
        }
    }
}

/// The item at `path` (`rel` on the phone) with everything in it, as it's shown
/// here, each folder before what it holds. A folder never opened isn't looked
/// into: listing it would fetch it from the phone.
#[cfg(windows)]
fn items_at(known: &Mutex<KnownHere>, path: &Path, rel: &str, is_dir: bool) -> std::io::Result<Vec<Item>> {
    fn walk(
        known: &Mutex<KnownHere>,
        path: &Path,
        rel: String,
        is_dir: bool,
        items: &mut Vec<Item>,
    ) -> std::io::Result<()> {
        if !is_dir {
            let here = version_here(&std::fs::symlink_metadata(path)?);
            let shown = shown_version(path, here).or_else(|| lock(known).get(&rel));
            items.push(Item { rel, kind: Kind::File(shown) });
            return Ok(());
        }
        let listed = listed_here(path);
        items.push(Item { rel: rel.clone(), kind: Kind::Folder { listed } });
        if listed {
            for child in std::fs::read_dir(path)? {
                let child = child?;
                let name = child.file_name().to_string_lossy().into_owned();
                walk(known, &child.path(), format!("{rel}/{name}"), child.file_type()?.is_dir(), items)?;
            }
        }
        Ok(())
    }
    let mut items = Vec::new();
    walk(known, path, rel.to_owned(), is_dir, &mut items)?;
    Ok(items)
}

/// An item that Windows may move out of the phone's folder now, and which the
/// phone still has.
#[cfg(windows)]
struct Left {
    // Dropped in this order: what waits for `deleting` may mark the item anew.
    leaving: Leaving,
    deleting: Deleting,
    items: Vec<Item>,
    made_plain: Vec<MadePlain>,
}

#[cfg(windows)]
impl Left {
    /// Deletes it on the phone once Windows has moved it, so that at no moment
    /// it's nowhere. Not moved after all, it stays as it was.
    async fn delete_once_moved(self, node: &nectarlink_core::Node) {
        if !self.leaving.moved().await {
            tracing::warn!("something that could leave the phone's folder didn't");
            self.stay().await;
            return;
        }
        let Left { leaving, deleting, items, .. } = self;
        let (root, rel) = (leaving.root.clone(), leaving.rel.clone());
        lock(&root.known).forget(&rel);
        lock(&root.hidden_left).add(hidden_from_phone(&items));
        lock(&root.away).forget(|name| is_within(name, &rel));
        copies::forget(&root, &rel);
        root.deletes.none_in(&rel).await;
        delete_left(node, root.device, &root.deletes, items).await;
        drop(leaving);
        drop(deleting);
        // Put back meanwhile, like with Undo: nothing was sent until now.
        if needs_upload(&local_path(&root.root_path, &rel)) {
            queue_upload(&root, rel.clone());
        }
        // What the phone kept shows up again.
        reread_changed(root, parent_of(&rel).to_owned()).await;
    }

    /// It doesn't leave: its files are the phone's copies again, and what was
    /// dropped comes back.
    async fn stay(self) {
        let Left { leaving, deleting, items, made_plain } = self;
        let _ = tokio::task::spawn_blocking(move || restore_placeholders(&made_plain)).await;
        let root = leaving.root.clone();
        drop(leaving);
        drop(deleting);
        // The folders are plain now, and not among the known ones until they're sent.
        let folders = items.into_iter().filter(|item| matches!(item.kind, Kind::Folder { .. }));
        let folders: Vec<String> = folders.map(|item| item.rel).collect();
        core_host::spawn(async move {
            refresh_known_folders(root.clone()).await;
            for folder in folders {
                reread_changed(root.clone(), folder).await;
            }
        });
    }
}

/// An item marked as leaving the phone's folder for as long as this
/// lives, so the mark is cleared on every way out.
#[cfg(windows)]
struct Leaving {
    root: Arc<ActiveRoot>,
    rel: String,
    /// Which item it is: another may take its place as soon as it's gone.
    id: Option<u64>,
}

#[cfg(windows)]
impl Leaving {
    /// Marks `rel`, unless it, a folder it's in, or something in it is
    /// already being removed.
    fn start(root: &Arc<ActiveRoot>, rel: &str) -> Option<Self> {
        // After a file that's being freed, and before the next one is.
        let _freeing = lock(&root.freeing);
        start_removing(root, rel, false).then(|| {
            let id = file_id(&local_path(&root.root_path, rel));
            Leaving { root: root.clone(), rel: rel.to_owned(), id }
        })
    }

    fn path(&self) -> PathBuf {
        self.root.root_path.join(self.rel.replace('/', "\\"))
    }

    /// It's about to go: what's on the PC is all there is to list.
    fn mark_gone(&self) {
        if let Some(gone) = lock(&self.root.removing).get_mut(&self.rel) {
            *gone = true;
        }
    }

    /// Waits until Windows has made the move it was told it may make, for
    /// ten seconds at most. Whether it has.
    async fn moved(&self) -> bool {
        let path = self.path();
        for _ in 0..50 {
            let gone = match std::fs::symlink_metadata(&path) {
                Ok(_) => self.id.is_some() && file_id(&path).is_some_and(|there| self.id != Some(there)),
                Err(e) => e.kind() == std::io::ErrorKind::NotFound,
            };
            if gone {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        false
    }
}

#[cfg(windows)]
impl Drop for Leaving {
    fn drop(&mut self) {
        stop_removing(&self.root, &self.rel);
    }
}

/// Whether an item may move out of the phone's folder. A folder going to
/// the Recycle Bin always may (what's only on the phone is dropped from
/// it first); anything else only when `all_here`.
#[cfg(windows)]
fn may_leave(is_dir: bool, to_recycle_bin: bool, all_here: impl FnOnce() -> bool) -> bool {
    (is_dir && to_recycle_bin) || all_here()
}

/// Whether `path` is inside a drive's Recycle Bin (`C:\$Recycle.Bin\<SID>\...`),
/// where Explorer moves what it deletes.
#[cfg(windows)]
fn in_recycle_bin(path: &Path) -> bool {
    let norm = normalize_win_path(path);
    let mut parts = norm.split('\\').filter(|part| !part.is_empty());
    let _volume = parts.next();
    parts.next().is_some_and(|part| part.eq_ignore_ascii_case("$Recycle.Bin")) && parts.next().is_some()
}

/// Whether `rel` is `dir` or inside it (slash-separated paths in the phone's folder).
#[cfg(windows)]
fn is_within(rel: &str, dir: &str) -> bool {
    rel.strip_prefix(dir).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// Whether `rel` is covered by something being removed, by itself or
/// with a folder it's in. With `only_gone`, only what the phone no
/// longer has counts.
#[cfg(windows)]
fn covered(removing: &HashMap<String, bool>, rel: &str, only_gone: bool) -> bool {
    removing.iter().any(|(dir, gone)| (*gone || !only_gone) && is_within(rel, dir))
}

/// Whether removing `rel` may start: nothing at it, in a folder it's in,
/// or inside it is being removed already.
#[cfg(windows)]
fn may_start_removing(removing: &HashMap<String, bool>, rel: &str) -> bool {
    !removing.keys().any(|dir| is_within(rel, dir) || is_within(dir, rel))
}

/// Marks `rel` as being removed, if [`may_start_removing`] says so;
/// `gone` when the phone no longer has it.
#[cfg(windows)]
fn start_removing(root: &ActiveRoot, rel: &str, gone: bool) -> bool {
    let mut removing = lock(&root.removing);
    if !may_start_removing(&removing, rel) {
        return false;
    }
    removing.insert(rel.to_owned(), gone);
    true
}

#[cfg(windows)]
fn stop_removing(root: &ActiveRoot, rel: &str) {
    lock(&root.removing).remove(rel);
}

/// Whether `rel` is being removed here, by itself or with a folder it's in.
#[cfg(windows)]
fn is_removing(root: &ActiveRoot, rel: &str) -> bool {
    covered(&lock(&root.removing), rel, false)
}

/// Whether `rel` is being removed here and the phone no longer has it.
#[cfg(windows)]
fn is_gone(root: &ActiveRoot, rel: &str) -> bool {
    covered(&lock(&root.removing), rel, true)
}

/// Where a file's data is.
#[cfg(windows)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FileData {
    /// All on the PC: a plain file, whatever its attributes (sparse, or
    /// not sent to the phone yet), or a placeholder that was downloaded.
    Here,
    /// A placeholder with data still only on the phone, all or in part.
    OnPhone,
    /// Windows can't say.
    Unknown,
}

/// Where a file's data is, from its placeholder state and attributes.
/// Only a placeholder can have its data elsewhere. Anything else is
/// here, even when sparse, offline or recall on access, which other
/// software sets on its own files.
#[cfg(windows)]
fn file_data(state: CF_PLACEHOLDER_STATE, attributes: u32) -> FileData {
    const NOT_HERE: u32 = 0x0040_0000 | 0x0004_0000 | 0x0000_1000; // recall on data access, on open, offline
    if state == CF_PLACEHOLDER_STATE_INVALID {
        return FileData::Unknown;
    }
    if (state.0 & CF_PLACEHOLDER_STATE_PLACEHOLDER.0) == 0 {
        return FileData::Here;
    }
    let partial =
        (state.0 & (CF_PLACEHOLDER_STATE_PARTIAL.0 | CF_PLACEHOLDER_STATE_PARTIALLY_ON_DISK.0)) != 0;
    if partial || (attributes & NOT_HERE) != 0 { FileData::OnPhone } else { FileData::Here }
}

/// Where the data of the file at `path` is.
#[cfg(windows)]
fn file_data_at(path: &Path) -> FileData {
    find_attributes(path).map_or(FileData::Unknown, |(attributes, tag)| {
        // SAFETY: plain values read by FindFirstFileW.
        file_data(unsafe { CfGetPlaceholderStateFromAttributeTag(attributes, tag) }, attributes)
    })
}

/// Whether `state` is a placeholder's that Windows could read.
#[cfg(windows)]
fn is_placeholder(state: CF_PLACEHOLDER_STATE) -> bool {
    state != CF_PLACEHOLDER_STATE_INVALID && (state.0 & CF_PLACEHOLDER_STATE_PLACEHOLDER.0) != 0
}

/// Whether a file's data, or everything in a folder, is on the PC. A
/// folder never opened isn't listed: its files are only on the phone.
#[cfg(windows)]
fn all_here(path: &Path, is_dir: bool) -> bool {
    if !is_dir {
        return file_data_at(path) == FileData::Here;
    }
    listed_here(path)
        && std::fs::read_dir(path).is_ok_and(|children| {
            children.flatten().all(|child| {
                let child_is_dir = child.file_type().is_ok_and(|kind| kind.is_dir());
                all_here(&child.path(), child_is_dir)
            })
        })
}

/// Whether a folder's contents are on the PC: it was listed from the
/// phone, or isn't a placeholder at all.
#[cfg(windows)]
fn listed_here(path: &Path) -> bool {
    placeholder_state(path).is_some_and(|state| {
        state != CF_PLACEHOLDER_STATE_INVALID && (state.0 & CF_PLACEHOLDER_STATE_PARTIAL.0) == 0
    })
}

/// Whether nobody opened the folder at `path` yet. One Windows can't say anything
/// about may have been.
#[cfg(windows)]
fn never_opened(path: &Path) -> bool {
    placeholder_state(path).is_some_and(|state| {
        state != CF_PLACEHOLDER_STATE_INVALID && (state.0 & CF_PLACEHOLDER_STATE_PARTIAL.0) != 0
    })
}

/// Turns the downloaded placeholders at or in `path` (`rel` on the phone)
/// into plain files, while the phone still has them. Returns those that were
/// as the phone has them. If one can't be turned, or Windows can't say
/// where a file's data is, those already turned become placeholders
/// again and this fails. A folder never opened holds only what's on the
/// phone and isn't looked into: listing it would fetch it from the phone.
/// In a folder on its way to the Recycle Bin what's only on the phone is passed over.
/// Anywhere else, and for a file by itself, it makes this fail: it was all here when the move was
/// allowed, and the phone would delete what the move leaves out.
#[cfg(windows)]
fn make_files_plain(path: &Path, is_dir: bool, to_recycle_bin: bool) -> std::io::Result<Vec<MadePlain>> {
    fn walk(
        path: &Path,
        is_dir: bool,
        leaves_some: bool,
        made_plain: &mut Vec<MadePlain>,
    ) -> std::io::Result<()> {
        let only_on_phone = || {
            if leaves_some {
                Ok(())
            } else {
                Err(std::io::Error::other("something in it is only on the phone now"))
            }
        };
        let state = placeholder_state(path).unwrap_or(CF_PLACEHOLDER_STATE_INVALID);
        if state == CF_PLACEHOLDER_STATE_INVALID {
            return Err(std::io::Error::other("Windows can't say what's in a file or folder"));
        }
        if is_dir {
            if (state.0 & CF_PLACEHOLDER_STATE_PARTIAL.0) != 0 {
                return only_on_phone();
            }
            for child in std::fs::read_dir(path)? {
                let child = child?;
                walk(&child.path(), child.file_type()?.is_dir(), leaves_some, made_plain)?;
            }
            return Ok(());
        }
        match file_data_at(path) {
            FileData::Here if is_placeholder(state) => {
                // One changed here isn't the phone's copy: it's sent if it stays.
                let mirror = local_state(path) == LocalState::Mirror;
                revert_placeholder(path, false)?;
                if mirror {
                    let (id, stamp) = (file_id(path), file_stamp(path));
                    made_plain.push(MadePlain { path: path.to_owned(), id, stamp });
                }
                Ok(())
            }
            FileData::Here => Ok(()),
            FileData::OnPhone => only_on_phone(),
            FileData::Unknown => Err(std::io::Error::other("Windows can't say where a file's data is")),
        }
    }
    let leaves_some = to_recycle_bin && is_dir;
    let mut made_plain = Vec::new();
    match walk(path, is_dir, leaves_some, &mut made_plain) {
        Ok(()) => Ok(made_plain),
        Err(e) => {
            restore_placeholders(&made_plain);
            Err(e)
        }
    }
}

/// A copy of the phone's file that was made a plain one, as it was right after.
#[cfg(windows)]
struct MadePlain {
    path: PathBuf,
    id: Option<u64>,
    stamp: Option<FileStamp>,
}

/// Makes files turned plain by [`make_files_plain`] placeholders in sync
/// with the phone again, as they were. One that can't be stays a plain
/// file, which the app sends to the phone on its next change, and so does one
/// that was changed or replaced since.
#[cfg(windows)]
fn restore_placeholders(made_plain: &[MadePlain]) {
    for MadePlain { path, id, stamp } in made_plain {
        let same = id.is_some()
            && *id == file_id(path)
            && stamp.is_some_and(|was| file_stamp(path).is_some_and(|now| now.same_content(was)));
        if same {
            mark_path_in_sync(path, *stamp);
        }
    }
}

/// Which file or folder is at `path`: another one there later has another ID.
#[cfg(windows)]
fn file_id(path: &Path) -> Option<u64> {
    let wide = wide_path(path);
    // SAFETY: wide is null-terminated; the handle is closed below.
    let handle = unsafe {
        CreateFileW(
            PCWSTR(wide.as_ptr()),
            FILE_READ_ATTRIBUTES.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS,
            None,
        )
    }
    .ok()?;
    let id = id_of(handle);
    // SAFETY: handle came from CreateFileW.
    let _ = unsafe { CloseHandle(handle) };
    id
}

#[cfg(windows)]
fn id_of(handle: HANDLE) -> Option<u64> {
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: handle is open and info is valid for the call.
    unsafe { GetFileInformationByHandle(handle, &mut info) }.ok()?;
    Some((u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow))
}

/// Removes from a folder what's only on the phone, which would land in
/// the Recycle Bin empty. Only placeholders without their data go:
/// anything else, like a file not sent to the phone yet, stays. Returns
/// whether `dir` still holds anything: a folder this leaves empty goes
/// too, one that was empty on the phone stays.
#[cfg(windows)]
fn drop_cloud_only(dir: &Path) -> std::io::Result<bool> {
    let listed = listed_here(dir);
    let (mut kept, mut dropped) = (false, false);
    for child in std::fs::read_dir(dir)? {
        let child = child?;
        let path = child.path();
        if child.file_type()?.is_dir() {
            if drop_cloud_only(&path)? {
                kept = true;
            } else {
                std::fs::remove_dir(&path)?;
                dropped = true;
            }
        } else if file_data_at(&path) == FileData::OnPhone {
            std::fs::remove_file(&path)?;
            dropped = true;
        } else {
            kept = true;
        }
    }
    Ok(kept || (listed && !dropped))
}

/// Turns placeholders back into plain files and folders, contents first.
/// Out of the phone's folder a placeholder still needs NectarLink, and
/// one put back would pass for a copy of the phone's and never be sent.
/// Fails if any can't be turned. A file among those is marked as changed
/// here, so the app sends it to the phone again rather than taking it
/// for the phone's copy.
#[cfg(windows)]
fn revert_tree(path: &Path, is_dir: bool) -> std::io::Result<()> {
    let mut result = Ok(());
    if is_dir {
        for child in std::fs::read_dir(path)? {
            let child = child?;
            let reverted = child.file_type().and_then(|kind| revert_tree(&child.path(), kind.is_dir()));
            if result.is_ok() {
                result = reverted;
            }
        }
    }
    if placeholder_state(path).is_some_and(is_placeholder)
        && let Err(e) = revert_placeholder(path, is_dir)
    {
        if !is_dir {
            mark_changed(path);
        }
        if result.is_ok() {
            result = Err(e.into());
        }
    }
    result
}

/// Opens a file or folder for the Cloud Files calls that change a
/// placeholder: with write data (add file, for a folder) and write
/// attributes, the access they ask for. A read-only file can't be opened
/// for writing data, and write attributes alone does for those calls.
#[cfg(windows)]
fn open_placeholder(path: &Path, is_dir: bool) -> windows::core::Result<HANDLE> {
    let wide = wide_path(path);
    let flags = if is_dir { FILE_FLAG_BACKUP_SEMANTICS } else { FILE_FLAGS_AND_ATTRIBUTES(0) };
    let open = |access: u32| {
        // SAFETY: wide is null-terminated; the caller closes the handle.
        unsafe {
            CreateFileW(
                PCWSTR(wide.as_ptr()),
                access,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                None,
                OPEN_EXISTING,
                flags,
                None,
            )
        }
    };
    open(FILE_WRITE_DATA.0 | FILE_WRITE_ATTRIBUTES.0).or_else(|_| open(FILE_WRITE_ATTRIBUTES.0))
}

#[cfg(windows)]
fn revert_placeholder(path: &Path, is_dir: bool) -> windows::core::Result<()> {
    let handle = open_placeholder(path, is_dir)?;
    // SAFETY: handle is an open file or folder handle with write access.
    let result = unsafe { CfRevertPlaceholder(handle, CF_REVERT_FLAG_NONE, None) };
    // SAFETY: handle came from CreateFileW.
    let _ = unsafe { CloseHandle(handle) };
    result
}

/// Marks a placeholder file as changed here, not in sync with the phone.
#[cfg(windows)]
fn mark_changed(path: &Path) {
    let Ok(handle) = open_placeholder(path, false) else {
        tracing::warn!("a file that left the phone is still marked as the phone's copy");
        return;
    };
    // SAFETY: handle is an open file handle with write access.
    let _ = unsafe { CfSetInSyncState(handle, CF_IN_SYNC_STATE_NOT_IN_SYNC, CF_SET_IN_SYNC_FLAG_NONE, None) };
    // SAFETY: handle came from CreateFileW.
    let _ = unsafe { CloseHandle(handle) };
}

#[cfg(windows)]
fn ack_rename(connection_key: CF_CONNECTION_KEY, transfer_key: i64, request_key: i64, status: NTSTATUS) {
    let op_info = make_op_info(connection_key, transfer_key, request_key, CF_OPERATION_TYPE_ACK_RENAME);
    let mut op_params = CF_OPERATION_PARAMETERS {
        ParamSize: std::mem::size_of::<CF_OPERATION_PARAMETERS>() as u32,
        Anonymous: CF_OPERATION_PARAMETERS_0 {
            AckRename: windows::Win32::Storage::CloudFilters::CF_OPERATION_PARAMETERS_0_6 {
                Flags: windows::Win32::Storage::CloudFilters::CF_OPERATION_ACK_RENAME_FLAGS(0),
                CompletionStatus: status,
            },
        },
    };
    // SAFETY: op_info and op_params are valid.
    let _ = unsafe { CfExecute(&op_info, &mut op_params) };
}

/// Windows is about to delete a placeholder. Nothing reaches the phone yet:
/// a delete can still be taken back (Explorer does that when it moves a
/// file to the Recycle Bin), so the phone deletes it once it's done, in
/// [`on_notify_delete_completion`]. This only turns down what can't work.
#[cfg(windows)]
unsafe extern "system" fn on_notify_delete(
    callback_info: *const CF_CALLBACK_INFO,
    callback_parameters: *const CF_CALLBACK_PARAMETERS,
) {
    catch_callback(|| {
        // SAFETY: callback_info is provided by Windows cfapi.
        let Some((root, rel_path, connection_key, transfer_key, request_key)) =
            (unsafe { callback_root_and_path(callback_info) })
        else {
            // SAFETY: as above.
            if let Some((connection, transfer, request)) = unsafe { callback_keys(callback_info) } {
                ack_delete(connection, transfer, request, STATUS_CLOUD_NETWORK_UNAVAILABLE);
            }
            return;
        };
        // A program may be putting a new file in its place, made from this one.
        // SAFETY: callback_info is provided by Windows cfapi.
        if let Some(version) = unsafe { callback_info.as_ref().and_then(|cb| callback_version(cb)) } {
            lock(&root.known).note(&rel_path, version);
        }
        // SAFETY: callback_parameters is provided by Windows cfapi; the union
        // variant matches CF_CALLBACK_TYPE_NOTIFY_DELETE.
        let undelete = unsafe { callback_parameters.as_ref() }.is_some_and(|p| {
            (unsafe { p.Anonymous.Delete }.Flags.0 & CF_CALLBACK_DELETE_FLAG_IS_UNDELETE.0) != 0
        });
        let status = if undelete || is_removing(&root, &rel_path) {
            STATUS_SUCCESS
        } else if rel_path.is_empty() {
            STATUS_ACCESS_DENIED
        } else if !root.online.load(Ordering::Relaxed) {
            STATUS_CLOUD_NETWORK_UNAVAILABLE
        } else {
            match core_host::node() {
                None => STATUS_CLOUD_NETWORK_UNAVAILABLE,
                // Its files can only be looked at: turned down before it's gone here.
                Some(node) if !node.peer_offers(root.device, nectarlink_core::STORAGE_WRITE) => {
                    explain_refusal(root.device, true, true);
                    STATUS_ACCESS_DENIED
                }
                Some(_) => STATUS_SUCCESS,
            }
        };
        told(if undelete { "delete taken back" } else { "deleting" }, &rel_path);
        if undelete {
            lock(&root.taken_back).insert(rel_path.clone());
        } else {
            lock(&root.taken_back).remove(&rel_path);
        }
        let going = status == STATUS_SUCCESS && !undelete && !is_removing(&root, &rel_path);
        if going {
            root.deletes.announce(&rel_path);
        }
        // SAFETY: as above.
        let is_dir = unsafe { callback_parameters.as_ref() }.is_some_and(|p| {
            (unsafe { p.Anonymous.Delete }.Flags.0 & CF_CALLBACK_DELETE_FLAG_IS_DIRECTORY.0) != 0
        });
        // SAFETY: as above.
        let explorer = unsafe { by_explorer(callback_info) };
        if going && is_dir && never_opened(&local_path(&root.root_path, &rel_path)) {
            lock(&root.unopened).insert(rel_path.clone(), explorer);
        } else {
            lock(&root.unopened).remove(&rel_path);
            // SAFETY: as above.
            if going && is_dir && !unsafe { by_this_app(callback_info) } {
                let mut trying = lock(&root.trying);
                trying.retain(|_, at| at.elapsed() < STILL_TRYING);
                trying.insert(rel_path.clone(), std::time::Instant::now());
            }
        }
        ack_delete(connection_key, transfer_key, request_key, status);
    });
}

/// A placeholder was deleted on the PC: delete it on the phone, if that's still
/// what was shown here ([`delete_deleted`]). If it isn't, or the phone can't, the
/// folder is read again so it comes back.
///
/// Before Explorer moves something to the Recycle Bin it deletes each
/// file and takes the delete back, and Windows reports those deletes done
/// too, while the file is still there: those are skipped. The move itself
/// is handled in [`on_notify_rename`].
#[cfg(windows)]
unsafe extern "system" fn on_notify_delete_completion(
    callback_info: *const CF_CALLBACK_INFO,
    _callback_parameters: *const CF_CALLBACK_PARAMETERS,
) {
    catch_callback(|| {
        // SAFETY: callback_info is provided by Windows cfapi.
        let Some((root, rel_path, ..)) = (unsafe { callback_root_and_path(callback_info) }) else {
            return;
        };
        if rel_path.is_empty() || is_removing(&root, &rel_path) {
            told("deleted, while it leaves", &rel_path);
            return;
        }
        // The app's own clean-up, reported after it was done: the phone may
        // have a new file by that name since.
        // SAFETY: callback_info is provided by Windows cfapi.
        if unsafe { by_this_app(callback_info) } && was_own_delete(&root, &rel_path) {
            return;
        }
        let path = local_path(&root.root_path, &rel_path);
        let taken_back = lock(&root.taken_back).remove(&rel_path);
        let still_here = std::fs::symlink_metadata(&path).is_ok();
        told(if still_here { "deleted, but still here" } else { "deleted" }, &rel_path);
        if taken_back && still_here {
            return;
        }
        let unopened = lock(&root.unopened).remove(&rel_path);
        if !still_here {
            lock(&root.trying).remove(&rel_path);
        }
        // What it's in goes on being deleted, unless that was long ago.
        {
            let mut trying = lock(&root.trying);
            trying.retain(|_, at| at.elapsed() < STILL_TRYING);
            if let Some(at) = trying.get_mut(parent_of(&rel_path)) {
                *at = std::time::Instant::now();
            }
        }
        // SAFETY: callback_info is provided by Windows cfapi.
        let version = unsafe { callback_info.as_ref().and_then(|cb| callback_version(cb)) };
        let shown = version.or_else(|| lock(&root.known).get(&rel_path));
        // Before this returns, so that the folder it's in, deleted next, waits for it.
        let deleting = root.deletes.begin(&rel_path);
        core_host::spawn(async move {
            // Its name can be there a moment longer. If it stays, it's a new one, or the
            // delete was taken back, which Windows can say after this.
            if still_here && !goes_soon(&root, &rel_path, &path).await {
                told("not deleted", &rel_path);
                return;
            }
            let Some(node) = core_host::node() else { return };
            if unopened == Some(true) {
                // Explorer doesn't look into it either: what opening it would have shown goes.
                let folder = Item { rel: rel_path.clone(), kind: Kind::Folder { listed: false } };
                delete_left(&node, root.device, &root.deletes, vec![folder]).await;
                drop(deleting);
                reread_changed(root.clone(), parent_of(&rel_path).to_owned()).await;
                finish_folder(&root, &node, parent_of(&rel_path)).await;
                return;
            }
            let deleted = delete_deleted(&node, root.device, &root.deletes, &rel_path, shown).await;
            told(
                if matches!(deleted, Ok(true)) { "gone on the phone" } else { "the phone keeps" },
                &rel_path,
            );
            let kept = match deleted {
                Ok(gone) => !gone,
                Err(e) => delete_status(Err(e)) != STATUS_SUCCESS,
            };
            if kept {
                tracing::info!("something deleted here stays on the phone; showing it again");
                drop(deleting);
                reread_changed(root.clone(), parent_of(&rel_path).to_owned()).await;
                if unopened == Some(false) {
                    open_kept(&root, rel_path).await;
                }
                return;
            }
            {
                let mut known = lock(&root.known);
                match version {
                    Some(version) => known.forget_version(&rel_path, version),
                    None => known.forget(&rel_path),
                }
            }
            lock(&root.away).forget(|name| is_within(name, &rel_path));
            copies::forget(&root, &rel_path);
            drop(deleting);
            finish_folder(&root, &node, parent_of(&rel_path)).await;
        });
    });
}

/// How long after the last thing in a folder was deleted the folder itself may still go.
#[cfg(windows)]
const STILL_TRYING: Duration = Duration::from_secs(5);

/// How long the program that deletes a folder gets to delete the folder itself.
#[cfg(windows)]
const FINISHES_WITHIN: Duration = Duration::from_secs(1);

/// Deletes the folder `rel`, here and on the phone, if a program tried to, was told that it isn't
/// empty, and then deleted all that was in it. Windows' own delete does that and goes on without
/// a second try for the folder, seen where nothing in it was downloaded and it had a folder in it.
/// Then the same for the folder it's in.
///
/// Only an empty folder goes: Windows refuses any other here, and the phone is asked for one that
/// has nothing in it, also nothing it leaves out of its list.
#[cfg(windows)]
async fn finish_folder(root: &Arc<ActiveRoot>, node: &nectarlink_core::Node, rel: &str) {
    let mut rel = rel.to_owned();
    while !rel.is_empty() && lock(&root.trying).contains_key(&rel) {
        tokio::time::sleep(FINISHES_WITHIN).await;
        {
            let mut trying = lock(&root.trying);
            // Gone by itself, or something else in it was deleted since, which comes here too.
            if trying.get(&rel).is_none_or(|at| at.elapsed() < FINISHES_WITHIN) {
                return;
            }
            trying.remove(&rel);
        }
        let away = !root.online.load(Ordering::Relaxed) || root.stop_watcher.load(Ordering::Relaxed);
        if away || is_removing(root, &rel) {
            return;
        }
        let deleting = root.deletes.begin(&rel);
        note_own_delete(root, &rel);
        let path = local_path(&root.root_path, &rel);
        let removed = tokio::task::spawn_blocking(move || {
            // One made here that the phone hasn't got yet isn't meant.
            local_state(&path) == LocalState::Mirror && std::fs::remove_dir(&path).is_ok()
        });
        if !removed.await.unwrap_or(false) {
            return;
        }
        let gone = delete_deleted(node, root.device, &root.deletes, &rel, None).await;
        told(if matches!(gone, Ok(true)) { "finished" } else { "the phone keeps" }, &rel);
        drop(deleting);
        if !matches!(gone, Ok(true)) {
            reread_changed(root.clone(), parent_of(&rel).to_owned()).await;
            return;
        }
        lock(&root.known).forget(&rel);
        lock(&root.away).forget(|name| is_within(name, &rel));
        copies::forget(root, &rel);
        rel = parent_of(&rel).to_owned();
        if let Some(at) = lock(&root.trying).get_mut(&rel) {
            *at = std::time::Instant::now();
        }
    }
}

/// Reads the folder `rel`, which a program other than File Explorer deleted without looking into
/// it, and says that it's still there. It may have wanted only an empty folder gone, so the phone
/// kept it. Read, it goes like any other the next time: whoever deletes it sees what's in it.
#[cfg(windows)]
async fn open_kept(root: &Arc<ActiveRoot>, rel: String) {
    const MOST_FOLDERS: usize = 1_000;
    let mut folders = vec![rel.clone()];
    for done in 0..MOST_FOLDERS {
        let Some(folder) = folders.pop() else { break };
        let stops = root.stop_watcher.load(Ordering::Relaxed) || is_removing(root, &rel);
        if stops || !read_unopened(root, &folder).await {
            if done == 0 {
                return;
            }
            break;
        }
        let path = local_path(&root.root_path, &folder);
        let inside = tokio::task::spawn_blocking(move || {
            let children = std::fs::read_dir(path).into_iter().flatten().flatten();
            let folders = children.filter(|child| child.file_type().is_ok_and(|kind| kind.is_dir()));
            folders.map(|child| child.file_name().to_string_lossy().into_owned()).collect::<Vec<_>>()
        });
        folders.extend(inside.await.unwrap_or_default().iter().map(|name| format!("{folder}/{name}")));
    }
    platform::toast::show(platform::toast::Toast {
        device: crate::transfers::TOAST_GROUP.into(),
        key: format!("storage-still-{}-{rel}", root.device),
        title: tr!("Storage", "“%1” is still on %2", rel.rsplit('/').next().unwrap_or(&rel), root.name),
        body: tr!(
            "Storage",
            "Another program deleted the folder without looking inside. To delete it with everything in it, delete it again."
        ),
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

/// Whether what was deleted at `path` (`rel` on the phone) is gone within a second, and
/// the delete wasn't taken back.
#[cfg(windows)]
async fn goes_soon(root: &ActiveRoot, rel: &str, path: &Path) -> bool {
    for _ in 0..50 {
        tokio::time::sleep(Duration::from_millis(20)).await;
        if lock(&root.taken_back).remove(rel) {
            return false;
        }
        if std::fs::symlink_metadata(path).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound) {
            return true;
        }
    }
    false
}

/// What a delete on the phone means for Windows.
#[cfg(windows)]
fn delete_status(result: nectarlink_core::Result<()>) -> NTSTATUS {
    match result {
        // Already gone from the phone: deleted, as asked.
        Ok(()) | Err(nectarlink_core::Error::NotFound) => STATUS_SUCCESS,
        Err(nectarlink_core::Error::Offline) => STATUS_CLOUD_NETWORK_UNAVAILABLE,
        // With neither All files access nor a folder picked, the phone can't.
        Err(nectarlink_core::Error::Denied | nectarlink_core::Error::Unsupported) => {
            tracing::warn!("the phone doesn't let this PC delete its files");
            STATUS_ACCESS_DENIED
        }
        Err(e) => {
            tracing::warn!(error = %e, "the phone couldn't delete a file");
            STATUS_CLOUD_UNSUCCESSFUL
        }
    }
}

#[cfg(windows)]
fn ack_delete(connection_key: CF_CONNECTION_KEY, transfer_key: i64, request_key: i64, status: NTSTATUS) {
    let op_info = make_op_info(connection_key, transfer_key, request_key, CF_OPERATION_TYPE_ACK_DELETE);
    let mut op_params = CF_OPERATION_PARAMETERS {
        ParamSize: std::mem::size_of::<CF_OPERATION_PARAMETERS>() as u32,
        Anonymous: CF_OPERATION_PARAMETERS_0 {
            AckDelete: windows::Win32::Storage::CloudFilters::CF_OPERATION_PARAMETERS_0_7 {
                Flags: windows::Win32::Storage::CloudFilters::CF_OPERATION_ACK_DELETE_FLAGS(0),
                CompletionStatus: status,
            },
        },
    };
    // SAFETY: op_info and op_params are valid.
    let _ = unsafe { CfExecute(&op_info, &mut op_params) };
}

/// How long after the app removed something here Windows may still report it.
#[cfg(windows)]
const OWN_DELETE_KEPT: Duration = Duration::from_secs(60);

/// Notes that the app itself is about to remove `rel` here.
#[cfg(windows)]
fn note_own_delete(root: &ActiveRoot, rel: &str) {
    let mut own = lock(&root.own_deletes);
    own.retain(|_, at| at.elapsed() < OWN_DELETE_KEPT);
    own.insert(rel.to_owned(), std::time::Instant::now());
}

/// Whether the app itself removed `rel`, or a folder it was in, a moment ago.
#[cfg(windows)]
fn was_own_delete(root: &ActiveRoot, rel: &str) -> bool {
    lock(&root.own_deletes).iter().any(|(dir, at)| at.elapsed() < OWN_DELETE_KEPT && is_within(rel, dir))
}

/// [`refresh_known_folders`] in the background.
#[cfg(windows)]
fn catch_up(root: &Arc<ActiveRoot>) {
    core_host::spawn(refresh_known_folders(root.clone()));
}

/// Catches up with a phone that's back, or at the start: what waited here is
/// sent, and the folders the PC shows are read again. One run at a time; a
/// phone that comes back meanwhile gets one more after it.
#[cfg(windows)]
async fn refresh_known_folders(root: Arc<ActiveRoot>) {
    {
        let mut refreshing = lock(&root.refreshing);
        if refreshing.0 {
            refreshing.1 = true;
            return;
        }
        *refreshing = (true, false);
    }
    loop {
        // Which cards are in comes first: what's for one that's out waits.
        refresh_folder(root.clone(), "").await;
        send_unsent(root.clone()).await;
        read_known_folders(root.clone()).await;
        // What was picked while the phone was away, or the app wasn't running.
        space::tend(&root);
        let mut refreshing = lock(&root.refreshing);
        if !refreshing.1 || root.stop_watcher.load(Ordering::Relaxed) {
            *refreshing = (false, false);
            return;
        }
        refreshing.1 = false;
    }
}

/// Reads again every folder the PC already shows, top first: what changed
/// on the phone while it was away, or before the app started, only shows
/// once a folder is read. Folders never opened are empty here and skipped.
#[cfg(windows)]
async fn read_known_folders(root: Arc<ActiveRoot>) {
    const MOST_FOLDERS: usize = 256;
    // Those of a phone that was turned off show what's only on the phone once they're read.
    let most = MOST_FOLDERS + root.folders_back.swap(0, Ordering::Relaxed);
    let mut queue = std::collections::VecDeque::from([String::new()]);
    let mut done = 0;
    while let Some(rel) = queue.pop_front() {
        if done == most || root.stop_watcher.load(Ordering::Relaxed) {
            break;
        }
        done += 1;
        refresh_folder(root.clone(), &rel).await;
        let local = local_path(&root.root_path, &rel);
        let Ok(children) = std::fs::read_dir(&local) else { continue };
        for child in children.flatten() {
            let path = child.path();
            // Only folders already read: listing one never opened would
            // fetch it, and so on through the whole phone.
            if path.is_dir() && fully_listed(&path) {
                let name = child.file_name().to_string_lossy().into_owned();
                queue.push_back(if rel.is_empty() { name } else { format!("{rel}/{name}") });
            }
        }
    }
}

/// Fills the folder `rel`, which nobody opened yet, as opening it would. Whether that worked.
///
/// Listing it here isn't enough. Windows asks the phone for what's in a folder when another
/// program lists it, and didn't when this one did (in `explorer_tests`, on Windows Server 2025).
#[cfg(windows)]
async fn read_unopened(root: &Arc<ActiveRoot>, rel: &str) -> bool {
    if !refresh_folder(root.clone(), rel).await {
        told("can't be read", rel);
        return false;
    }
    let (root, rel) = (root.clone(), rel.to_owned());
    let read = tokio::task::spawn_blocking(move || {
        let path = local_path(&root.root_path, &rel);
        if never_opened(&path) {
            copies::dont_ask(&path);
        }
        let read = fully_listed(&path);
        told(if read { "filled" } else { "filled, but still unread" }, &rel);
        note_shown(&root, &rel);
        read
    });
    read.await.unwrap_or(false)
}

/// Refreshes a folder's placeholders from the phone (`storage.changed` or initial connect).
/// Whether everything the phone listed is here now.
#[cfg(windows)]
async fn refresh_folder(root: Arc<ActiveRoot>, rel_folder: &str) -> bool {
    // Being removed here (on its way to the Recycle Bin, say): the phone
    // has nothing more to say about it.
    if is_removing(&root, rel_folder) {
        return false;
    }
    let Some(node) = core_host::node() else { return false };
    let nectarlink_core::StorageFolder { entries, complete, storage, .. } = loop {
        while root.deletes.disturbs(rel_folder) && !root.stop_watcher.load(Ordering::Relaxed) {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        let listed = match list_whole(&node, root.device, rel_folder).await {
            Ok(listed) => listed,
            Err(e) => {
                if matches!(e, nectarlink_core::Error::NotFound) {
                    folder_gone(&mut lock(&root.storages), rel_folder);
                    note_storages(&root);
                }
                return false;
            }
        };
        if !root.deletes.disturbs(rel_folder) || root.stop_watcher.load(Ordering::Relaxed) {
            break listed;
        }
    };
    told("read again", rel_folder);
    if is_removing(&root, rel_folder) {
        return false;
    }

    let local_dir = local_path(&root.root_path, rel_folder);
    if !local_dir.exists() {
        return false;
    }

    // Only the whole list says what's no longer there.
    if complete {
        let listed: HashSet<String> =
            entries.iter().filter(|e| !in_trash(e)).map(|e| e.name.clone()).collect();
        let (gone_root, gone_dir, gone_folder) = (root.clone(), local_dir.clone(), rel_folder.to_owned());
        let left = tokio::task::spawn_blocking(move || {
            remove_gone(&gone_root, &gone_folder, &gone_dir, &listed, storage.as_deref())
        });
        // Taking back All files access can take many at once.
        for left in left.await.unwrap_or_default().into_iter().take(3) {
            tell_left(&root, &left);
        }
    } else {
        lock(&root.storages).remove(rel_folder);
    }
    // The card is back: what was changed here meanwhile can go there, and its folders are read.
    let shown: HashSet<&str> = entries.iter().filter(|e| e.is_dir).map(|e| e.name.as_str()).collect();
    let back =
        |rel: &str| parent_of(rel) == rel_folder && shown.contains(rel.rsplit('/').next().unwrap_or(rel));
    if lock(&root.away).forget(back) {
        catch_up(&root);
    }

    let entries = Arc::new(entries);
    let (check_root, check_folder, check_entries) = (root.clone(), rel_folder.to_owned(), entries.clone());
    let _ = tokio::task::spawn_blocking(move || {
        remove_corrupt(&check_root, &check_folder, &check_entries);
        update_shown(&check_root, &check_folder, &check_entries);
    })
    .await;

    let mut missing: Vec<&StorageEntry> = Vec::new();
    let mut why_missing = Reasons::default();
    for entry in entries.iter() {
        if !shows_here(entry) {
            continue;
        }
        let child_path = local_dir.join(&entry.name);
        let rel =
            if rel_folder.is_empty() { entry.name.clone() } else { format!("{rel_folder}/{}", entry.name) };
        // Listed just before the phone deleted it, and gone from here since.
        // One Windows can't read is there all the same: making it again would fail.
        if let Err(error) = look_up(&child_path)
            && !is_removing(&root, &rel)
            && !root.deletes.covers(&rel)
        {
            why_missing.add(code_text(error.code()));
            missing.push(entry);
        }
    }
    if missing.is_empty() {
        return true;
    }

    let mut wide_names: Vec<Vec<u16>> = Vec::with_capacity(missing.len());
    let mut identities: Vec<Vec<u8>> = Vec::with_capacity(missing.len());
    for entry in &missing {
        wide_names.push(to_wide_null(&entry.name));
        identities.push(identity_for(entry));
    }
    let mut create_infos: Vec<CF_PLACEHOLDER_CREATE_INFO> = missing
        .iter()
        .enumerate()
        .map(|(i, entry)| build_placeholder_create_info(entry, &wide_names[i], &identities[i]))
        .collect();

    let wide_dir = wide_path(&local_dir);
    let mut processed = 0u32;
    // SAFETY: wide_dir is null-terminated and create_infos stays alive for the call.
    let made = unsafe {
        CfCreatePlaceholders(
            PCWSTR(wide_dir.as_ptr()),
            &mut create_infos,
            windows::Win32::Storage::CloudFilters::CF_CREATE_FLAG_NONE,
            Some(&mut processed),
        )
    };
    if let Err(error) = made {
        tracing::debug!(%error, processed, "adding to a phone folder failed");
    }
    note_not_made(&create_infos, &why_missing);
    // Opened by somebody at the same time, it has them already.
    let there = windows::Win32::Foundation::ERROR_ALREADY_EXISTS.to_hresult();
    let all_made = create_infos.iter().all(|info| info.Result.is_ok() || info.Result == there);
    for entry in missing.iter().filter(|e| !e.is_dir) {
        let path = local_dir.join(&entry.name);
        // What's there now: a file dropped in meanwhile isn't the phone's.
        if let Ok(data) = std::fs::symlink_metadata(&path)
            && let Some(version) = shown_version(&path, version_here(&data))
        {
            let rel = if rel_folder.is_empty() {
                entry.name.clone()
            } else {
                format!("{rel_folder}/{}", entry.name)
            };
            lock(&root.known).note(&rel, version);
        }
    }
    if space::pin_at(&local_dir) == space::Pin::Keep {
        space::pin_new(missing.iter().map(|entry| local_dir.join(&entry.name)));
        space::tend(&root);
    }
    all_made
}

/// Notes which of the phone's versions the files in `rel_folder` show
/// ([`Known`]), going by what's here. Returns the folders in it to look into,
/// which are those read before: listing another fetches it from the phone.
#[cfg(windows)]
fn note_shown(root: &ActiveRoot, rel_folder: &str) -> Vec<String> {
    let mut folders = Vec::new();
    let local_dir = local_path(&root.root_path, rel_folder);
    if !rel_folder.is_empty() && !fully_listed(&local_dir) {
        return folders;
    }
    for child in std::fs::read_dir(&local_dir).into_iter().flatten().flatten() {
        let name = child.file_name().to_string_lossy().into_owned();
        // From the folder's own listing, so before its state is looked at: a
        // file written to in between isn't in sync any more.
        let Ok(data) = child.metadata() else { continue };
        let path = child.path();
        let rel = if rel_folder.is_empty() { name } else { format!("{rel_folder}/{name}") };
        if data.is_dir() {
            if local_state(&path) == LocalState::Mirror && fully_listed(&path) {
                folders.push(rel);
            }
            continue;
        }
        if let Some(version) = shown_version(&path, version_here(&data)) {
            lock(&root.known).note(&rel, version);
        }
    }
    folders
}

/// [`note_shown`] for every folder read before.
#[cfg(windows)]
fn note_all_shown(root: &ActiveRoot) {
    const MOST_FOLDERS: usize = 10_000;
    let mut folders = vec![String::new()];
    for _ in 0..MOST_FOLDERS {
        let Some(folder) = folders.pop() else { return };
        if root.stop_watcher.load(Ordering::Relaxed) {
            return;
        }
        folders.extend(note_shown(root, &folder));
    }
}

/// Which of the phone's versions the file at `path` shows, or was changed from.
/// `here`: its size and date. `None` for a file that isn't a placeholder.
#[cfg(windows)]
fn shown_version(path: &Path, here: PhoneVersion) -> Option<PhoneVersion> {
    if !placeholder_state(path).is_some_and(is_placeholder) {
        return None;
    }
    let mirror = local_state(path) == LocalState::Mirror;
    // One that isn't downloaded shows the phone's size and date: it needn't be opened.
    if mirror && file_data_at(path) == FileData::OnPhone {
        return Some(here);
    }
    // Made before 0.1.8, it carries no version. In sync, it's the one it shows.
    placeholder_version(path).or(mirror.then_some(here))
}

/// A file's size and date, as the phone would give them.
#[cfg(windows)]
fn version_here(data: &std::fs::Metadata) -> PhoneVersion {
    PhoneVersion {
        size: data.len(),
        modified: filetime_ticks_to_unix_ms(std::os::windows::fs::MetadataExt::last_write_time(data) as i64),
    }
}

/// Removes the files in `rel_folder` whose placeholders Windows calls corrupt
/// (error 363, #1598), so they're made again like any file that's missing here:
/// Windows opens, copies and repairs none of them. Only a copy of what the phone
/// has goes, with no data of its own on this PC. Looks once a run, as it opens
/// each file.
#[cfg(windows)]
fn remove_corrupt(root: &ActiveRoot, rel_folder: &str, entries: &[StorageEntry]) {
    if !lock(&root.examined).insert(rel_folder.to_owned()) {
        return;
    }
    let local_dir = local_path(&root.root_path, rel_folder);
    let mut removed = 0usize;
    let mut left = Reasons::default();
    for entry in entries.iter().filter(|e| !e.is_dir && windows_can_store(&e.name)) {
        let path = local_dir.join(&entry.name);
        // From the folder's own listing: only the phone's files are opened.
        if !is_placeholder(placeholder_state(&path).unwrap_or(CF_PLACEHOLDER_STATE_INVALID))
            || !is_corrupt(&path)
        {
            continue;
        }
        let rel =
            if rel_folder.is_empty() { entry.name.clone() } else { format!("{rel_folder}/{}", entry.name) };
        let (state, data) = (local_state(&path), file_data_at(&path));
        if !may_make_again(state, data) {
            left.add(format!("{state:?}/{data:?}"));
            continue;
        }
        if !start_removing(root, &rel, false) {
            left.add("being removed");
            continue;
        }
        note_own_delete(root, &rel);
        match std::fs::remove_file(&path) {
            Ok(()) => {
                lock(&root.known).forget(&rel);
                removed += 1;
            }
            Err(e) => {
                left.add(format!("can't be deleted, {:?}", e.raw_os_error()));
            }
        }
        stop_removing(root, &rel);
    }
    if removed > 0 || !left.0.is_empty() {
        // Only the removed ones are made again.
        tracing::warn!(
            removed,
            left = left.0.values().sum::<usize>(),
            why_left = %left,
            "Windows called files in a phone folder corrupt"
        );
    }
}

/// Whether a corrupt placeholder may go: it's in sync with the phone, and all
/// its data is there. Both are in the folder's listing, not in what's corrupt.
#[cfg(windows)]
fn may_make_again(state: LocalState, data: FileData) -> bool {
    state == LocalState::Mirror && data == FileData::OnPhone
}

/// Whether Windows calls the placeholder at `path` corrupt.
#[cfg(windows)]
fn is_corrupt(path: &Path) -> bool {
    let wide = wide_path(path);
    // SAFETY: wide is null-terminated; the handle is closed below.
    let opened = unsafe {
        CreateFileW(
            PCWSTR(wide.as_ptr()),
            FILE_READ_ATTRIBUTES.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            FILE_FLAGS_AND_ATTRIBUTES(0),
            None,
        )
    };
    let error = match opened {
        Err(error) => Some(error),
        Ok(handle) => {
            let read = read_placeholder_info(handle);
            // SAFETY: handle came from CreateFileW.
            let _ = unsafe { CloseHandle(handle) };
            read.err()
        }
    };
    error.is_some_and(|e| says_corrupt(e.code()))
}

#[cfg(windows)]
fn says_corrupt(code: windows::core::HRESULT) -> bool {
    code == ERROR_CLOUD_FILE_METADATA_CORRUPT.to_hresult()
}

/// How long until a folder is read again for a file that was in use.
#[cfg(windows)]
const RECHECK_AFTER: Duration = Duration::from_secs(5 * 60);

/// Brings the files the PC shows in `rel_folder` up to date with what the
/// phone listed. A file edited on the phone becomes a placeholder of the new
/// version, which downloads when it's opened, or right away if the user keeps it on
/// this PC. Files changed here or open here are left alone.
#[cfg(windows)]
fn update_shown(root: &Arc<ActiveRoot>, rel_folder: &str, entries: &[StorageEntry]) {
    let local_dir = local_path(&root.root_path, rel_folder);
    let Ok(children) = std::fs::read_dir(&local_dir) else { return };
    let listed: HashMap<&str, &StorageEntry> =
        entries.iter().filter(|e| !e.is_dir).map(|e| (e.name.as_str(), e)).collect();
    let mut in_use = false;
    let mut kept = false;
    // Those of the files left here that the phone lists again.
    let mut listed_again: HashSet<String> = HashSet::new();
    for child in children.flatten() {
        let name = child.file_name();
        let Some(entry) = name.to_str().and_then(|name| listed.get(name)) else { continue };
        // From the folder's own listing: no file is opened for this.
        let Ok(data) = child.metadata() else { continue };
        if data.is_dir() {
            continue;
        }
        let here = version_here(&data);
        let version = PhoneVersion::listed(entry);
        let path = child.path();
        let rel =
            if rel_folder.is_empty() { entry.name.clone() } else { format!("{rel_folder}/{}", entry.name) };
        let left = lock(&root.left).contains(&rel);
        if left && here == version && local_state(&path) == LocalState::Mirror {
            listed_again.insert(rel.clone());
        }
        // Looked at once for each version of a file, not at every reading.
        if here == version && lock(&root.known).get(&rel) == Some(version) {
            continue;
        }
        if local_state(&path) != LocalState::Mirror {
            continue;
        }
        if here == version {
            lock(&root.known).note(&rel, version);
            continue;
        }
        if is_removing(root, &rel) {
            continue;
        }
        let downloaded = file_data_at(&path) == FileData::Here;
        let shown = compare_shown(placeholder_version(&path), here, version, downloaded);
        if left && shown == Shown::Current {
            listed_again.insert(rel.clone());
        }
        // The phone has another file by the name of one that stayed here, like the next photo of
        // a new card. The one here is kept outside before it makes way.
        if left && shown == Shown::Outdated {
            if downloaded && !lock(&root.unlisted).contains(&rel) {
                match copies::set_aside(root, &rel, &path) {
                    Ok(Some(kept)) => note_aside(root, &rel, kept),
                    // It's there from an earlier time.
                    Ok(None) => {}
                    Err(e) => {
                        tracing::warn!(error = %e, "can't keep a file outside that the phone has another of");
                        in_use = true;
                        continue;
                    }
                }
            }
            listed_again.insert(rel.clone());
        }
        match shown {
            Shown::Current => lock(&root.known).note(&rel, version),
            // It stays as it is until the new version is here ([`space::tend`]).
            Shown::Outdated if downloaded && space::pin_at(&path) == space::Pin::Keep => {
                lock(&root.newer).insert(rel, version);
                kept = true;
            }
            Shown::Outdated => match show_version(&path, version, None) {
                Ok(()) => lock(&root.known).note(&rel, version),
                Err(NotShown::InUse) => in_use = true,
                Err(NotShown::Kept) => {}
            },
            // Sent beside the phone's: it isn't made from any version there.
            Shown::MaybeNewer => {
                if mark_not_from_phone(&path) {
                    lock(&root.known).forget(&rel);
                    queue_upload(root, rel);
                }
            }
        }
    }
    lock(&root.unlisted).retain(|rel| !listed_again.contains(rel));
    lock(&root.left).forget(|rel| listed_again.contains(rel));
    if kept {
        space::tend(root);
    }
    if in_use && lock(&root.rechecks).insert(rel_folder.to_owned()) {
        let (root, folder) = (root.clone(), rel_folder.to_owned());
        core_host::spawn(async move {
            tokio::time::sleep(RECHECK_AFTER).await;
            lock(&root.rechecks).remove(&folder);
            if root.online.load(Ordering::Relaxed) && !root.stop_watcher.load(Ordering::Relaxed) {
                reread_changed(root, folder).await;
            }
        });
    }
}

/// A placeholder as Windows describes it.
#[cfg(windows)]
struct PlaceholderInfo {
    in_sync: bool,
    /// [`size_in`].
    noted: Option<u64>,
    /// The user chose "Always keep on this device".
    pinned: bool,
    version: Option<PhoneVersion>,
}

#[cfg(windows)]
impl PlaceholderInfo {
    /// [`was_appended_to`], with the file like `stamp`.
    fn appended_to(&self, stamp: FileStamp) -> bool {
        let modified = filetime_ticks_to_unix_ms(stamp.written as i64);
        was_appended_to(self.noted, self.version, PhoneVersion { size: stamp.size, modified })
    }
}

#[cfg(windows)]
fn placeholder_info(handle: HANDLE) -> Option<PlaceholderInfo> {
    read_placeholder_info(handle).ok()
}

#[cfg(windows)]
fn read_placeholder_info(handle: HANDLE) -> windows::core::Result<PlaceholderInfo> {
    // The struct with the longest identity Windows allows (4 KB) after it.
    // u64s, as it must be aligned.
    let mut buffer = [0u64; 520];
    let mut returned = 0u32;
    // SAFETY: handle is open; buffer and returned are valid for the call.
    unsafe {
        CfGetPlaceholderInfo(
            handle,
            CF_PLACEHOLDER_INFO_BASIC,
            buffer.as_mut_ptr().cast(),
            std::mem::size_of_val(&buffer) as u32,
            Some(&mut returned),
        )
    }?;
    // SAFETY: Windows filled in at least the struct's fixed part.
    let info = unsafe { &*buffer.as_ptr().cast::<CF_PLACEHOLDER_BASIC_INFO>() };
    let start = std::mem::offset_of!(CF_PLACEHOLDER_BASIC_INFO, FileIdentity);
    let end = (start + info.FileIdentityLength as usize).min(std::mem::size_of_val(&buffer));
    // SAFETY: start..end is inside the buffer.
    let bytes = unsafe {
        std::slice::from_raw_parts(buffer.as_ptr().cast::<u8>().add(start), end.saturating_sub(start))
    };
    Ok(PlaceholderInfo {
        in_sync: info.InSyncState == CF_IN_SYNC_STATE_IN_SYNC,
        pinned: info.PinState == CF_PIN_STATE_PINNED,
        noted: size_in(bytes),
        version: version_in(bytes),
    })
}

/// The phone's version the placeholder at `path` was made from.
#[cfg(windows)]
fn placeholder_version(path: &Path) -> Option<PhoneVersion> {
    look_into(path)?.0.version
}

/// What the placeholder at `path` says, and how the file is.
#[cfg(windows)]
fn look_into(path: &Path) -> Option<(PlaceholderInfo, Option<FileStamp>)> {
    // Looking is enough by itself; reading is asked for where it isn't.
    [FILE_READ_ATTRIBUTES.0, FILE_READ_ATTRIBUTES.0 | FILE_READ_DATA.0].into_iter().find_map(|access| {
        let handle = open_file(path, access, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)?;
        let info = placeholder_info(handle);
        let stamp = stamp_of(handle);
        // SAFETY: handle came from CreateFileW.
        let _ = unsafe { CloseHandle(handle) };
        Some((info?, stamp))
    })
}

/// Why a file still shows the version it had.
#[cfg(windows)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NotShown {
    /// Something has it open.
    InUse,
    /// It changed here, the user keeps it on this PC, or Windows wouldn't.
    Kept,
}

/// Makes the file at `path` show the phone's `version`: its size and date,
/// with the data left to download. It must be in sync with the phone, or, with
/// `sent`, still be as it was when that was sent to the phone under another
/// name.
#[cfg(windows)]
fn show_version(path: &Path, version: PhoneVersion, sent: Option<FileStamp>) -> Result<(), NotShown> {
    // What was sent is told by its stamp, which needs a handle of Windows' own.
    let file = if sent.is_some() { None } else { Yielding::open(path) };
    if let Some(file) = file {
        return show_version_in(file.0, path, version, sent);
    }
    let handle = open_alone(path).ok_or(NotShown::InUse)?;
    let shown = show_version_in(handle, path, version, sent);
    // SAFETY: handle came from CreateFileW.
    let _ = unsafe { CloseHandle(handle) };
    shown
}

/// A file nobody else has open, for the Cloud Files calls only. A program that opens it isn't
/// turned away: it waits for the call that's on, and this handle is no good from then on. That's
/// how Microsoft recommends it for dropping a file's data.
#[cfg(windows)]
struct Yielding(HANDLE);

#[cfg(windows)]
impl Yielding {
    /// `None` when somebody has it open, or for a read-only file.
    fn open(path: &Path) -> Option<Self> {
        let wide = wide_path(path);
        // SAFETY: wide is null-terminated; the handle is closed on drop.
        unsafe {
            CfOpenFileWithOplock(
                PCWSTR(wide.as_ptr()),
                CF_OPEN_FILE_FLAG_EXCLUSIVE | CF_OPEN_FILE_FLAG_WRITE_ACCESS,
            )
        }
        .ok()
        .map(Self)
    }
}

#[cfg(windows)]
impl Drop for Yielding {
    fn drop(&mut self) {
        // SAFETY: it came from CfOpenFileWithOplock and is closed once.
        unsafe { CfCloseHandle(self.0) };
    }
}

#[cfg(windows)]
fn show_version_in(
    handle: HANDLE,
    path: &Path,
    version: PhoneVersion,
    sent: Option<FileStamp>,
) -> Result<(), NotShown> {
    let info = placeholder_info(handle).ok_or(NotShown::Kept)?;
    if sent.map_or(!info.in_sync, |sent| stamp_of(handle) != Some(sent)) {
        return Err(NotShown::Kept);
    }
    // Whether any of its data is here, whole or in part.
    let has_data = placeholder_state(path).is_none_or(|state| {
        (state.0 & CF_PLACEHOLDER_STATE_PARTIAL.0) == 0
            || (state.0 & CF_PLACEHOLDER_STATE_PARTIALLY_ON_DISK.0) != 0
    });
    // Nothing that didn't go out is dropped, also if Windows calls it in sync. Asked by the path:
    // a [`Yielding`] handle is good for the Cloud Files calls only. Whoever opens the file to write
    // after this makes the call below fail.
    if sent.is_none() && has_data && file_stamp(path).is_none_or(|stamp| info.appended_to(stamp)) {
        return Err(NotShown::Kept);
    }
    if has_data && info.pinned {
        tracing::debug!("a file kept on this PC changed on the phone; it stays as it is here");
        return Err(NotShown::Kept);
    }
    let metadata = placeholder_metadata(false, version.size, version.modified);
    let identity = identity_with_size(Some(version), version.size);
    let flags = if has_data {
        CF_UPDATE_FLAG_MARK_IN_SYNC | CF_UPDATE_FLAG_DEHYDRATE
    } else {
        CF_UPDATE_FLAG_MARK_IN_SYNC
    };
    // A change made here since it was looked at makes this fail.
    let flags = if sent.is_none() { flags | CF_UPDATE_FLAG_VERIFY_IN_SYNC } else { flags };
    // SAFETY: handle is open with write access and by nobody else, as dropping
    // the data asks for; metadata and identity are valid for the call.
    unsafe {
        CfUpdatePlaceholder(
            handle,
            Some(&metadata),
            Some(identity.as_ptr().cast()),
            identity.len() as u32,
            None,
            flags,
            // Where it is in the journal needn't match: nobody else has it open.
            None,
            None,
        )
    }
    .map_err(|e| {
        tracing::debug!(error = %e, has_data, "couldn't show a file's version");
        NotShown::Kept
    })
}

/// Notes that the placeholder at `path` has the phone's `version`, without
/// touching its data or whether it's in sync.
#[cfg(windows)]
fn set_version(path: &Path, version: PhoneVersion) {
    let _ = update_identity(path, version, CF_UPDATE_FLAG_NONE);
}

/// Marks a file as changed here and made from no version the phone has, so
/// it's sent beside the phone's. Returns whether it is.
#[cfg(windows)]
fn mark_not_from_phone(path: &Path) -> bool {
    update_identity(path, NO_VERSION, CF_UPDATE_FLAG_CLEAR_IN_SYNC)
}

/// A version no file on the phone has.
#[cfg(windows)]
const NO_VERSION: PhoneVersion = PhoneVersion { size: 0, modified: -1 };

#[cfg(windows)]
fn update_identity(path: &Path, version: PhoneVersion, flags: CF_UPDATE_FLAGS) -> bool {
    let Ok(handle) = open_placeholder(path, false) else { return false };
    let identity = identity_of(Some(version));
    // SAFETY: handle is open with write access; identity is valid for the call.
    let updated = unsafe {
        CfUpdatePlaceholder(
            handle,
            None,
            Some(identity.as_ptr().cast()),
            identity.len() as u32,
            None,
            flags,
            None,
            None,
        )
    };
    // SAFETY: handle came from CreateFileW.
    let _ = unsafe { CloseHandle(handle) };
    updated.is_ok()
}

/// Opens a file to look at it, whoever else has it open.
#[cfg(windows)]
fn open_shared(path: &Path) -> Option<HANDLE> {
    open_file(path, FILE_READ_ATTRIBUTES.0, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
}

/// Opens a file to change it, only while nobody else has it open.
#[cfg(windows)]
fn open_alone(path: &Path) -> Option<HANDLE> {
    open_file(path, FILE_WRITE_DATA.0 | FILE_WRITE_ATTRIBUTES.0, FILE_SHARE_NONE)
        // A read-only file. Reading counts as well: with attributes alone,
        // Windows doesn't look at who else has it open. Dropping its data takes
        // the right to change who may use it, which its owner has.
        .or_else(|| {
            open_file(path, FILE_READ_DATA.0 | FILE_WRITE_ATTRIBUTES.0 | WRITE_DAC.0, FILE_SHARE_NONE)
        })
        .or_else(|| open_file(path, FILE_READ_DATA.0 | FILE_WRITE_ATTRIBUTES.0, FILE_SHARE_NONE))
}

#[cfg(windows)]
fn open_file(path: &Path, access: u32, share: FILE_SHARE_MODE) -> Option<HANDLE> {
    let wide = wide_path(path);
    // SAFETY: wide is null-terminated; the caller closes the handle.
    unsafe {
        CreateFileW(
            PCWSTR(wide.as_ptr()),
            access,
            share,
            None,
            OPEN_EXISTING,
            FILE_FLAGS_AND_ATTRIBUTES(0),
            None,
        )
    }
    .ok()
}

/// Removes the placeholders in `local_dir` (the phone's `rel_folder`) for
/// what the phone no longer has. Only what's in sync goes: anything changed
/// or added on the PC that hasn't reached the phone yet stays, and so does
/// a folder holding some. So does anything already being removed, like a
/// folder the phone just deleted on its way to the Recycle Bin.
///
/// What was downloaded may be all there is, and a phone's list doesn't say why something isn't
/// in it: [`goes`] tells what counts as deleted there. Everything else that's downloaded stays
/// and is noted ([`names::LEFT`]), until the phone lists that very file again. Returns where that's
/// new.
#[cfg(windows)]
fn remove_gone(
    root: &ActiveRoot,
    rel_folder: &str,
    local_dir: &Path,
    on_phone: &HashSet<String>,
    storage: Option<&str>,
) -> Vec<LeftHere> {
    let mut told = Vec::new();
    let Ok(children) = std::fs::read_dir(local_dir) else { return told };
    let children: Vec<std::fs::DirEntry> = children.flatten().collect();
    let same = {
        let mut storages = lock(&root.storages);
        let before = match storage {
            Some(now) => storages.insert(rel_folder.to_owned(), now.to_owned()),
            None => storages.remove(rel_folder),
        };
        before.as_deref().zip(storage).map(|(before, now)| before == now)
    };
    if same != Some(true) {
        note_storages(root);
        lock(&root.unlisted).retain(|rel| parent_of(rel) != rel_folder);
    }
    // The phone may have made the folder again for what was sent from here.
    let made = lock(&root.made).forget(|folder| folder == rel_folder);
    let same = same.filter(|_| !made);
    let in_folder =
        |name: &str| if rel_folder.is_empty() { name.to_owned() } else { format!("{rel_folder}/{name}") };
    let folder = Listed {
        same,
        internal: storage == Some(INTERNAL),
        nothing: on_phone.is_empty(),
        // One file that was the last in its folder was more likely deleted.
        several: on_phone.is_empty()
            && children.iter().filter(|c| space::has_copies(&c.path())).nth(1).is_some(),
    };
    let mut left = HashSet::new();
    let mut files_left = false;
    // Another card: also what has the name of a file here is another one, unless it's just as old
    // and as long ([`update_shown`]).
    if same == Some(false) {
        for child in children.iter().filter(|c| !c.path().is_dir() && space::has_copies(&c.path())) {
            left.insert(in_folder(&child.file_name().to_string_lossy()));
        }
    }
    for child in &children {
        let name = child.file_name().to_string_lossy().into_owned();
        // What's in the phone's trash was shown up to 0.1.7.
        if on_phone.contains(name.as_str()) || (stays_here(&name) && !is_trash_name(&name)) {
            continue;
        }
        let (path, rel) = (child.path(), in_folder(&name));
        let is_dir = path.is_dir();
        // One at the top that isn't known to be on the phone's own storage may be a card.
        if is_dir && rel_folder.is_empty() && local_state(&path) == LocalState::Mirror {
            let own = storage.is_some() && lock(&root.storages).get(&rel).map(String::as_str) == storage;
            if !own && !(removable(&path) && !space::has_copies(&path)) {
                lock(&root.away).add(HashSet::from([rel.clone()]));
            }
        }
        if is_dir {
            folder_gone(&mut lock(&root.storages), &rel);
        }
        // Also when something in it still has to be sent: the phone makes the folder again for
        // that, with nothing else in it. On the disk before anything else is done here.
        if is_dir && !is_removing(root, &rel) && !root.deletes.covers(&rel) && note_left_in(root, &rel, &path)
        {
            told.push(LeftHere::Folder(rel.clone()));
        }
        if !removable(&path) {
            continue;
        }
        if !is_dir && space::has_copies(&path) {
            let kept = space::pin_at(&path) == space::Pin::Keep;
            let known = lock(&root.left).contains(&rel) || left.contains(&rel);
            if !goes(kept, known, folder) {
                files_left |= !lock(&root.left).contains(&rel);
                left.insert(rel);
                continue;
            }
        }
        if !start_removing(root, &rel, true) {
            continue;
        }
        note_own_delete(root, &rel);
        if is_dir && space::has_copies(&path) {
            if let Err(e) = drop_cloud_only(&path) {
                tracing::debug!(error = %e, "can't clear a folder the phone doesn't show");
            }
            // Something new by the name of what's gone isn't made from it.
            lock(&root.known).forget(&rel);
            let mut folders = vec![rel.clone()];
            while let Some(folder) = folders.pop() {
                folders.extend(note_shown(root, &folder));
            }
            stop_removing(root, &rel);
            continue;
        }
        let removed = if is_dir { std::fs::remove_dir_all(&path) } else { std::fs::remove_file(&path) };
        match removed {
            Ok(()) => {
                lock(&root.known).forget(&rel);
                lock(&root.left).forget(|name| is_within(name, &rel));
            }
            Err(e) => tracing::debug!(error = %e, "can't remove a file the phone no longer has"),
        }
        stop_removing(root, &rel);
    }
    lock(&root.left).add(left);
    if files_left {
        told.push(LeftHere::FilesOf(rel_folder.to_owned()));
    }
    told
}

/// Notes the downloaded files in the folder `rel`, which the phone doesn't have, as staying here
/// ([`names::LEFT`]). Whether some weren't noted yet.
#[cfg(windows)]
fn note_left_in(root: &ActiveRoot, rel: &str, path: &Path) -> bool {
    let copies = space::copies_at(path, rel);
    let mut left = lock(&root.left);
    let new = copies.iter().any(|copy| !left.contains(copy));
    left.add(copies);
    new
}

/// To be called before something the phone has none of is sent there as `rel`. The phone makes the
/// folders it needs for it. If it had lost one, everything else in that folder would then look
/// deleted there: it's noted as staying here first ([`names::LEFT`]). For a folder that goes only
/// after this looked, it's noted that something was sent into it ([`names::MADE`]).
#[cfg(windows)]
async fn note_lost_folders(
    root: &Arc<ActiveRoot>,
    node: &nectarlink_core::Node,
    rel: &str,
) -> Result<(), nectarlink_core::Error> {
    // Once for many files dropped into a folder: it's listed whole for this.
    const SEEN_FOR: Duration = Duration::from_secs(30);
    let parent = parent_of(rel).to_owned();
    if parent.is_empty() {
        return Ok(());
    }
    let seen = lock(&root.seen_there).get(&parent).copied().filter(|(at, _)| at.elapsed() < SEEN_FOR);
    let (look, within) = (root.clone(), parent.clone());
    let any = tokio::task::spawn_blocking(move || {
        // Each folder it's in can be the one that's lost, and hold the copies.
        let top = within.split('/').next().unwrap_or(&within);
        let any = seen.map_or_else(|| space::has_copies(&local_path(&look.root_path, top)), |(_, any)| any);
        if any {
            let folders = std::iter::successors(Some(within.as_str()), |folder| Some(parent_of(folder)));
            let folders = folders.take_while(|folder| !folder.is_empty()).map(str::to_owned).collect();
            lock(&look.made).add(folders);
        }
        any
    });
    let any = any.await.unwrap_or(true);
    if seen.is_some() {
        return Ok(());
    }
    {
        let mut seen = lock(&root.seen_there);
        seen.retain(|_, (at, _)| at.elapsed() < SEEN_FOR);
        if !any {
            seen.insert(parent, (std::time::Instant::now(), false));
            return Ok(());
        }
    }
    let (mut folder, mut lost) = (parent.clone(), None);
    while !folder.is_empty() {
        let listed = list_folder(node, root.device, &folder).await;
        match listed {
            Ok(_) => break,
            Err(nectarlink_core::Error::NotFound) => {
                let above = parent_of(&folder).to_owned();
                lost = Some(std::mem::replace(&mut folder, above));
            }
            Err(e) => return Err(e),
        }
    }
    if let Some(lost) = lost {
        let (look, rel) = (root.clone(), lost.clone());
        let new = tokio::task::spawn_blocking(move || {
            note_left_in(&look, &rel, &local_path(&look.root_path, &rel))
        });
        if new.await.unwrap_or(false) {
            tell_left(root, &LeftHere::Folder(lost));
        }
    }
    lock(&root.seen_there).insert(parent, (std::time::Instant::now(), true));
    Ok(())
}

/// Where downloaded files stay that the phone doesn't list any more.
#[cfg(windows)]
#[derive(Debug, PartialEq, Eq)]
enum LeftHere {
    /// All of a folder.
    Folder(String),
    /// Some files directly in one that's still there.
    FilesOf(String),
}

/// What a phone calls its own storage, as against a card's ID (`docs/protocol/storage.md` §3.1).
#[cfg(windows)]
const INTERNAL: &str = "internal";

/// How the phone listed a folder.
#[cfg(windows)]
#[derive(Clone, Copy, Debug)]
struct Listed {
    /// Whether it's on the same storage as when it was read before. `None` if that can't be told.
    same: Option<bool>,
    /// It's on the phone's own storage.
    internal: bool,
    /// There's nothing in it.
    nothing: bool,
    /// And more than one thing in it is downloaded here.
    several: bool,
}

/// Whether a downloaded file that isn't in its folder's list any more was deleted on the phone,
/// and goes here too. One that was `left` here before stays. One the user keeps on this PC goes
/// only if its folder was there before and after, on the phone's own storage and with something in
/// it. Never from a card or a USB drive: one that's failing can list a part of its files and say
/// nothing. Phones before 0.1.9 don't say which storage it is: that counts as not the phone's own.
/// Any other goes unless it's known to be another storage, or its folder was emptied.
#[cfg(windows)]
fn goes(kept: bool, left: bool, folder: Listed) -> bool {
    if left {
        false
    } else if kept {
        folder.internal && folder.same == Some(true) && !folder.nothing
    } else {
        folder.same != Some(false) && !folder.several
    }
}

/// The phone doesn't have the folder `rel`: seen again, what's in it may be another's. A folder at
/// the top that was on the phone's own storage is still known as that ([`waits_for_its_card`]).
/// Its downloaded files are noted as left by then.
#[cfg(windows)]
fn folder_gone(storages: &mut HashMap<String, String>, rel: &str) {
    let own = !rel.contains('/') && storages.get(rel).is_some_and(|id| storages.get("") == Some(id));
    storages.retain(|folder, _| !is_within(folder, rel) || (own && folder == rel));
}

/// Writes down [`ActiveRoot::storages`] in a moment, once for a burst. Without it, nothing that's
/// kept goes after the next start until its folder was read twice.
#[cfg(windows)]
fn note_storages(root: &ActiveRoot) {
    if root.noting_storages.swap(true, Ordering::Relaxed) {
        return;
    }
    let device = root.device;
    core_host::spawn(async move {
        tokio::time::sleep(Duration::from_secs(3)).await;
        let Some(root) = get_active_root(&device) else { return };
        let _ = tokio::task::spawn_blocking(move || {
            root.noting_storages.store(false, Ordering::Relaxed);
            let storages = lock(&root.storages).clone();
            if let Some(file) = names::file_for(names::STORAGES, device)
                && let Err(error) = names::write_json(&file, &storages)
            {
                tracing::debug!(%error, "can't note which storage a phone's folders are on");
            }
        })
        .await;
    });
}

/// Whether files may not go to `rel` now: it's in a folder at the top that the phone doesn't show.
/// With an SD card out, the phone would make a folder of that name in its own storage.
#[cfg(windows)]
fn waits_for_its_card(root: &ActiveRoot, rel: &str) -> bool {
    lock(&root.away).contains(rel.split('/').next().unwrap_or(rel))
}

/// Shows a notification about a file or folder in a phone's folder.
#[cfg(windows)]
fn tell_about(root: &ActiveRoot, what: &str, rel: &str, title: String, body: String) {
    platform::toast::show(platform::toast::Toast {
        device: crate::transfers::TOAST_GROUP.into(),
        key: format!("storage-{what}-{}-{rel}", root.device),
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
    });
}

/// Says that the phone has other files by the names of some that are kept outside its folder now:
/// once for all, as another card can have a thousand of them.
#[cfg(windows)]
fn note_aside(root: &Arc<ActiveRoot>, rel: &str, kept: PathBuf) {
    let mut noted = lock(&root.aside);
    noted.push((rel.to_owned(), kept));
    if noted.len() > 1 {
        return;
    }
    drop(noted);
    let root = root.clone();
    core_host::spawn(async move {
        let mut told = 0;
        loop {
            tokio::time::sleep(Duration::from_secs(10)).await;
            let mut noted = lock(&root.aside);
            if noted.len() == told {
                let all = std::mem::take(&mut *noted);
                drop(noted);
                tell_aside(&root, &all);
                return;
            }
            told = noted.len();
        }
    });
}

#[cfg(windows)]
fn tell_aside(root: &ActiveRoot, all: &[(String, PathBuf)]) {
    let [(rel, kept), more @ ..] = all else { return };
    if more.is_empty() {
        let name = rel.rsplit('/').next().unwrap_or(rel);
        let folder = kept.parent().unwrap_or(kept);
        tell_about(
            root,
            "aside",
            "",
            tr!("Storage", "“%1” is another file on %2 now", name, root.name),
            tr!("Storage", "The one you downloaded before is in %1.", folder.display()),
        );
        return;
    }
    // The folder that all of them are in.
    let base = kept.ancestors().nth(rel.split('/').count()).unwrap_or(kept);
    tell_about(
        root,
        "aside",
        "",
        tr!("Storage", "%1 files on %2 are different ones now", all.len(), root.name),
        tr!("Storage", "The ones you downloaded before are in %1.", base.display()),
    );
}

/// Says that the phone doesn't list something any more, and what became of it here.
#[cfg(windows)]
fn tell_left(root: &ActiveRoot, left: &LeftHere) {
    match left {
        LeftHere::Folder(rel) => tell_about(
            root,
            "away",
            rel,
            tr!("Storage", "“%1” isn't on %2 any more", rel.rsplit('/').next().unwrap_or(rel), root.name),
            tr!(
                "Storage",
                "What was downloaded from it stays on this PC. If you don't need it, delete the folder here."
            ),
        ),
        LeftHere::FilesOf(rel) => {
            let folder = rel.rsplit('/').next().filter(|name| !name.is_empty()).unwrap_or(&root.name);
            tell_about(
                root,
                "left",
                rel,
                tr!("Storage", "Files in “%1” aren't on %2 any more", folder, root.name),
                tr!("Storage", "What you downloaded stays on this PC. Delete it here if you don't need it."),
            );
        }
    }
}

/// Whether `path` and everything under it only mirror the phone.
#[cfg(windows)]
fn removable(path: &Path) -> bool {
    if local_state(path) != LocalState::Mirror {
        return false;
    }
    if !path.is_dir() {
        return true;
    }
    std::fs::read_dir(path).is_ok_and(|children| children.flatten().all(|c| removable(&c.path())))
}

/// Watches the sync root directory for files or folders dropped in by the user
/// and uploads them to the phone via `storage.write` / `storage.mkdir`.
#[cfg(windows)]
fn start_directory_watcher(root: Arc<ActiveRoot>, stop: Arc<AtomicBool>) {
    let _ = std::thread::Builder::new().name("storage-watch".into()).spawn(move || {
        let wide_dir = to_wide_null(&root.root_path);
        // SAFETY: wide_dir is a valid null-terminated path.
        let dir_handle = unsafe {
            CreateFileW(
                PCWSTR(wide_dir.as_ptr()),
                FILE_LIST_DIRECTORY.0,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                None,
                OPEN_EXISTING,
                FILE_FLAG_BACKUP_SEMANTICS,
                None,
            )
        };
        // Files dropped in this folder won't go to the phone: say why.
        let Some(dir_handle) = dir_handle.ok().filter(|h| *h != INVALID_HANDLE_VALUE) else {
            tracing::warn!("can't watch the phone's folder for files to upload");
            return;
        };

        let mut buf = vec![0u64; 8192];
        while !stop.load(Ordering::Relaxed) {
            let mut bytes_returned = 0u32;
            // SAFETY: buf is 8-byte aligned and valid for ReadDirectoryChangesW.
            let ok = unsafe {
                ReadDirectoryChangesW(
                    dir_handle,
                    buf.as_mut_ptr().cast(),
                    (buf.len() * std::mem::size_of::<u64>()) as u32,
                    true,
                    FILE_NOTIFY_CHANGE_FILE_NAME
                        | FILE_NOTIFY_CHANGE_DIR_NAME
                        | FILE_NOTIFY_CHANGE_ATTRIBUTES
                        | FILE_NOTIFY_CHANGE_LAST_WRITE
                        | FILE_NOTIFY_CHANGE_SIZE,
                    Some(&mut bytes_returned),
                    None,
                    None,
                )
            }
            .is_ok();

            if stop.load(Ordering::Relaxed) {
                break;
            }
            if !ok {
                tracing::warn!(
                    "no longer watching the phone's folder: files dropped in it wait for the next connection"
                );
                break;
            }
            // More changes at once than fit: Windows drops them all and says
            // so with nothing. What needs sending is looked for instead.
            if bytes_returned == 0 {
                core_host::spawn(send_unsent(root.clone()));
                space::tend(&root);
                continue;
            }

            let changed_paths = parse_notify_buffer(
                // SAFETY: bytes_returned bytes were initialized by ReadDirectoryChangesW.
                unsafe { std::slice::from_raw_parts(buf.as_ptr().cast::<u8>(), bytes_returned as usize) },
            );

            let mut picked = false;
            for rel_win in changed_paths {
                let rel_slash = rel_win.replace('\\', "/");
                let full_path = root.root_path.join(&rel_win);
                picked = picked || space::asks_for_something(&full_path);
                if rel_slash.is_empty() || rel_slash.split('/').any(stays_here) {
                    continue;
                }
                if !needs_upload(&full_path) || is_removing(&root, &rel_slash) {
                    continue;
                }
                queue_upload(&root, rel_slash);
            }
            if picked {
                space::tend(&root);
            }
        }

        // SAFETY: dir_handle was opened with CreateFileW above.
        let _ = unsafe { CloseHandle(dir_handle) };
    });
}

#[cfg(windows)]
fn parse_notify_buffer(bytes: &[u8]) -> Vec<String> {
    let mut out = Vec::new();
    let mut offset = 0usize;
    while offset + std::mem::size_of::<FILE_NOTIFY_INFORMATION>() <= bytes.len() {
        // SAFETY: offset is within bounds and 4-byte aligned in ReadDirectoryChangesW buffer.
        let info = unsafe { &*(bytes.as_ptr().add(offset) as *const FILE_NOTIFY_INFORMATION) };
        let name_bytes = info.FileNameLength as usize;
        let name_offset = offset + std::mem::offset_of!(FILE_NOTIFY_INFORMATION, FileName);
        if name_offset + name_bytes <= bytes.len()
            && matches!(info.Action, FILE_ACTION_ADDED | FILE_ACTION_MODIFIED | FILE_ACTION_RENAMED_NEW_NAME)
        {
            // SAFETY: FileName is a UTF-16 slice of `name_bytes / 2` u16 elements.
            let wide = unsafe {
                std::slice::from_raw_parts(bytes.as_ptr().add(name_offset) as *const u16, name_bytes / 2)
            };
            let rel = std::ffi::OsString::from_wide(wide).to_string_lossy().into_owned();
            if !out.contains(&rel) {
                out.push(rel);
            }
        }
        if info.NextEntryOffset == 0 {
            break;
        }
        offset = offset.saturating_add(info.NextEntryOffset as usize);
    }
    out
}

/// Whether a placeholder folder's contents are all here (it was read
/// from the phone), from its attributes, without listing it.
#[cfg(windows)]
fn fully_listed(full_path: &Path) -> bool {
    placeholder_state(full_path).is_some_and(|state| {
        (state.0 & CF_PLACEHOLDER_STATE_PLACEHOLDER.0) != 0 && (state.0 & CF_PLACEHOLDER_STATE_PARTIAL.0) == 0
    })
}

/// A file or folder's attributes and reparse tag, as a directory listing
/// gives them, or `None` if it isn't there.
#[cfg(windows)]
fn find_attributes(full_path: &Path) -> Option<(u32, u32)> {
    look_up(full_path).ok()
}

/// [`find_attributes`], with what Windows says when it doesn't find it.
#[cfg(windows)]
fn look_up(full_path: &Path) -> windows::core::Result<(u32, u32)> {
    let wide = wide_path(full_path);
    let mut find_data = WIN32_FIND_DATAW::default();
    // SAFETY: wide is null-terminated and find_data is a valid struct.
    let handle = unsafe { FindFirstFileW(PCWSTR(wide.as_ptr()), &mut find_data) }?;
    // SAFETY: handle came from FindFirstFileW.
    let _ = unsafe { FindClose(handle) };
    // dwReserved0 holds the reparse tag.
    Ok((find_data.dwFileAttributes, find_data.dwReserved0))
}

#[cfg(windows)]
fn placeholder_state(full_path: &Path) -> Option<CF_PLACEHOLDER_STATE> {
    let (attributes, tag) = find_attributes(full_path)?;
    // SAFETY: plain values read by FindFirstFileW.
    Some(unsafe { CfGetPlaceholderStateFromAttributeTag(attributes, tag) })
}

/// What a file or folder in the phone's folder is.
#[cfg(windows)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LocalState {
    /// The phone has it as it is here.
    Mirror,
    /// Added or changed here, and not on the phone yet.
    NeedsUpload,
    /// Windows can't say. Never taken for a copy of the phone's.
    Unknown,
}

#[cfg(windows)]
fn local_state(full_path: &Path) -> LocalState {
    let Some((attributes, tag)) = find_attributes(full_path) else { return LocalState::Unknown };
    // SAFETY: plain values read by FindFirstFileW.
    let state = unsafe { CfGetPlaceholderStateFromAttributeTag(attributes, tag) };
    if state == CF_PLACEHOLDER_STATE_INVALID {
        return LocalState::Unknown;
    }
    if (state.0 & CF_PLACEHOLDER_STATE_PLACEHOLDER.0) == 0 || (state.0 & CF_PLACEHOLDER_STATE_IN_SYNC.0) == 0
    {
        return LocalState::NeedsUpload;
    }
    let is_dir = attributes & FILE_ATTRIBUTE_DIRECTORY.0 != 0;
    if is_dir || file_data(state, attributes) != FileData::Here {
        return LocalState::Mirror;
    }
    // In sync, says Windows, which doesn't notice one kind of write.
    match look_into(full_path) {
        Some((info, Some(stamp))) if !info.appended_to(stamp) => LocalState::Mirror,
        Some((_, Some(_))) => LocalState::NeedsUpload,
        _ => LocalState::Unknown,
    }
}

/// Whether `full_path` is a new file or folder, or a placeholder changed here
/// since it was in sync.
#[cfg(windows)]
fn needs_upload(full_path: &Path) -> bool {
    local_state(full_path) == LocalState::NeedsUpload
}

/// What in the phone's folder still has to be sent, in the folders the PC
/// shows. A new folder is one entry: sending it brings what's in it along.
#[cfg(windows)]
fn unsent_items(root_path: &Path) -> Vec<String> {
    const MOST_FOLDERS: usize = 10_000;
    let mut found = Vec::new();
    let mut folders = vec![String::new()];
    let mut read = 0;
    while let Some(folder) = folders.pop() {
        if read == MOST_FOLDERS {
            break;
        }
        read += 1;
        let Ok(children) = std::fs::read_dir(local_path(root_path, &folder)) else { continue };
        for child in children.flatten() {
            let name = child.file_name().to_string_lossy().into_owned();
            if stays_here(&name) {
                continue;
            }
            let path = child.path();
            let rel = if folder.is_empty() { name } else { format!("{folder}/{name}") };
            match local_state(&path) {
                LocalState::NeedsUpload => found.push(rel),
                // Only folders already read: looking into another fetches it.
                LocalState::Mirror if path.is_dir() && fully_listed(&path) => folders.push(rel),
                LocalState::Mirror | LocalState::Unknown => {}
            }
        }
    }
    found
}

/// Sends what the phone hasn't got yet: what couldn't be sent before, and
/// what changed while nobody watched.
#[cfg(windows)]
async fn send_unsent(root: Arc<ActiveRoot>) {
    let root_path = root.root_path.clone();
    let found = tokio::task::spawn_blocking(move || unsent_items(&root_path)).await.unwrap_or_default();
    let left = lock(&root.uploads).unsent();
    for rel in left.into_iter().chain(found) {
        queue_upload(&root, rel);
    }
}

/// Sends `rel` to the phone in the background, unless it's being sent: then
/// that sends it once more.
#[cfg(windows)]
fn queue_upload(root: &Arc<ActiveRoot>, rel: String) {
    if !lock(&root.uploads).begin(&rel) {
        return;
    }
    let root = root.clone();
    core_host::spawn(async move {
        // Brief debounce so Explorer finishes writing the dropped file.
        tokio::time::sleep(Duration::from_millis(350)).await;
        send_begun(&root, &rel).await;
    });
}

/// Sends `rel`, which [`Uploads::begin`] said to, until the phone has it as
/// it is here or can't take it now.
#[cfg(windows)]
async fn send_begun(root: &Arc<ActiveRoot>, rel: &str) {
    let full_path = local_path(&root.root_path, rel);
    loop {
        let sent = upload_local_item(root, rel, &full_path).await;
        if !lock(&root.uploads).finish(rel, sent) || root.stop_watcher.load(Ordering::Relaxed) {
            break;
        }
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
    tell_waiting(root);
    retry_unsent(root);
}

/// [`send_begun`] for a folder's own files, whose sending waits for this.
#[cfg(windows)]
fn send_begun_boxed<'a>(
    root: &'a Arc<ActiveRoot>,
    rel: &'a str,
) -> std::pin::Pin<Box<dyn Future<Output = ()> + Send + 'a>> {
    Box::pin(send_begun(root, rel))
}

/// Tries what couldn't be sent again after a while. A phone that's away gets
/// it when it's back ([`refresh_known_folders`]).
#[cfg(windows)]
fn retry_unsent(root: &Arc<ActiveRoot>) {
    let Some(delay) = lock(&root.uploads).retry_in() else { return };
    let root = root.clone();
    core_host::spawn(async move {
        tokio::time::sleep(delay).await;
        lock(&root.uploads).retry_due();
        if root.online.load(Ordering::Relaxed) && !root.stop_watcher.load(Ordering::Relaxed) {
            let unsent = lock(&root.uploads).unsent();
            for rel in unsent {
                queue_upload(&root, rel);
            }
        }
    });
}

/// Says how many files wait here for the phone, once for a burst, and takes
/// that back when none do.
#[cfg(windows)]
fn tell_waiting(root: &Arc<ActiveRoot>) {
    if root.telling.swap(true, Ordering::Relaxed) {
        return;
    }
    let root = root.clone();
    core_host::spawn(async move {
        tokio::time::sleep(Duration::from_secs(3)).await;
        root.telling.store(false, Ordering::Relaxed);
        let count = lock(&root.uploads).waiting.len();
        let told = root.told_waiting.swap(count, Ordering::Relaxed);
        let key = format!("storage-waiting-{}", root.device);
        if count == 0 {
            if told > 0 {
                platform::toast::remove(crate::transfers::TOAST_GROUP, &key);
            }
            return;
        }
        if count <= told {
            return;
        }
        platform::toast::show(platform::toast::Toast {
            device: crate::transfers::TOAST_GROUP.into(),
            key,
            title: if count == 1 {
                tr!("Storage", "1 file is waiting for %1", root.name)
            } else {
                tr!("Storage", "%1 files are waiting for %2", count, root.name)
            },
            body: tr!("Storage", "NectarLink sends what's waiting as soon as the phone can take it."),
            attribution: "NectarLink".into(),
            icon: None,
            image: None,
            actions: Vec::new(),
            reply: None,
            // The first one says it; the rest only keep the number right.
            silent: told > 0,
            progress: None,
            call: false,
            persistent: false,
        });
    });
}

/// Sends what's at `full_path` to the phone as `rel`, if the phone hasn't
/// got it as it is.
#[cfg(windows)]
async fn upload_local_item(root: &Arc<ActiveRoot>, rel: &str, full_path: &Path) -> Sent {
    // The one it takes the place of goes first, or this one might go for it.
    root.deletes.none_over(rel).await;
    // Leaving the phone's folder, or deleted on the phone: sending it
    // would bring it back.
    if is_removing(root, rel) || !full_path.exists() || !needs_upload(full_path) {
        return Sent::Done;
    }
    // Windows may drop the data of what it calls in sync, by itself after a while.
    if !full_path.is_dir() && look_into(full_path).is_some_and(|(info, _)| info.in_sync) {
        mark_changed(full_path);
    }
    let Some(node) = core_host::node() else { return Sent::Waiting };
    if waits_for_its_card(root, rel) {
        return Sent::Waiting;
    }
    if full_path.is_dir() {
        if let Err(e) = note_lost_folders(root, &node, rel).await {
            return not_sent(root, &e);
        }
        if let Err(e) = node.storage_mkdir(root.device, rel).await {
            return not_sent(root, &e);
        }
        // A folder moved in, like one put back from the Recycle Bin,
        // brings its files along, and Windows reports only the folder.
        if let Ok(children) = std::fs::read_dir(full_path) {
            for child in children.flatten() {
                let child_rel = format!("{rel}/{}", child.file_name().to_string_lossy());
                // Of what's hidden, only what the phone had before goes back to it.
                if is_hidden(&child_rel) && !lock(&root.hidden_left).contains(&child_rel) {
                    continue;
                }
                let child_path = child.path();
                // Still being copied in: it's sent once Windows reports it.
                if child_path.is_file() && needs_upload(&child_path) && being_written(&child_path) {
                    continue;
                }
                if lock(&root.uploads).begin(&child_rel) {
                    send_begun_boxed(root, &child_rel).await;
                }
            }
        }
        mark_path_in_sync(full_path, None);
        return Sent::Done;
    }
    if still_the_phones(root, rel, full_path) {
        told("only renamed", rel);
        return Sent::Done;
    }
    // A copy the phone may not have any more isn't sent back to it.
    if let Some(sent) = copies::take_back(root, rel, full_path) {
        return sent;
    }
    let Some(before) = file_stamp(full_path) else { return Sent::Busy };
    // The phone has just this, and it couldn't be marked then.
    if lock(&root.unmarked).get(rel) == Some(&before) {
        let Some(version) = lock(&root.known).get(rel) else { return Sent::Done };
        return match mark_sent(full_path, before, Some(version)) {
            Marked::Yes => {
                lock(&root.unmarked).remove(rel);
                Sent::Done
            }
            Marked::ChangedSince => Sent::Changed,
            Marked::InUse => Sent::Busy,
            Marked::No => Sent::Done,
        };
    }
    // Never closed, so there's always a permit to wait for.
    let slot = root.upload_slots.acquire().await;
    let _under_way = moving::FOLDER.begin();
    // The phone is asked for every file. One it has that nobody saw here, or
    // that was edited there since, never makes way for the one here.
    let base = match placeholder_version(full_path) {
        Some(NO_VERSION) => None,
        Some(version) => Some(version),
        None => lock(&root.known).get(rel),
    };
    let ours = PhoneVersion { size: before.size, modified: filetime_ticks_to_unix_ms(before.written as i64) };
    let there = match phone_version(&node, root.device, rel).await {
        Ok(there) => there,
        Err(e) => return not_sent(root, &e),
    };
    if there.is_none()
        && let Err(e) = note_lost_folders(root, &node, rel).await
    {
        return not_sent(root, &e);
    }
    let over = match sending(base, ours, there) {
        Sending::Over(versions) => versions,
        Sending::KeepBoth(now) => return keep_both(root, &node, rel, full_path, before, now).await,
        Sending::Compare(now) => {
            let compared = node.storage_same_content(root.device, rel, full_path).await;
            if file_stamp(full_path) != Some(before) {
                return Sent::Changed;
            }
            return match compared {
                // Sent by an earlier version, say, that couldn't mark it.
                Ok(Some(same)) => {
                    lock(&root.uncompared).remove(rel);
                    let version = PhoneVersion { size: same.size, modified: same.modified.max(0) };
                    on_phone_now(root, rel, full_path, before, Some(version))
                }
                Ok(None) => keep_both(root, &node, rel, full_path, before, now).await,
                Err(nectarlink_core::Error::NotFound) => Sent::Changed,
                // Once more later. If it can't be told then either, it counts as another file.
                Err(e) if lock(&root.uncompared).insert(rel.to_owned()) => not_sent(root, &e),
                Err(_) => keep_both(root, &node, rel, full_path, before, now).await,
            };
        }
    };
    // The phone looks again when it has it all. One from before 0.1.8 doesn't.
    let over: Vec<nectarlink_core::StorageVersion> = over.into_iter().map(Into::into).collect();
    told("sending", rel);
    let result = node.storage_write_over(root.device, rel, full_path, over).await;
    told("sent", rel);
    let done = match result {
        Ok(done) => done,
        // Saved again while it was read: that's what went wrong.
        Err(_) if file_stamp(full_path).is_some_and(|now| now != before) => return Sent::Changed,
        Err(e) => return not_sent(root, &e),
    };
    let version = if done.actual {
        Some(PhoneVersion { size: done.size, modified: done.modified.max(0) })
    } else {
        // An older phone answers with the date it was asked for. Another size
        // is a version somebody put there since.
        phone_version(&node, root.device, rel).await.ok().flatten().filter(|now| now.size == done.size)
    };
    drop(slot);
    on_phone_now(root, rel, full_path, before, version)
}

/// The phone has the file at `full_path` as it was `before`, and gives it as
/// `version`: marks it so, unless it was saved again since.
#[cfg(windows)]
fn on_phone_now(
    root: &ActiveRoot,
    rel: &str,
    full_path: &Path,
    before: FileStamp,
    version: Option<PhoneVersion>,
) -> Sent {
    // The next one may take a moment to begin.
    moving::FOLDER.moved();
    // Before it's marked: a program may put a new file in its place right after.
    match version {
        Some(version) => lock(&root.known).note(rel, version),
        None => lock(&root.known).forget(rel),
    }
    let marked = mark_sent(full_path, before, version);
    // What's sent next is made from what the phone has now.
    if marked != Marked::Yes
        && let Some(version) = version
    {
        set_version(full_path, version);
    }
    match marked {
        Marked::Yes => {
            lock(&root.unmarked).remove(rel);
            Sent::Done
        }
        Marked::ChangedSince => Sent::Changed,
        Marked::InUse | Marked::No => {
            tracing::debug!(?marked, "a file sent to the phone couldn't be marked as in sync");
            // As it is after noting the version, which moved the journal on.
            let stamp = file_stamp(full_path).filter(|now| now.same_content(before)).unwrap_or(before);
            lock(&root.unmarked).insert(rel.to_owned(), stamp);
            // Windows doesn't say when the program closes it: it's looked at again in a while.
            if marked == Marked::InUse { Sent::Busy } else { Sent::Done }
        }
    }
}

/// A file changed here and on the phone: sends this one beside the phone's
/// under a name of its own, then shows the phone's version (`now`) in its
/// place here.
#[cfg(windows)]
async fn keep_both(
    root: &Arc<ActiveRoot>,
    node: &nectarlink_core::Node,
    rel: &str,
    full_path: &Path,
    before: FileStamp,
    now: PhoneVersion,
) -> Sent {
    // Still open in a program: its place here can't be taken yet.
    if in_use(full_path) {
        return Sent::Busy;
    }
    let copy = match send_beside(node, root.device, rel, full_path, before.size).await {
        Ok(copy) => copy,
        Err(e) => return not_sent(root, &e),
    };
    moving::FOLDER.moved();
    lock(&root.uncompared).remove(rel);
    // A placeholder shows the phone's version from now on. A plain file makes
    // way for one, which the reading below adds.
    let shown = show_version(full_path, now, Some(before)).is_ok();
    if shown {
        lock(&root.known).note(rel, now);
    } else {
        // Whatever Windows makes of it, the phone's file stays.
        note_own_delete(root, rel);
    }
    if !shown && remove_sent(full_path, before) {
        lock(&root.known).forget(rel);
    } else if !shown {
        // Not sent once more until it changes: the phone has both.
        tracing::warn!(
            "a file changed on both sides was sent beside the phone's, but couldn't take the phone's version here"
        );
        lock(&root.unmarked).insert(rel.to_owned(), before);
    }
    tell_both(root.device, rel, &copy);
    core_host::spawn(reread_changed(root.clone(), parent_of(rel).to_owned()));
    Sent::Done
}

/// Removes the plain file at `path`, which the phone has under another name, if
/// it's still as it was `before` it was sent and nothing has it open. Never a
/// placeholder: removing one here removes the phone's file.
#[cfg(windows)]
fn remove_sent(path: &Path, before: FileStamp) -> bool {
    if placeholder_state(path)
        .is_none_or(|state| state == CF_PLACEHOLDER_STATE_INVALID || is_placeholder(state))
    {
        return false;
    }
    // Held by nobody else until it's gone, so no save can slip in.
    let Some(handle) = open_file(path, DELETE.0 | FILE_READ_ATTRIBUTES.0, FILE_SHARE_NONE) else {
        return false;
    };
    let removed = stamp_of(handle) == Some(before) && {
        let info = FILE_DISPOSITION_INFO { DeleteFile: 1 };
        // SAFETY: handle is open with delete access; info is valid for the call.
        unsafe {
            SetFileInformationByHandle(
                handle,
                FileDispositionInfo,
                std::ptr::from_ref(&info).cast(),
                std::mem::size_of_val(&info) as u32,
            )
        }
        .is_ok()
    };
    // SAFETY: handle came from CreateFileW.
    let _ = unsafe { CloseHandle(handle) };
    removed
}

/// Whether another program has the file open.
#[cfg(windows)]
fn in_use(path: &Path) -> bool {
    let Some(handle) = open_alone(path) else { return true };
    // SAFETY: handle came from CreateFileW.
    let _ = unsafe { CloseHandle(handle) };
    false
}

/// What a failed send means for the next try.
#[cfg(windows)]
fn not_sent(root: &ActiveRoot, error: &nectarlink_core::Error) -> Sent {
    match error {
        // Reading it here failed, like while another program writes it.
        nectarlink_core::Error::Io(e) => {
            tracing::debug!(error = %e, "can't read a file for the phone yet");
            Sent::Busy
        }
        nectarlink_core::Error::Unsupported => {
            explain_refusal(root.device, true, true);
            Sent::Refused
        }
        nectarlink_core::Error::Offline => Sent::Waiting,
        e => {
            tracing::warn!(device = %root.device.short(), error = %e, "couldn't send a file to the phone; trying again later");
            Sent::Waiting
        }
    }
}

/// What tells one version of a file here from the next: its size, when it
/// was written, and its place in the drive's change journal (0 without one).
#[cfg(windows)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct FileStamp {
    size: u64,
    written: u64,
    usn: i64,
}

#[cfg(windows)]
impl FileStamp {
    fn same_content(self, other: FileStamp) -> bool {
        self.size == other.size && self.written == other.written
    }
}

#[cfg(windows)]
fn file_stamp(path: &Path) -> Option<FileStamp> {
    let handle = open_shared(path)?;
    let stamp = stamp_of(handle);
    // SAFETY: handle came from CreateFileW.
    let _ = unsafe { CloseHandle(handle) };
    stamp
}

/// The stamp of an open file. The journal is read first: a write after that
/// moves it on, whatever the rest says.
#[cfg(windows)]
fn stamp_of(handle: HANDLE) -> Option<FileStamp> {
    let usn = file_usn(handle);
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: handle is open and info is valid for the call.
    unsafe { GetFileInformationByHandle(handle, &mut info) }.ok()?;
    let join = |high: u32, low: u32| (u64::from(high) << 32) | u64::from(low);
    Some(FileStamp {
        size: join(info.nFileSizeHigh, info.nFileSizeLow),
        written: join(info.ftLastWriteTime.dwHighDateTime, info.ftLastWriteTime.dwLowDateTime),
        usn,
    })
}

/// The file's last entry in the drive's change journal, or 0 when it has none.
#[cfg(windows)]
fn file_usn(handle: HANDLE) -> i64 {
    const FSCTL_READ_FILE_USN_DATA: u32 = 0x0009_00eb;
    // A USN_RECORD_V2 and the longest name after it. u64s, as it must be aligned.
    let mut record = [0u64; 128];
    let mut returned = 0u32;
    // SAFETY: handle is open; record and returned are valid for the call.
    let read = unsafe {
        windows::Win32::System::IO::DeviceIoControl(
            handle,
            FSCTL_READ_FILE_USN_DATA,
            None,
            0,
            Some(record.as_mut_ptr().cast()),
            std::mem::size_of_val(&record) as u32,
            Some(&mut returned),
            None,
        )
    };
    // RecordLength u32, MajorVersion u16, MinorVersion u16, two u64 file IDs, Usn i64.
    let version = (record[0] >> 32) as u16;
    if read.is_ok() && returned >= 32 && version == 2 { record[3] as i64 } else { 0 }
}

/// What marking a sent file came to.
#[cfg(windows)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Marked {
    Yes,
    /// It was saved again since `before`: the phone has the older version.
    ChangedSince,
    /// A program has it open to write to it.
    InUse,
    /// Windows wouldn't.
    No,
}

/// Marks a file as the phone's copy, only if it's still as it was `before`
/// it was sent. A file saved again meanwhile stays "changed here", so it's
/// sent again and nothing takes it for a copy of the phone's.
#[cfg(windows)]
fn mark_sent(path: &Path, before: FileStamp, version: Option<PhoneVersion>) -> Marked {
    let placeholder = placeholder_state(path).is_some_and(is_placeholder);
    let opened = if placeholder { open_unwritten(path) } else { open_placeholder(path, false).ok() };
    let Some(handle) = opened else {
        return match file_stamp(path) {
            Some(now) if now != before => Marked::ChangedSince,
            _ if placeholder => Marked::InUse,
            _ => Marked::No,
        };
    };
    let marked = mark_open_file_sent(handle, placeholder, before, version);
    // SAFETY: handle came from CreateFileW.
    let _ = unsafe { CloseHandle(handle) };
    marked
}

/// Opens a placeholder to mark it as sent, only while no program has it open to write to it. None
/// can until this is closed, which is a moment later.
///
/// Every write is in the drive's journal once the program that wrote has closed the file. So a file
/// opened like this and at the same place in the journal as before it was sent has no change that
/// didn't go out, and gets none before it's marked. Only a write through a memory map can get into
/// the journal a few seconds later.
#[cfg(windows)]
fn open_unwritten(path: &Path) -> Option<HANDLE> {
    let access = FILE_READ_DATA.0 | FILE_WRITE_ATTRIBUTES.0 | WRITE_DAC.0;
    open_file(path, access, FILE_SHARE_READ | FILE_SHARE_DELETE)
}

/// `placeholder`: whether it's one already, and then opened with [`open_unwritten`].
#[cfg(windows)]
fn mark_open_file_sent(
    handle: HANDLE,
    placeholder: bool,
    before: FileStamp,
    version: Option<PhoneVersion>,
) -> Marked {
    match stamp_of(handle) {
        None => return Marked::No,
        Some(now) if now != before => return Marked::ChangedSince,
        Some(_) => {}
    }
    // Windows does the rest only while the file is at this place in the
    // journal, so a save that lands in between counts as one.
    let mut usn = before.usn;
    let identity = identity_with_size(version, before.size);
    if !placeholder {
        // SAFETY: handle is open with write access; identity and usn are valid for the call.
        let converted = unsafe {
            CfConvertToPlaceholder(
                handle,
                Some(identity.as_ptr().cast()),
                identity.len() as u32,
                CF_CONVERT_FLAG_NONE,
                Some(&mut usn),
                None,
            )
        };
        if converted.is_err() {
            return Marked::No;
        }
        // Converting moved the journal on: what it was before is checked again.
        if !stamp_of(handle).is_some_and(|now| now.same_content(before)) {
            return Marked::ChangedSince;
        }
    }
    // SAFETY: handle is open with write access; identity and usn are valid for the call.
    let set = unsafe {
        CfUpdatePlaceholder(
            handle,
            None,
            Some(identity.as_ptr().cast()),
            identity.len() as u32,
            None,
            CF_UPDATE_FLAG_MARK_IN_SYNC,
            // For a file that was a placeholder before, Windows seems to refuse any number, and one
            // edited in place went to the phone again every two seconds. Nobody can write to it
            // now ([`open_unwritten`]), and it was at this place just before.
            (!placeholder).then_some(std::ptr::from_mut(&mut usn)),
            None,
        )
    };
    match set {
        Ok(()) => Marked::Yes,
        Err(error) if placeholder => {
            tracing::debug!(%error, "Windows wouldn't mark a sent file as in sync");
            Marked::No
        }
        Err(_) if stamp_of(handle).is_some_and(|now| now.same_content(before) && now.usn == usn) => {
            Marked::No
        }
        Err(_) => Marked::ChangedSince,
    }
}

/// Whether something has `path` open for writing, like a copy that isn't done.
#[cfg(windows)]
fn being_written(path: &Path) -> bool {
    use std::os::windows::fs::OpenOptionsExt;
    std::fs::OpenOptions::new().read(true).share_mode(FILE_SHARE_READ.0).open(path).is_err()
}

/// Marks a folder as the phone's, or with `file` a file that was the phone's copy like that.
#[cfg(windows)]
fn mark_path_in_sync(full_path: &Path, file: Option<FileStamp>) {
    let is_dir = file.is_none();
    let wide = wide_path(full_path);
    let flags = if is_dir { FILE_FLAG_BACKUP_SEMANTICS } else { Default::default() };
    // SAFETY: wide is a valid null-terminated path.
    let handle = unsafe {
        CreateFileW(
            PCWSTR(wide.as_ptr()),
            GENERIC_READ.0 | GENERIC_WRITE.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            flags,
            None,
        )
    };
    let Ok(handle): Result<HANDLE, _> = handle else { return };
    if handle == INVALID_HANDLE_VALUE {
        return;
    }
    let identity = file.map_or_else(|| identity_of(None), |stamp| identity_with_size(None, stamp.size));
    // SAFETY: handle is open with read/write access; identity is valid for the call.
    let converted = unsafe {
        CfConvertToPlaceholder(
            handle,
            Some(identity.as_ptr().cast()),
            identity.len() as u32,
            CF_CONVERT_FLAG_MARK_IN_SYNC,
            None,
            None,
        )
    };
    if converted.is_err() {
        // Already a placeholder: mark it in sync.
        // SAFETY: handle is valid.
        let _ = unsafe { CfSetInSyncState(handle, CF_IN_SYNC_STATE_IN_SYNC, CF_SET_IN_SYNC_FLAG_NONE, None) };
    }
    // SAFETY: handle was opened with CreateFileW above.
    let _ = unsafe { CloseHandle(handle) };
}
