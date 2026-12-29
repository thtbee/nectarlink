// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Saving into a phone's folder without losing what the phone changed meanwhile.
//!
//! Each file saved here was made from some version of the phone's. While the phone still
//! has that one, or none, the save takes its place. When it has another, both are kept:
//! the PC's goes beside it under a name of its own. The folders on Linux and the Mac save
//! through [`save`], [`rename`] and [`delete`]. File Explorer has placeholders to look
//! after too, and shares [`phone_version`] and [`send_beside`].
//!
//! A read doesn't tell what it's for: an editor taking the file in, a preview, or an
//! editor that only looks whether it changed. So [`Versions`] keeps what each program
//! ([`Program`]) read, and one that read two versions may hold either. A save whose
//! version can't be told goes beside the phone's: at worst that's a copy too many.

#![cfg_attr(windows, allow(dead_code))]

use std::{
    collections::{BTreeMap, HashMap},
    path::Path,
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, Instant},
};

use nectarlink_core::{DeviceId, Error, Node, StorageVersion, StorageWriteDone};

use super::{Known, MOST_COMPARED, PhoneVersion, Sending, keys_at_and_in, sending};
use crate::{i18n::tr, platform};

/// How often a save looks again when the phone's file changes at that very moment.
const TRIES: usize = 3;
/// Some editors read a file back right after they saved it, which isn't opening it anew.
const READS_BACK: Duration = Duration::from_secs(3);
/// With more programs than this noted for one file, those that ended are put together.
const MOST_READERS: usize = 16;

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
    /// Nowhere: the phone's file, of this version, holds the very same.
    Same(PhoneVersion),
    /// Beside the phone's version, which stays.
    Beside(Beside),
}

/// A program on this PC, for as long as it runs. Only Linux says which one asks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) struct Program {
    pid: u32,
    /// When it started: a later one can get the same number.
    started: u64,
}

impl Program {
    /// The program one of whose threads is `task`.
    #[cfg(target_os = "linux")]
    pub(crate) fn of(task: u32) -> Option<Self> {
        let status = std::fs::read(format!("/proc/{task}/status")).ok()?;
        let status = String::from_utf8_lossy(&status);
        let pid = status.lines().find_map(|line| line.strip_prefix("Tgid:"))?.trim().parse().ok()?;
        Some(Self { pid, started: Self::started(pid)? })
    }

    #[cfg(target_os = "linux")]
    fn started(pid: u32) -> Option<u64> {
        let stat = std::fs::read(format!("/proc/{pid}/stat")).ok()?;
        let stat = String::from_utf8_lossy(&stat);
        // The name before the last bracket can hold anything. The 22nd field, from the 3rd.
        stat.rsplit_once(')')?.1.split_whitespace().nth(19)?.parse().ok()
    }

    #[cfg(target_os = "linux")]
    fn runs(self) -> bool {
        Self::started(self.pid) == Some(self.started)
    }

    #[cfg(not(target_os = "linux"))]
    fn runs(self) -> bool {
        true
    }
}

/// Which version of a file a program was given.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Took {
    #[default]
    Nothing,
    One(PhoneVersion),
    /// More than one: what it has can be from any of them.
    Several,
}

impl Took {
    fn with(self, other: Took) -> Took {
        match (self, other) {
            (Took::Nothing, took) | (took, Took::Nothing) => took,
            (one, other) if one == other => one,
            _ => Took::Several,
        }
    }

    /// Whoever has the version `from` has `to` now.
    fn moved_on(&mut self, from: Option<PhoneVersion>, to: PhoneVersion) {
        if from.is_some_and(|from| *self == Took::One(from)) {
            *self = Took::One(to);
        }
    }
}

/// What one program has of a file.
#[derive(Debug, Clone)]
struct Reader {
    /// `None` stands for all that can't be told apart: every program on a Mac, and on
    /// Linux those that ended.
    who: Option<Program>,
    took: Took,
    /// Where its last save went, beside the phone's version, and when.
    copy: Option<(Beside, Instant)>,
}

#[derive(Debug, Default)]
struct File {
    readers: Vec<Reader>,
    /// The version that was last saved from here.
    ours: Option<PhoneVersion>,
}

impl File {
    fn known(&self, who: Option<Program>) -> bool {
        self.readers.iter().any(|reader| reader.who == who)
    }

    fn reader(&mut self, who: Option<Program>) -> &mut Reader {
        let at = self.readers.iter().position(|reader| reader.who == who).unwrap_or_else(|| {
            self.readers.push(Reader { who, took: Took::Nothing, copy: None });
            self.readers.len() - 1
        });
        &mut self.readers[at]
    }

    /// What a save by `who` is made from. One that wasn't seen reading the file may have
    /// what any other read.
    fn took(&self, who: Option<Program>) -> Took {
        let own = self.readers.iter().find(|reader| who.is_some() && reader.who == who);
        own.map_or_else(
            || self.readers.iter().fold(Took::Nothing, |all, reader| all.with(reader.took)),
            |own| own.took,
        )
    }

    /// Whose copy a save by `who` goes on in: those never seen reading share one.
    fn saves_as(&self, who: Option<Program>) -> Option<Program> {
        who.filter(|_| self.known(who))
    }

    fn copy(&self, who: Option<Program>) -> Option<&Beside> {
        let who = self.saves_as(who);
        let reader = self.readers.iter().find(|reader| reader.who == who)?;
        reader.copy.as_ref().map(|(copy, _)| copy)
    }

    fn set_copy(&mut self, who: Option<Program>, copy: Beside) {
        let who = self.saves_as(who);
        self.reader(who).copy = Some((copy, Instant::now()));
    }

    /// Puts the programs that ended together, once there are many.
    fn tidy(&mut self, runs: fn(Program) -> bool) {
        if self.readers.len() < MOST_READERS {
            return;
        }
        let (kept, ended): (Vec<Reader>, Vec<Reader>) =
            std::mem::take(&mut self.readers).into_iter().partition(|reader| reader.who.is_none_or(runs));
        self.readers = kept;
        for reader in ended {
            let rest = self.reader(None);
            rest.took = rest.took.with(reader.took);
        }
    }
}

/// What this PC knows of the files in one phone's folder.
#[derive(Debug)]
pub(crate) struct Versions {
    /// Which versions were read and saved here, by the file's place ([`Known::key`]).
    files: BTreeMap<String, File>,
    /// Files moved away here with a version from the phone nobody saw, and where from.
    /// Programs move a file aside while they save, and delete it after.
    aside: HashMap<String, String>,
    runs: fn(Program) -> bool,
}

impl Default for Versions {
    fn default() -> Self {
        Self { files: BTreeMap::new(), aside: HashMap::new(), runs: Program::runs }
    }
}

impl Versions {
    fn file(&mut self, rel: &str) -> &mut File {
        let file = self.files.entry(Known::key(rel)).or_default();
        file.tidy(self.runs);
        file
    }

    /// `who` was given the `version` of `rel`.
    pub(crate) fn seen(&mut self, who: Option<Program>, rel: &str, version: PhoneVersion) {
        let reader = self.file(rel).reader(who);
        let before = reader.took;
        reader.took = before.with(Took::One(version));
        // What it saves next can be the phone's version with a change, and the copy has
        // what it saved before: neither takes the place of the other.
        if before != Took::One(version)
            && reader.copy.as_ref().is_some_and(|(_, saved_at)| saved_at.elapsed() >= READS_BACK)
        {
            reader.copy = None;
        }
    }

    /// What `who` made a file from that it writes all of anew. `listed` is the version
    /// the folder showed, for a file nobody opened here: whoever replaces it saw that one.
    pub(crate) fn origin(&self, who: Option<Program>, rel: &str, listed: Option<PhoneVersion>) -> Origin {
        let Some(file) = self.files.get(&Known::key(rel)) else {
            return Origin { base: listed, copy: None };
        };
        let copy = file.copy(who).cloned();
        let base = match file.took(who) {
            Took::One(version) => Some(version),
            Took::Several => None,
            // With a copy beside it, the version listed now is the one it must not replace.
            Took::Nothing => listed.filter(|_| copy.is_none()),
        };
        Origin { base, copy }
    }

    /// Whether anyone read or saved `rel` here.
    fn is_known(&self, rel: &str) -> bool {
        self.files.get(&Known::key(rel)).is_some_and(|file| !file.readers.is_empty())
    }

    /// `who` saved `rel`, made from the version `base`. `whole`: it was written anew here,
    /// so the next one written anew takes the place of a copy beside the phone's. A change
    /// to a part of it doesn't.
    pub(crate) fn saved(
        &mut self,
        who: Option<Program>,
        rel: &str,
        base: Option<PhoneVersion>,
        saved: &Saved,
        whole: bool,
    ) {
        match saved {
            Saved::There(version) => self.put(who, rel, base, *version, whole),
            // The phone's own change can be what's the same. Whoever may have an older
            // version still does.
            Saved::Same(_) if self.file(rel).took(who) == Took::Several => {}
            Saved::Same(version) => self.put(who, rel, base, *version, whole),
            Saved::Beside(copy) => {
                let before = self.file(rel).copy(who).filter(|before| before.path == copy.path);
                let before = before.map(|before| before.version);
                self.put(who, &copy.path, before, copy.version, whole);
                if whole {
                    self.file(rel).set_copy(who, copy.clone());
                }
            }
        }
    }

    /// The phone has the `version` of `rel` from here, in place of the one `over`.
    fn put(
        &mut self,
        who: Option<Program>,
        rel: &str,
        over: Option<PhoneVersion>,
        version: PhoneVersion,
        whole: bool,
    ) {
        let file = self.file(rel);
        // Programs here share a file as they do on this PC's own disk: what they replace of
        // each other's isn't the phone's.
        file.readers.iter_mut().for_each(|reader| reader.took.moved_on(over, version));
        if whole {
            let reader = file.reader(who);
            (reader.took, reader.copy) = (Took::One(version), None);
        }
        file.ours = Some(version);
    }

    /// The running programs, other than `who`, that have something of a file which isn't
    /// at its place anymore. They may still save there.
    fn still_there(&self, who: Option<Program>, file: &File) -> Vec<Reader> {
        let others = file.readers.iter();
        let others = others.filter(|reader| reader.who != who && reader.who.is_some_and(self.runs));
        others.map(|reader| Reader { copy: None, ..reader.clone() }).collect()
    }

    /// `who` moved `from`, with everything in it, to `to`. The file itself was the version
    /// `before`, is `after` now, and took the place of the version `over`.
    fn moved(
        &mut self,
        who: Option<Program>,
        (from, to): (&str, &str),
        before: Option<PhoneVersion>,
        after: Option<PhoneVersion>,
        over: Option<PhoneVersion>,
    ) {
        let (from_key, to_key) = (Known::key(from), Known::key(to));
        for key in keys_at_and_in(&self.files, &from_key) {
            let Some(mut file) = self.files.remove(&key) else { continue };
            // Written here, it's a program's save. Otherwise it's another file, put there.
            let save = key == from_key && before.is_some() && file.ours == before;
            if key == from_key
                && let Some(after) = after
            {
                file.readers.iter_mut().for_each(|reader| reader.took.moved_on(before, after));
                if save {
                    file.ours = Some(after);
                }
            }
            if from_key == to_key {
                self.files.insert(key, file);
                continue;
            }
            let stay = self.still_there(who, &file);
            let target = self.files.entry(format!("{to_key}{}", &key[from_key.len()..])).or_default();
            target.ours = file.ours;
            if save && let Some(after) = after {
                target.readers.iter_mut().for_each(|reader| reader.took.moved_on(over, after));
            }
            for reader in file.readers {
                let there = target.reader(reader.who);
                if save && reader.who == who {
                    (there.took, there.copy) = (reader.took, None);
                } else {
                    there.took = there.took.with(reader.took);
                }
            }
            if !stay.is_empty() {
                self.files.insert(key, File { readers: stay, ours: None });
            }
        }
        self.aside.remove(&from_key);
        self.aside.remove(&to_key);
    }

    /// `who` deleted `rel`.
    fn gone(&mut self, who: Option<Program>, rel: &str) {
        let gone = Known::key(rel);
        for key in keys_at_and_in(&self.files, &gone) {
            let Some(file) = self.files.remove(&key) else { continue };
            let stay = self.still_there(who, &file);
            if !stay.is_empty() {
                self.files.insert(key, File { readers: stay, ours: None });
            }
        }
        self.aside.remove(&gone);
    }
}

/// What's known of each phone's files. Programs keep what they opened while its folder is
/// away or mounted anew, so this stays too.
static VERSIONS: Mutex<BTreeMap<DeviceId, Arc<Mutex<Versions>>>> = Mutex::new(BTreeMap::new());

pub(crate) fn versions_of(device: DeviceId) -> Arc<Mutex<Versions>> {
    let mut all = VERSIONS.lock().unwrap_or_else(|e| e.into_inner());
    Arc::clone(all.entry(device).or_default())
}

/// `device` was unpaired.
pub(crate) fn forget_versions(device: DeviceId) {
    VERSIONS.lock().unwrap_or_else(|e| e.into_inner()).remove(&device);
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
                Ok(Some(same)) => return Ok(Saved::Same(same.into())),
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

/// Renames `from` to `to` on the phone for `who`, and gives the path it has then: another than `to`
/// when a file there would be replaced that changed on the phone since it was read here.
/// Many programs save by writing a new file and renaming it over the old one.
pub(crate) async fn rename(
    node: &Node,
    device: DeviceId,
    versions: &Mutex<Versions>,
    who: Option<Program>,
    from: &str,
    to: &str,
    replace: bool,
) -> Result<String, Error> {
    let (moves_known, moving, replaces_known, over) = {
        let versions = lock(versions);
        let moving = versions.origin(who, from, None).base;
        (versions.is_known(from), moving, versions.is_known(to), versions.origin(who, to, None))
    };
    let mut target = to.to_owned();
    let mut replaces = replace;
    let mut replaced = over.base;
    let other_file = Known::key(from) != Known::key(to);
    if replace
        && other_file
        && replaces_known
        && phone_version(node, device, to).await?.is_some_and(|there| over.base != Some(there))
    {
        (target, replaces, replaced) = match still_there(node, device, over.copy.as_ref()).await? {
            Some(copy) => (copy.path.clone(), true, Some(copy.version)),
            None => (free_beside(node, device, to).await?, false, None),
        };
    }
    // Only for a file known here: a folder, or one nobody opened, has nothing to compare.
    let before = if moves_known { phone_version(node, device, from).await? } else { None };
    node.storage_rename(device, from, target.as_str(), replaces).await?;
    // Some phones can't keep the date.
    let after = if moves_known { phone_version(node, device, &target).await.ok().flatten() } else { None };
    let mut versions = lock(versions);
    let same = after.filter(|after| before.is_some_and(|before| before.size == after.size));
    versions.moved(who, (from, &target), before, same, replaced);
    if before.is_some() && before != moving {
        versions.aside.insert(Known::key(&target), from.to_owned());
    }
    if target != to
        && let Some(version) = after.or(moving)
    {
        versions.file(to).set_copy(who, Beside { path: target.clone(), version });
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
    who: Option<Program>,
    rel: &str,
) -> Result<Option<String>, Error> {
    let from = lock(versions).aside.get(&Known::key(rel)).cloned();
    if let Some(from) = from
        && phone_version(node, device, &from).await?.is_some()
    {
        let kept = free_beside(node, device, &from).await?;
        node.storage_rename(device, rel, kept.as_str(), false).await?;
        lock(versions).gone(who, rel);
        return Ok(Some(kept));
    }
    node.storage_delete(device, rel, true).await?;
    lock(versions).gone(who, rel);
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
