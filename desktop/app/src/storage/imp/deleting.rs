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
    sync::{Arc, Mutex, MutexGuard},
    time::Duration,
};

use nectarlink_core::{DeviceId, Error, Node, StorageEntry};
use tokio::sync::{Notify, Semaphore};

use super::{Known, PhoneVersion, find_named, parent_of, phone_version, windows_can_store};

/// Files deleted on the phone at once: thousands deleted here mustn't take all its
/// request slots.
const AT_ONCE: usize = 4;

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
}

impl Default for Deletes {
    fn default() -> Self {
        Self { under_way: Mutex::default(), one_ended: Notify::new(), slots: Semaphore::new(AT_ONCE) }
    }
}

impl Deletes {
    /// Notes that `rel` is to go on the phone, for as long as the answer lives.
    pub(super) fn begin(self: &Arc<Self>, rel: &str) -> Deleting {
        let key = Known::key(rel);
        *lock(&self.under_way).entry(key.clone()).or_default() += 1;
        Deleting { all: Arc::clone(self), key }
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

/// Deletes the file `rel` on the phone if it's the version `shown` here. Whether it's gone.
async fn delete_file(
    node: &Node,
    device: DeviceId,
    rel: &str,
    shown: Option<PhoneVersion>,
) -> Result<bool, Error> {
    match phone_version(node, device, rel).await? {
        None => Ok(true),
        Some(there) if shown == Some(there) => match node.storage_delete(device, rel, true).await {
            Ok(()) | Err(Error::NotFound) => Ok(true),
            Err(e) => Err(e),
        },
        Some(_) => Ok(false),
    }
}

/// Deletes the folder `rel` on the phone if nothing is in it, also nothing the phone leaves
/// out of its listing. Whether it's gone.
pub(crate) async fn remove_folder(node: &Node, device: DeviceId, rel: &str) -> Result<bool, Error> {
    // A phone from before 0.1.8 doesn't look, and deletes the folder with what's in it.
    let listed = match node.storage_list_folder(device, rel).await {
        Ok(listed) => listed,
        Err(Error::NotFound) => return Ok(true),
        Err(e) => return Err(e),
    };
    if !listed.entries.is_empty() || !listed.complete {
        return Ok(false);
    }
    match node.storage_remove_empty_folder(device, rel).await {
        Ok(()) | Err(Error::NotFound) => Ok(true),
        // What's in it isn't listed, or came just now.
        Err(Error::Protocol(_)) => Ok(false),
        Err(e) => Err(e),
    }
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
    {
        // Never closed, so there's always a permit to wait for.
        let _slot = deletes.slots.acquire().await;
        if shown.is_some() {
            return delete_file(node, device, rel, shown).await;
        }
        if phone_version(node, device, rel).await?.is_some() {
            return Ok(false);
        }
    }
    // Without a slot: what's in the folder needs them.
    deletes.none_in(rel).await;
    if remove_folder(node, device, rel).await? {
        return Ok(true);
    }
    tokio::time::sleep(LATE_REPORT).await;
    deletes.none_in(rel).await;
    remove_folder(node, device, rel).await
}

/// Whether everything the phone has at `items`, an item here with all that's in it (each
/// folder before what it holds), is shown here, in the version the phone has now.
pub(super) async fn phone_has_only(node: &Node, device: DeviceId, items: &[Item]) -> Result<bool, Error> {
    if let Some(Item { rel, kind: Kind::File(shown) }) = items.first() {
        return Ok(phone_version(node, device, rel).await?.is_none_or(|there| *shown == Some(there)));
    }
    let mut inside: HashMap<&str, Vec<&Item>> = HashMap::new();
    for item in items.iter().skip(1) {
        inside.entry(parent_of(&item.rel)).or_default().push(item);
    }
    for item in items {
        let Kind::Folder { listed } = item.kind else { continue };
        if !listed {
            return Ok(false);
        }
        let there = match node.storage_list_folder(device, item.rel.as_str()).await {
            Ok(there) => there,
            Err(Error::NotFound) => continue,
            Err(e) => return Err(e),
        };
        let here = inside.get(item.rel.as_str()).map_or(&[][..], Vec::as_slice);
        if !there.complete || !all_shown(&there.entries, here) {
            return Ok(false);
        }
    }
    Ok(true)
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
    entries.iter().all(|entry| shown.contains(entry.name.as_str()))
}

/// Deletes on the phone what left its folder here: `items`, each folder before what it
/// holds. What changed there since, and what wasn't shown, stays with the folders it's in.
pub(super) async fn delete_left(node: &Node, device: DeviceId, items: Vec<Item>) {
    let (mut files, mut folders) = (Vec::new(), Vec::new());
    for Item { rel, kind } in items {
        match kind {
            Kind::File(shown) => files.push((rel, shown)),
            Kind::Folder { listed: true } => folders.push(rel),
            Kind::Folder { listed: false } => {
                read_unopened(node, device, rel, &mut files, &mut folders).await;
            }
        }
    }
    let files = Mutex::new(files);
    let stopped = Mutex::new(false);
    let work = || async {
        loop {
            let next = lock(&files).pop();
            let Some((rel, shown)) = next else { break };
            match delete_file(node, device, &rel, shown).await {
                Ok(true) => {}
                Ok(false) => tracing::info!("the phone keeps a file that changed since it was shown here"),
                Err(e) => {
                    tracing::warn!(error = %e, "the phone couldn't delete a file that left its folder");
                    // The rest would only wait as long, one after the other.
                    if matches!(e, Error::Offline | Error::Timeout) {
                        lock(&files).clear();
                        *lock(&stopped) = true;
                    }
                }
            }
        }
    };
    tokio::join!(work(), work(), work(), work());
    if *lock(&stopped) {
        return;
    }
    for rel in folders.iter().rev() {
        match remove_folder(node, device, rel).await {
            Ok(true) => {}
            Ok(false) => tracing::info!("the phone keeps a folder with something that wasn't shown here"),
            Err(e) => {
                tracing::warn!(error = %e, "the phone couldn't delete a folder that left its folder");
                if matches!(e, Error::Offline | Error::Timeout) {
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
    rel: String,
    files: &mut Vec<(String, Option<PhoneVersion>)>,
    folders: &mut Vec<String>,
) {
    let mut unread = vec![rel];
    while let Some(folder) = unread.pop() {
        let entries = match node.storage_list(device, folder.as_str()).await {
            Ok(entries) => entries,
            Err(e) => {
                tracing::debug!(error = %e, "can't read a folder that was deleted here");
                continue;
            }
        };
        for entry in entries.iter().filter(|entry| windows_can_store(&entry.name)) {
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
