// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Saving into a phone's folder without losing what the phone changed meanwhile.
//!
//! Each file saved here was made from some version of the phone's. While the phone still
//! has that one, or none, the save takes its place. When it has another, both are kept:
//! the PC's goes beside it under a name of its own. The folders on Linux and the Mac save
//! through [`save`], [`rename`] and [`delete`]. File Explorer has placeholders to look
//! after too, and shares [`phone_version`] and [`send_beside`].

#![cfg_attr(windows, allow(dead_code))]

use std::{
    collections::HashMap,
    path::Path,
    sync::{Mutex, MutexGuard},
};

use nectarlink_core::{DeviceId, Error, Node, StorageVersion, StorageWriteDone};

use super::{Known, MOST_COMPARED, PhoneVersion, Sending, sending};
use crate::{i18n::tr, platform};

/// How often a save looks again when the phone's file changes at that very moment.
const TRIES: usize = 3;

impl From<StorageVersion> for PhoneVersion {
    fn from(version: StorageVersion) -> Self {
        Self { size: version.size, modified: version.modified.max(0) }
    }
}

/// The version of the file `rel` the phone has now, or `None` when it has none.
pub(crate) async fn phone_version(
    node: &Node,
    device: DeviceId,
    rel: &str,
) -> Result<Option<PhoneVersion>, Error> {
    // Reading nothing of it tells its size and date, without listing its folder.
    match node.storage_read_stream(device, rel, 0, Some(0)).await {
        Ok((meta, _)) => Ok(Some(PhoneVersion { size: meta.size, modified: meta.modified.max(0) })),
        Err(Error::NotFound) => Ok(None),
        Err(e) => Err(e),
    }
}

/// `rel` with a number before its extension, for a name that's taken.
pub(super) fn numbered(rel: &str, number: u32) -> String {
    let name_at = rel.rfind('/').map_or(0, |slash| slash + 1);
    match rel[name_at..].rfind('.') {
        Some(dot) if dot > 0 => {
            let dot = name_at + dot;
            format!("{} {number}{}", &rel[..dot], &rel[dot..])
        }
        _ => format!("{rel} {number}"),
    }
}

/// The name for the PC's version of `rel` beside the phone's.
fn name_beside(rel: &str) -> String {
    let host = hostname::get().ok().and_then(|h| h.into_string().ok()).unwrap_or_else(|| "PC".into());
    crate::folder_sync::conflict_file_name(rel, &crate::folder_sync::current_date_yyyymmdd(), &host)
}

/// Sends the file `source`, `size` bytes, beside the phone's `rel` under a name of its
/// own, and gives its path there. One sent before, with the phone's answer lost on the
/// way, isn't sent twice.
pub(crate) async fn send_beside(
    node: &Node,
    device: DeviceId,
    rel: &str,
    source: &Path,
    size: u64,
) -> Result<String, Error> {
    let named = name_beside(rel);
    let mut copy = named.clone();
    for number in 2.. {
        let there = phone_version(node, device, &copy).await?;
        match there {
            None => match node.storage_write_over(device, copy.as_str(), source, Vec::new()).await {
                Ok(_) => break,
                // The phone got one of that name just now.
                Err(e) if e.is_another_version() => {}
                Err(e) => return Err(e),
            },
            Some(there) if there.size == size && there.size <= MOST_COMPARED => {
                let same = node.storage_same_content(device, copy.as_str(), source).await;
                if matches!(same, Ok(Some(_))) {
                    break;
                }
            }
            Some(_) => {}
        }
        copy = numbered(&named, number);
    }
    Ok(copy)
}

/// A PC's version of a file, kept beside the phone's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Beside {
    pub(crate) path: String,
    version: PhoneVersion,
}

/// What a file that's saved here was made from.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Origin {
    /// The phone's version, or `None` when there was no such file.
    pub(crate) base: Option<PhoneVersion>,
    /// Where an earlier save from the same version went, as the phone had changed the
    /// file: the next goes there too, not to one more name.
    pub(crate) copy: Option<Beside>,
}

/// Where a save went.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Saved {
    /// To its own place, where the phone has this version now.
    There(PhoneVersion),
    /// Beside the phone's version, which stays.
    Beside(Beside),
}

/// What this PC knows of the files in one phone's folder.
#[derive(Debug, Default)]
pub(crate) struct Versions {
    /// The version of each file that was last read or saved here.
    known: Known,
    /// The PC's version of a file, by the file's own place.
    beside: HashMap<String, Beside>,
    /// Files moved away here with a version from the phone nobody saw, and where from.
    /// Programs move a file aside while they save, and delete it after.
    aside: HashMap<String, String>,
}

impl Versions {
    /// A program was given the `version` of `rel`: what it saves there is made from it.
    pub(crate) fn seen(&mut self, rel: &str, version: PhoneVersion) {
        self.known.note(rel, version);
        self.beside.remove(&Known::key(rel));
    }

    /// What a program that writes all of `rel` anew made it from. `listed` is the version
    /// the folder showed, for a file nobody opened here: whoever replaces it saw that one.
    pub(crate) fn origin(&self, rel: &str, listed: Option<PhoneVersion>) -> Origin {
        let copy = self.beside.get(&Known::key(rel)).cloned();
        // With a copy beside it, the version listed now is the one it must not replace.
        let listed = listed.filter(|_| copy.is_none());
        Origin { base: self.known.get(rel).or(listed), copy }
    }

    /// `whole`: the file was written anew here, so the next one written anew takes the
    /// place of a copy beside the phone's. A change to a part of it doesn't.
    pub(crate) fn saved(&mut self, rel: &str, saved: &Saved, whole: bool) {
        match saved {
            Saved::There(version) => self.seen(rel, *version),
            Saved::Beside(copy) => {
                self.known.note(&copy.path, copy.version);
                if whole {
                    self.beside.insert(Known::key(rel), copy.clone());
                }
            }
        }
    }

    fn moved(&mut self, from: &str, to: &str) {
        self.known.forget(to);
        self.known.moved(from, to);
        for rel in [from, to] {
            self.beside.remove(&Known::key(rel));
            self.aside.remove(&Known::key(rel));
        }
    }

    fn gone(&mut self, rel: &str) {
        self.known.forget(rel);
        self.beside.remove(&Known::key(rel));
        self.aside.remove(&Known::key(rel));
    }
}

fn lock(versions: &Mutex<Versions>) -> MutexGuard<'_, Versions> {
    versions.lock().unwrap_or_else(|e| e.into_inner())
}

/// The version of `rel` after an upload the phone answered with `done`.
async fn version_after(node: &Node, device: DeviceId, rel: &str, done: StorageWriteDone) -> PhoneVersion {
    let answered = PhoneVersion { size: done.size, modified: done.modified.max(0) };
    if done.actual {
        return answered;
    }
    // An older phone answers with the date it was asked for, whatever the file has.
    let now = phone_version(node, device, rel).await.ok().flatten();
    now.filter(|now| now.size == done.size).unwrap_or(answered)
}

/// Saves the file `source` as `rel` on the phone, or beside it when the phone has another
/// version than the one it was made from.
pub(crate) async fn save(
    node: &Node,
    device: DeviceId,
    rel: &str,
    source: &Path,
    origin: &Origin,
) -> Result<Saved, Error> {
    let meta = tokio::fs::metadata(source).await?;
    let modified = meta.modified().ok().and_then(|at| at.duration_since(std::time::UNIX_EPOCH).ok());
    let ours = PhoneVersion {
        size: meta.len(),
        modified: modified.and_then(|since| i64::try_from(since.as_millis()).ok()).unwrap_or(0),
    };
    for _ in 0..TRIES {
        let over = match sending(origin.base, ours, phone_version(node, device, rel).await?) {
            Sending::Over(versions) => versions,
            Sending::KeepBoth(_) => break,
            Sending::Compare(_) => match node.storage_same_content(device, rel, source).await {
                Ok(Some(same)) => return Ok(Saved::There(same.into())),
                Ok(None) => break,
                Err(Error::NotFound) => continue,
                Err(e) => return Err(e),
            },
        };
        // The phone looks again when it has it all. One from before 0.1.8 doesn't.
        let over = over.into_iter().map(Into::into).collect();
        match node.storage_write_over(device, rel, source, over).await {
            Ok(done) => return Ok(Saved::There(version_after(node, device, rel, done).await)),
            Err(e) if e.is_another_version() => {}
            Err(e) => return Err(e),
        }
    }
    if let Some(copy) = still_there(node, device, origin.copy.as_ref()).await? {
        match node.storage_write_over(device, copy.path.as_str(), source, vec![copy.version.into()]).await {
            Ok(done) => {
                let version = version_after(node, device, &copy.path, done).await;
                return Ok(Saved::Beside(Beside { path: copy.path.clone(), version }));
            }
            Err(e) if e.is_another_version() => {}
            Err(e) => return Err(e),
        }
    }
    let path = send_beside(node, device, rel, source, ours.size).await?;
    let version = phone_version(node, device, &path).await.ok().flatten().unwrap_or(ours);
    Ok(Saved::Beside(Beside { path, version }))
}

/// `copy`, unless the phone changed or removed it.
async fn still_there<'a>(
    node: &Node,
    device: DeviceId,
    copy: Option<&'a Beside>,
) -> Result<Option<&'a Beside>, Error> {
    let Some(copy) = copy else { return Ok(None) };
    let there = phone_version(node, device, &copy.path).await?;
    Ok((there == Some(copy.version)).then_some(copy))
}

/// Where a file that can only be sent once, as it comes in, goes: its path on the phone,
/// the versions it may replace there, and whether that's beside `rel`.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) async fn place_for(
    node: &Node,
    device: DeviceId,
    rel: &str,
    origin: &Origin,
) -> Result<(String, Vec<StorageVersion>, bool), Error> {
    match phone_version(node, device, rel).await? {
        None => return Ok((rel.to_owned(), Vec::new(), false)),
        Some(there) if origin.base == Some(there) => return Ok((rel.to_owned(), vec![there.into()], false)),
        Some(_) => {}
    }
    match still_there(node, device, origin.copy.as_ref()).await? {
        Some(copy) => Ok((copy.path.clone(), vec![copy.version.into()], true)),
        None => Ok((free_beside(node, device, rel).await?, Vec::new(), true)),
    }
}

/// [`Saved`] for a file sent to a place from [`place_for`].
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) async fn placed(
    node: &Node,
    device: DeviceId,
    path: String,
    beside: bool,
    done: StorageWriteDone,
) -> Saved {
    let version = version_after(node, device, &path, done).await;
    if beside { Saved::Beside(Beside { path, version }) } else { Saved::There(version) }
}

/// A free name beside `rel`.
async fn free_beside(node: &Node, device: DeviceId, rel: &str) -> Result<String, Error> {
    let named = name_beside(rel);
    let mut copy = named.clone();
    for number in 2.. {
        if phone_version(node, device, &copy).await?.is_none() {
            break;
        }
        copy = numbered(&named, number);
    }
    Ok(copy)
}

/// Renames `from` to `to` on the phone and gives the path it has then: another than `to`
/// when a file there would be replaced that changed on the phone since it was read here.
/// Many programs save by writing a new file and renaming it over the old one.
pub(crate) async fn rename(
    node: &Node,
    device: DeviceId,
    versions: &Mutex<Versions>,
    from: &str,
    to: &str,
    replace: bool,
) -> Result<String, Error> {
    let (moving, over) = {
        let versions = lock(versions);
        (versions.known.get(from), versions.origin(to, None))
    };
    let mut target = to.to_owned();
    let mut replaces = replace;
    let other_file = Known::key(from) != Known::key(to);
    if replace
        && other_file
        && (over.base.is_some() || over.copy.is_some())
        && phone_version(node, device, to).await?.is_some_and(|there| over.base != Some(there))
    {
        (target, replaces) = match still_there(node, device, over.copy.as_ref()).await? {
            Some(copy) => (copy.path.clone(), true),
            None => (free_beside(node, device, to).await?, false),
        };
    }
    // Only for a file known here: a folder, or one nobody opened, has nothing to compare.
    let before = match moving {
        Some(_) => phone_version(node, device, from).await?,
        None => None,
    };
    node.storage_rename(device, from, target.as_str(), replaces).await?;
    // Some phones can't keep the date.
    let after = match moving {
        Some(_) => phone_version(node, device, &target).await.ok().flatten(),
        None => None,
    };
    let mut versions = lock(versions);
    versions.moved(from, &target);
    let unseen = before.is_some() && before != moving;
    if unseen {
        versions.aside.insert(Known::key(&target), from.to_owned());
    } else if let Some(after) = after.filter(|after| before.is_some_and(|before| before.size == after.size)) {
        versions.known.note(&target, after);
    }
    if target != to
        && let Some(version) = after.or(moving)
    {
        versions.beside.insert(Known::key(to), Beside { path: target.clone(), version });
    }
    Ok(target)
}

/// Deletes the file `rel` on the phone. One a program moved aside to save another in its
/// place, which had changed on the phone and nobody saw, is kept beside that one: its new
/// path is returned then.
pub(crate) async fn delete(
    node: &Node,
    device: DeviceId,
    versions: &Mutex<Versions>,
    rel: &str,
) -> Result<Option<String>, Error> {
    let from = lock(versions).aside.get(&Known::key(rel)).cloned();
    if let Some(from) = from
        && phone_version(node, device, &from).await?.is_some()
    {
        let kept = free_beside(node, device, &from).await?;
        node.storage_rename(device, rel, kept.as_str(), false).await?;
        lock(versions).gone(rel);
        return Ok(Some(kept));
    }
    node.storage_delete(device, rel, true).await?;
    lock(versions).gone(rel);
    Ok(None)
}

/// Says that `rel` changed on both devices, and that this PC's version is at `copy` now.
pub(crate) fn tell_both(device: DeviceId, rel: &str, copy: &str) {
    let copy = name_of(copy);
    tell(device, rel, tr!("Storage", "Both versions are kept. The one from this PC is now “%1”.", copy));
}

/// The same when it's the phone's version that has another name now.
pub(crate) fn tell_phones_kept(device: DeviceId, rel: &str) {
    let body = tr!(
        "FolderSync",
        "Files changed on both sides: %1. The other version is beside each, with “conflict” in its name.",
        1
    );
    tell(device, rel, body);
}

fn name_of(rel: &str) -> &str {
    rel.rsplit('/').next().unwrap_or(rel)
}

fn tell(device: DeviceId, rel: &str, body: String) {
    if crate::core_host::try_host().is_none() {
        return;
    }
    platform::toast::show(platform::toast::Toast {
        device: crate::transfers::TOAST_GROUP.into(),
        key: format!("storage-both-{device}-{rel}"),
        title: tr!("Storage", "%1 changed on both devices", name_of(rel)),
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

#[cfg(test)]
mod tests;
