// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Deleting on the phone what was deleted in its folder here, or moved out of it, and
//! nothing else.
//!
//! The phone can have more than its folder shows here: names Windows can't store, and what
//! came or changed since the folder was read. So a file goes only while it's the version
//! that was shown, and a folder only once nothing is left in it.

#![cfg_attr(not(windows), allow(dead_code))]

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use nectarlink_core::{DeviceId, Error, Node, StorageEntry};
use tokio::sync::{Notify, Semaphore, SemaphorePermit};

use super::{
    Known, PhoneVersion, find_named, in_trash, is_trash_name, numbered, parent_of, phone_version, shows_here,
};

/// What the phone is asked at once to delete here: it turns away what's more than eight
/// requests about its folders, and up to four of those are folders being read.
const AT_ONCE: usize = 3;

/// How long after the last file a program may go on deleting in a folder.
const STILL_DELETING: Duration = Duration::from_secs(1);

/// Windows may report the last file in a folder after the folder itself.
const LATE_REPORT: Duration = Duration::from_secs(1);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// What's gone here and still has to go on the phone. A folder goes after what was in it.
#[derive(Debug)]
pub(super) struct Deletes {
    /// By place ([`Known::key`]), with how many times.
    under_way: Mutex<BTreeMap<String, usize>>,
    one_ended: Notify,
    slots: Semaphore,
    /// What Windows said lately is about to be deleted here, and when.
    announced: Mutex<HashMap<String, Instant>>,
}

impl Default for Deletes {
    fn default() -> Self {
        Self {
            under_way: Mutex::default(),
            one_ended: Notify::new(),
            slots: Semaphore::new(AT_ONCE),
            announced: Mutex::default(),
        }
    }
}

impl Deletes {
    /// Notes that `rel` is to go on the phone, for as long as the answer lives.
    pub(super) fn begin(self: &Arc<Self>, rel: &str) -> Deleting {
        let key = Known::key(rel);
        *lock(&self.under_way).entry(key.clone()).or_default() += 1;
        Deleting { all: Arc::clone(self), key }
    }

    /// Notes that `rel` is about to be deleted here.
    pub(super) fn announce(&self, rel: &str) {
        let mut announced = lock(&self.announced);
        announced.retain(|_, at| at.elapsed() < STILL_DELETING);
        announced.insert(Known::key(rel), Instant::now());
    }

    /// Whether something directly in `folder`, or a folder it's in, is being deleted. What's
    /// shown anew there meanwhile would be deleted along, unseen.
    pub(super) fn disturbs(&self, folder: &str) -> bool {
        let folder = Known::key(folder);
        let there = |key: &str| {
            parent_of(key) == folder
                || folder.strip_prefix(key).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        };
        lock(&self.under_way).keys().any(|key| there(key))
            || lock(&self.announced).iter().any(|(key, at)| at.elapsed() < STILL_DELETING && there(key))
    }

    /// Waits for a turn to ask the phone something. Never held while waiting for others.
    async fn slot(&self) -> Option<SemaphorePermit<'_>> {
        // Never closed, so there's always one to wait for.
        self.slots.acquire().await.ok()
    }

    /// Whether `rel`, or a folder it's in, is still to go.
    pub(super) fn covers(&self, rel: &str) -> bool {
        let key = Known::key(rel);
        let under_way = lock(&self.under_way);
        under_way.contains_key(&key)
            || key.match_indices('/').any(|(at, _)| under_way.contains_key(&key[..at]))
    }

    #[cfg(all(test, windows))]
    pub(super) fn is_empty(&self) -> bool {
        lock(&self.under_way).is_empty()
    }

    fn any_in(&self, rel: &str) -> bool {
        let inside = format!("{}/", Known::key(rel));
        let under_way = lock(&self.under_way);
        under_way.range(inside.clone()..).next().is_some_and(|(key, _)| key.starts_with(&inside))
    }

    /// Waits until nothing in the folder `rel` is still to go.
    pub(super) async fn none_in(&self, rel: &str) {
        loop {
            // Created before looking, so one that ends in between isn't missed.
            let ended = self.one_ended.notified();
            if !self.any_in(rel) {
                return;
            }
            ended.await;
        }
    }

    /// Waits until neither `rel` nor a folder it's in is still to go.
    pub(super) async fn none_over(&self, rel: &str) {
        loop {
            let ended = self.one_ended.notified();
            if !self.covers(rel) {
                return;
            }
            ended.await;
        }
    }
}

/// Something on its way to be deleted on the phone ([`Deletes::begin`]).
#[derive(Debug)]
pub(super) struct Deleting {
    all: Arc<Deletes>,
    key: String,
}

impl Drop for Deleting {
    fn drop(&mut self) {
        {
            let mut under_way = lock(&self.all.under_way);
            if let Some(times) = under_way.get_mut(&self.key) {
                *times -= 1;
                if *times == 0 {
                    under_way.remove(&self.key);
                }
            }
        }
        self.all.one_ended.notify_waiters();
    }
}

/// A file or folder as it's shown here, by its place on the phone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Item {
    pub(super) rel: String,
    pub(super) kind: Kind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    /// With the phone's version it shows or was made from, if that's known.
    File(Option<PhoneVersion>),
    /// `listed`: what's in it is shown. One never opened hasn't been read.
    Folder { listed: bool },
}

/// Does `work` with each of `items`, a few at a time, until it says to stop. Whether it
/// got through them all.
async fn each<T, F: Future<Output = bool>>(items: Vec<T>, work: impl Fn(T) -> F) -> bool {
    let left = Mutex::new(items);
    let stopped = AtomicBool::new(false);
    let worker = || async {
        loop {
            let next = lock(&left).pop();
            let Some(item) = next else { break };
            if !work(item).await {
                stopped.store(true, Ordering::Relaxed);
                lock(&left).clear();
            }
        }
    };
    tokio::join!(worker(), worker(), worker());
    !stopped.load(Ordering::Relaxed)
}

/// Whether the next request would only wait as long.
fn is_away(error: &Error) -> bool {
    matches!(error, Error::Offline | Error::Timeout)
}

/// Deletes the file `rel` on the phone if it's the version `shown` here. Whether it's gone,
/// or in the phone's trash, where it stays: up to 0.1.7 File Explorer showed what's in there,
/// and the phone would delete it for good.
async fn delete_file(
    node: &Node,
    device: DeviceId,
    deletes: &Deletes,
    rel: &str,
    shown: Option<PhoneVersion>,
) -> Result<bool, Error> {
    if is_trash_name(rel.rsplit('/').next().unwrap_or(rel)) {
        return Ok(true);
    }
    let _slot = deletes.slot().await;
    match phone_version(node, device, rel).await? {
        None => Ok(true),
        Some(there) if shown == Some(there) => match node.storage_delete(device, rel, true).await {
            Ok(()) => {
                super::super::moving::FOLDER.moved();
                Ok(true)
            }
            Err(Error::NotFound) => Ok(true),
            Err(e) => Err(e),
        },
        Some(_) => Ok(false),
    }
}

/// Deletes the folder `rel` on the phone if nothing is in it, also nothing the phone leaves
/// out of its listing. Whether it's gone. For Linux and the Mac, where each delete is
/// answered by itself.
#[cfg_attr(windows, allow(dead_code))]
pub(crate) async fn remove_folder(node: &Node, device: DeviceId, rel: &str) -> Result<bool, Error> {
    remove_folder_among(node, device, &Deletes::default(), rel).await
}

/// [`remove_folder`] among other `deletes`.
///
/// Photos, videos and songs that were in the folder are in the phone's trash, which keeps
/// them in the same folder under another name ([`in_trash`]). They move to the folder above
/// it: Android goes by the name, so they stay in the trash and can still be restored.
async fn remove_folder_among(
    node: &Node,
    device: DeviceId,
    deletes: &Deletes,
    rel: &str,
) -> Result<bool, Error> {
    // Listed again after that: something may have come meanwhile. And a phone from before
    // 0.1.8 doesn't look, and deletes the folder with what's in it.
    for _ in 0..3 {
        let listed = {
            let _slot = deletes.slot().await;
            match node.storage_list_folder(device, rel).await {
                Ok(listed) => listed,
                Err(Error::NotFound) => return Ok(true),
                Err(e) => return Err(e),
            }
        };
        if !listed.complete || !listed.entries.iter().all(in_trash) {
            return Ok(false);
        }
        if listed.entries.is_empty() {
            let _slot = deletes.slot().await;
            return match node.storage_remove_empty_folder(device, rel).await {
                Ok(()) | Err(Error::NotFound) => Ok(true),
                // What's in it isn't listed, or came just now.
                Err(Error::Protocol(_)) => Ok(false),
                Err(e) => Err(e),
            };
        }
        let failed = Mutex::new(None);
        let failure = &failed;
        let moved = each(listed.entries, |entry| async move {
            match move_up(node, device, deletes, rel, &entry.name).await {
                Ok(moved) => moved,
                Err(e) => {
                    *lock(failure) = Some(e);
                    false
                }
            }
        });
        let moved = moved.await;
        if let Some(e) = lock(&failed).take() {
            return Err(e);
        }
        if !moved {
            return Ok(false);
        }
    }
    Ok(false)
}

/// Moves the file `name` in the phone's folder `rel` to the folder above. Whether it's
/// there.
async fn move_up(
    node: &Node,
    device: DeviceId,
    deletes: &Deletes,
    rel: &str,
    name: &str,
) -> Result<bool, Error> {
    const MOST_OF_A_NAME: u32 = 20;
    let from = format!("{rel}/{name}");
    let above = match parent_of(rel) {
        "" => name.to_owned(),
        parent => format!("{parent}/{name}"),
    };
    for number in 1..=MOST_OF_A_NAME {
        let to = if number == 1 { above.clone() } else { numbered(&above, number) };
        let _slot = deletes.slot().await;
        match node.storage_rename(device, from.as_str(), to, false).await {
            Ok(()) | Err(Error::NotFound) => return Ok(true),
            // One of that name went to the trash in the same second, from another folder.
            Err(Error::Protocol(_)) => {}
            Err(e) => return Err(e),
        }
    }
    Ok(false)
}

/// Deletes `rel` on the phone after it was deleted here. `shown`: the version a file had
/// here, or `None` for a folder. Whether it's gone; if not, the phone has something there
/// that wasn't shown.
pub(super) async fn delete_deleted(
    node: &Node,
    device: DeviceId,
    deletes: &Deletes,
    rel: &str,
    shown: Option<PhoneVersion>,
) -> Result<bool, Error> {
    if shown.is_some() {
        return delete_file(node, device, deletes, rel, shown).await;
    }
    if phone_version(node, device, rel).await?.is_some() {
        return Ok(false);
    }
    deletes.none_in(rel).await;
    if remove_folder_among(node, device, deletes, rel).await? {
        return Ok(true);
    }
    tokio::time::sleep(LATE_REPORT).await;
    deletes.none_in(rel).await;
    remove_folder_among(node, device, deletes, rel).await
}

/// Whether everything the phone has at `items`, an item here with all that's in it (each
/// folder before what it holds), is shown here, in the version the phone has now.
pub(super) async fn phone_has_only(
    node: &Node,
    device: DeviceId,
    deletes: &Deletes,
    items: &[Item],
) -> Result<bool, Error> {
    if let Some(Item { rel, kind: Kind::File(shown) }) = items.first() {
        return Ok(phone_version(node, device, rel).await?.is_none_or(|there| *shown == Some(there)));
    }
    if items.iter().any(|item| item.kind == Kind::Folder { listed: false }) {
        return Ok(false);
    }
    let mut inside: HashMap<&str, Vec<&Item>> = HashMap::new();
    for item in items.iter().skip(1) {
        inside.entry(parent_of(&item.rel)).or_default().push(item);
    }
    let folders: Vec<&str> = items
        .iter()
        .filter(|item| matches!(item.kind, Kind::Folder { .. }))
        .map(|item| item.rel.as_str())
        .collect();
    let failed = Mutex::new(None);
    let (failure, inside) = (&failed, &inside);
    let only = each(folders, |rel| async move {
        let _slot = deletes.slot().await;
        match node.storage_list_folder(device, rel).await {
            Ok(there) => {
                let here = inside.get(rel).map_or(&[][..], Vec::as_slice);
                there.complete && all_shown(&there.entries, here)
            }
            Err(Error::NotFound) => true,
            Err(e) => {
                *lock(failure) = Some(e);
                false
            }
        }
    });
    let only = only.await;
    match lock(&failed).take() {
        Some(e) => Err(e),
        None => Ok(only),
    }
}

/// Whether each of a phone folder's `entries` is one of the items `here`, as it is there now.
fn all_shown(entries: &[StorageEntry], here: &[&Item]) -> bool {
    let mut shown: HashSet<&str> = HashSet::new();
    for item in here {
        let name = item.rel.rsplit('/').next().unwrap_or(&item.rel);
        // Not on the phone: only here, so there's nothing to lose there.
        let Some(entry) = find_named(entries, name) else { continue };
        let same = match item.kind {
            Kind::File(version) => !entry.is_dir && version == Some(PhoneVersion::listed(entry)),
            Kind::Folder { .. } => entry.is_dir,
        };
        if !same {
            return false;
        }
        shown.insert(entry.name.as_str());
    }
    // What's in the phone's trash isn't shown and stays there (`remove_folder_among`).
    entries.iter().all(|entry| shown.contains(entry.name.as_str()) || in_trash(entry))
}

/// Deletes on the phone what left its folder here: `items`, each folder before what it
/// holds. What changed there since, and what wasn't shown, stays with the folders it's in.
pub(super) async fn delete_left(node: &Node, device: DeviceId, deletes: &Deletes, items: Vec<Item>) {
    let (mut files, mut folders) = (Vec::new(), Vec::new());
    for Item { rel, kind } in items {
        match kind {
            Kind::File(shown) => files.push((rel, shown)),
            Kind::Folder { listed: true } => folders.push(rel),
            Kind::Folder { listed: false } => {
                read_unopened(node, device, deletes, rel, &mut files, &mut folders).await;
            }
        }
    }
    let all = each(files, |(rel, shown)| async move {
        match delete_file(node, device, deletes, &rel, shown).await {
            Ok(true) => {}
            Ok(false) => tracing::info!("the phone keeps a file that changed since it was shown here"),
            Err(e) => {
                tracing::warn!(error = %e, "the phone couldn't delete a file that left its folder");
                return !is_away(&e);
            }
        }
        true
    });
    if !all.await {
        return;
    }
    for rel in folders.iter().rev() {
        match remove_folder_among(node, device, deletes, rel).await {
            Ok(true) => {}
            Ok(false) => tracing::info!("the phone keeps a folder with something that wasn't shown here"),
            Err(e) => {
                tracing::warn!(error = %e, "the phone couldn't delete a folder that left its folder");
                if is_away(&e) {
                    return;
                }
            }
        }
    }
}

/// Adds what's in a deleted folder nobody opened here: what opening it would have shown, no
/// more.
async fn read_unopened(
    node: &Node,
    device: DeviceId,
    deletes: &Deletes,
    rel: String,
    files: &mut Vec<(String, Option<PhoneVersion>)>,
    folders: &mut Vec<String>,
) {
    let mut unread = vec![rel];
    while let Some(folder) = unread.pop() {
        let slot = deletes.slot().await;
        let listed = node.storage_list(device, folder.as_str()).await;
        drop(slot);
        let entries = match listed {
            Ok(entries) => entries,
            Err(e) => {
                tracing::debug!(error = %e, "can't read a folder that was deleted here");
                continue;
            }
        };
        for entry in entries.iter().filter(|entry| shows_here(entry)) {
            let rel = format!("{folder}/{}", entry.name);
            if entry.is_dir {
                unread.push(rel);
            } else {
                files.push((rel, Some(PhoneVersion::listed(entry))));
            }
        }
        folders.push(folder);
    }
}

#[cfg(test)]
mod tests;
