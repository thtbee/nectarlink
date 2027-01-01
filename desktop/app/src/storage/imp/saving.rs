// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Saving into a phone's folder without losing what the phone changed meanwhile.
//!
//! A save on Linux or a Mac always lands in the file it's for ([`save`], [`rename`]). When
//! the phone's version there may be one that its program didn't have, that version is kept
//! beside it, once ([`place`]). File Explorer has placeholders to look after too: it puts
//! the PC's version beside the phone's, and shares [`phone_version`] and [`send_beside`].
//!
//! A read doesn't tell what it's for: an editor taking the file in, a preview, or an
//! editor that only looks whether it changed. So [`Versions`] keeps what each program
//! ([`Program`]) read, and one that read two versions may have either.

#![cfg_attr(windows, allow(dead_code))]

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    hash::{DefaultHasher, Hash, Hasher},
    path::Path,
    sync::{Arc, Mutex, MutexGuard},
};

use nectarlink_core::{DeviceId, Error, Node, StorageVersion, StorageWriteDone};

use super::{Known, MOST_COMPARED, PhoneVersion, keys_at_and_in};
use crate::{i18n::tr, platform};

/// How often a save looks again when the phone's file changes at that very moment.
const TRIES: usize = 3;
/// Programs that ended are let go of once there's this much of them, for one file and for all.
const MOST_PROGRAMS: usize = 16;
const SWEEP_AT: usize = 1024;
/// The files whose readers are kept. Of more, only that they were read is.
const MOST_FILES: usize = 50_000;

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
#[cfg_attr(not(windows), allow(dead_code))]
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

/// Where a save goes, when the phone has the version `there` of its file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    /// In place of this version, or where nothing is.
    Over(Option<PhoneVersion>),
    /// In its place too, with the phone's version kept beside it: the program may not have
    /// had what's in there.
    Keeping(PhoneVersion),
}

/// `base`: the one version its program had, or `None` when that can't be told.
fn place(base: Option<PhoneVersion>, there: Option<PhoneVersion>) -> Place {
    match there {
        Some(there) if base != Some(there) => Place::Keeping(there),
        there => Place::Over(there),
    }
}

/// Where a save went.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Saved {
    /// To its own place, where the phone has this version now, instead of the one `over` if
    /// there was any.
    There { version: PhoneVersion, over: Option<PhoneVersion> },
    /// The same, with the phone's version kept beside it, at the path `phones`.
    Kept { version: PhoneVersion, phones: String },
    /// Nowhere: the phone's file, of this version, holds the very same.
    Same(PhoneVersion),
    /// To this path beside the phone's version, which wouldn't move.
    Beside(String),
}

/// A program on this PC, for as long as it runs. Only Linux says which one asks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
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
    who: Program,
    took: Took,
}

#[derive(Debug, Default)]
struct File {
    /// What those have that can't be told apart: every program on a Mac.
    rest: Took,
    programs: Vec<Reader>,
    /// The version last saved from here, and the one it replaced.
    saved: Option<(Option<PhoneVersion>, PhoneVersion)>,
    /// The version that was moved away from here, with nothing in its place yet.
    away: Option<PhoneVersion>,
}

impl File {
    fn took_by(&mut self, who: Option<Program>) -> &mut Took {
        let Some(who) = who else { return &mut self.rest };
        let at = self.programs.iter().position(|reader| reader.who == who).unwrap_or_else(|| {
            // Most files are read by one.
            self.programs.reserve_exact(1);
            self.programs.push(Reader { who, took: Took::Nothing });
            self.programs.len() - 1
        });
        &mut self.programs[at].took
    }

    /// What `who` saves is made from. One that wasn't seen reading the file may have what
    /// any other has that still runs.
    fn took(&self, who: Option<Program>, runs: fn(Program) -> bool) -> Took {
        if let Some(own) = self.programs.iter().find(|reader| Some(reader.who) == who) {
            return own.took;
        }
        let running = self.programs.iter().filter(|reader| runs(reader.who));
        running.fold(self.rest, |all, reader| all.with(reader.took))
    }

    /// The phone has `version` in place of the one `over`: whoever had that has this now.
    /// Programs here share a file as they do on this PC's own disk, and what they replace
    /// of each other's isn't the phone's.
    fn replaced(&mut self, over: Option<PhoneVersion>, version: PhoneVersion) {
        let over = over.or(self.away.take());
        self.moved_on(over, version);
        self.saved = Some((over, version));
    }

    fn moved_on(&mut self, over: Option<PhoneVersion>, version: PhoneVersion) {
        self.rest.moved_on(over, version);
        self.programs.iter_mut().for_each(|reader| reader.took.moved_on(over, version));
    }

    /// Everything of the phone's is kept elsewhere: nobody has anything else to lose.
    fn all_have(&mut self, version: PhoneVersion) {
        if self.rest != Took::Nothing {
            self.rest = Took::One(version);
        }
        self.programs.iter_mut().for_each(|reader| reader.took = Took::One(version));
    }

    fn is_empty(&self) -> bool {
        self.rest == Took::Nothing && self.programs.is_empty()
    }
}

/// What this PC knows of the files in one phone's folder.
#[derive(Debug)]
pub(crate) struct Versions {
    /// Which versions were read and saved here, by the file's place ([`Known::key`]).
    files: BTreeMap<String, File>,
    /// Files read here ([`faded_key`]) of which it isn't known anymore which version.
    faded: HashSet<u64>,
    /// With this many files, those of programs that ended are let go of.
    sweep_at: usize,
    /// Files moved away here with a version from the phone nobody saw, and where from.
    /// Programs move a file aside while they save, and delete it after.
    aside: HashMap<String, String>,
    runs: fn(Program) -> bool,
}

impl Default for Versions {
    fn default() -> Self {
        Self {
            files: BTreeMap::new(),
            faded: HashSet::new(),
            sweep_at: SWEEP_AT,
            aside: HashMap::new(),
            runs: Program::runs,
        }
    }
}

fn faded_key(key: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    key.hash(&mut hasher);
    hasher.finish()
}

impl Versions {
    fn file(&mut self, rel: &str) -> &mut File {
        self.sweep();
        let key = Known::key(rel);
        let faded = !self.faded.is_empty() && self.faded.remove(&faded_key(&key));
        let file = self.files.entry(key).or_default();
        if faded {
            file.rest = Took::Several;
        }
        if file.programs.len() >= MOST_PROGRAMS {
            file.programs.retain(|reader| (self.runs)(reader.who));
        }
        file
    }

    /// Lets go of what programs had that ended: they save nothing anymore.
    fn sweep(&mut self) {
        if self.files.len() < self.sweep_at {
            return;
        }
        let mut running: HashMap<Program, bool> = HashMap::new();
        for file in self.files.values_mut() {
            file.programs
                .retain(|reader| *running.entry(reader.who).or_insert_with(|| (self.runs)(reader.who)));
        }
        self.files.retain(|_, file| !file.is_empty());
        if self.files.len() >= MOST_FILES {
            self.faded.extend(self.files.keys().map(|key| faded_key(key)));
            self.files.clear();
        }
        self.sweep_at = (self.files.len() * 2).clamp(SWEEP_AT, MOST_FILES);
    }

    fn took(&self, who: Option<Program>, rel: &str) -> Took {
        let key = Known::key(rel);
        match self.files.get(&key) {
            Some(file) => file.took(who, self.runs),
            None if !self.faded.is_empty() && self.faded.contains(&faded_key(&key)) => Took::Several,
            None => Took::Nothing,
        }
    }

    /// `who` was given the `version` of `rel`.
    pub(crate) fn seen(&mut self, who: Option<Program>, rel: &str, version: PhoneVersion) {
        let file = self.file(rel);
        // A read that began before a save from here, and ended after it.
        let version = file.saved.filter(|(over, _)| *over == Some(version)).map_or(version, |(_, now)| now);
        let took = file.took_by(who);
        *took = took.with(Took::One(version));
    }

    /// `who` was given what another program is writing to `rel`, made from who knows what.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub(crate) fn seen_unsaved(&mut self, who: Option<Program>, rel: &str) {
        *self.file(rel).took_by(who) = Took::Several;
    }

    /// The one version that `who` made a file from which it writes anew, if that can be told.
    /// `listed` is what the folder showed, for a file no running program read here: whoever
    /// replaces it saw that one.
    pub(crate) fn base(
        &self,
        who: Option<Program>,
        rel: &str,
        listed: Option<PhoneVersion>,
    ) -> Option<PhoneVersion> {
        match self.took(who, rel) {
            Took::One(version) => Some(version),
            Took::Several => None,
            Took::Nothing => listed,
        }
    }

    /// `who` saved `rel`. `whole`: it was written anew here, not a part of it changed.
    pub(crate) fn saved(&mut self, who: Option<Program>, rel: &str, saved: &Saved, whole: bool) {
        match *saved {
            Saved::There { version, over } => {
                let file = self.file(rel);
                file.replaced(over, version);
                if whole {
                    *file.took_by(who) = Took::One(version);
                }
            }
            Saved::Kept { version, .. } => {
                let file = self.file(rel);
                *file.took_by(who) = Took::One(version);
                file.replaced(None, version);
                file.all_have(version);
            }
            // Nothing was replaced: the others have what they had. One that isn't told from
            // them, or had more than one version, may still have another.
            Saved::Same(version) => {
                let took = self.file(rel).took_by(who);
                *took = match *took {
                    Took::One(_) if who.is_some() => Took::One(version),
                    took => took.with(Took::One(version)),
                };
            }
            Saved::Beside(_) => {}
        }
    }

    /// The running programs, other than `who`, that have something of a file which isn't
    /// at its place anymore. They may still save there.
    fn still_there(&self, who: Option<Program>, file: &File) -> Vec<Reader> {
        let others = file.programs.iter();
        others.filter(|reader| Some(reader.who) != who && (self.runs)(reader.who)).cloned().collect()
    }

    fn stay(&mut self, key: String, programs: Vec<Reader>, away: Option<PhoneVersion>) {
        if !programs.is_empty() {
            self.files.insert(key, File { programs, away, ..File::default() });
        }
    }

    /// `who` moved `from`, with everything in it, to `to`. The file itself was the version
    /// `before`, is `after` now, and took the place of the version `over`. `kept`: what was
    /// there is beside it.
    fn moved(
        &mut self,
        who: Option<Program>,
        (from, to): (&str, &str),
        (before, after): (Option<PhoneVersion>, Option<PhoneVersion>),
        over: Option<PhoneVersion>,
        kept: bool,
    ) {
        let (from_key, to_key) = (Known::key(from), Known::key(to));
        for key in keys_at_and_in(&self.files, &from_key) {
            let Some(mut file) = self.files.remove(&key) else { continue };
            // Written here, it's a program's save. Otherwise it's another file, put there.
            let ours = file.saved.filter(|(_, now)| key == from_key && before == Some(*now));
            if key == from_key
                && let Some(after) = after
            {
                file.moved_on(before, after);
                file.saved = file.saved.map(|(over, _)| (over, after));
            }
            if from_key == to_key {
                self.files.insert(key, file);
                continue;
            }
            let stay = self.still_there(who, &file);
            let target = self.files.entry(format!("{to_key}{}", &key[from_key.len()..])).or_default();
            target.saved = file.saved;
            let save = after.filter(|_| ours.is_some());
            if let Some(after) = save {
                target.replaced(over, after);
            }
            target.rest = target.rest.with(file.rest);
            for reader in file.programs {
                let there = target.took_by(Some(reader.who));
                *there = there.with(reader.took);
            }
            if let Some(after) = save {
                *target.took_by(who) = Took::One(after);
                if kept {
                    target.all_have(after);
                }
            }
            let away = before.filter(|_| key == from_key);
            self.stay(key, stay, away);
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
            self.stay(key, stay, None);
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
    with_its_date(node, device, rel, answered).await
}

/// `version`, sent to `rel`, with the date it has there. Of another size, it's what the
/// phone wrote since, which nobody here has.
async fn with_its_date(node: &Node, device: DeviceId, rel: &str, version: PhoneVersion) -> PhoneVersion {
    let now = phone_version(node, device, rel).await.ok().flatten();
    now.filter(|now| now.size == version.size).unwrap_or(version)
}

/// Saves the file `source` as `rel` on the phone. `base`: the version it was made from, if
/// that can be told ([`Versions::base`]).
pub(crate) async fn save(
    node: &Node,
    device: DeviceId,
    rel: &str,
    source: &Path,
    base: Option<PhoneVersion>,
) -> Result<Saved, Error> {
    let size = tokio::fs::metadata(source).await?.len();
    for _ in 0..TRIES {
        let over = match place(base, phone_version(node, device, rel).await?) {
            Place::Over(over) => over,
            // Also what was sent before, with the phone's answer lost on the way.
            Place::Keeping(there) if there.size == size && size <= MOST_COMPARED => {
                match node.storage_same_content(device, rel, source).await {
                    Ok(Some(same)) => return Ok(Saved::Same(same.into())),
                    Ok(None) => break,
                    Err(Error::NotFound) => continue,
                    Err(e) => return Err(e),
                }
            }
            Place::Keeping(_) => break,
        };
        // The phone looks again when it has it all. One from before 0.1.8 doesn't.
        let replaces = over.into_iter().map(Into::into).collect();
        match node.storage_write_over(device, rel, source, replaces).await {
            Ok(done) => {
                return Ok(Saved::There { version: version_after(node, device, rel, done).await, over });
            }
            Err(e) if e.is_another_version() => {}
            Err(e) => return Err(e),
        }
    }
    loop {
        let new = name_for_new(node, device, rel).await?;
        match node.storage_write_over(device, new.as_str(), source, Vec::new()).await {
            Ok(done) => return Ok(placed(node, device, rel, (new, None), done).await),
            // The phone got one of that name just now.
            Err(e) if e.is_another_version() => {}
            Err(e) => return Err(e),
        }
    }
}

/// Where a file that can only be sent once, as it comes in, goes: its path on the phone and
/// the version it may replace there. Call [`placed`] once it's there.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) async fn place_for(
    node: &Node,
    device: DeviceId,
    rel: &str,
    base: Option<PhoneVersion>,
) -> Result<(String, Option<PhoneVersion>), Error> {
    match place(base, phone_version(node, device, rel).await?) {
        Place::Over(over) => Ok((rel.to_owned(), over)),
        Place::Keeping(_) => Ok((name_for_new(node, device, rel).await?, None)),
    }
}

/// Puts a file sent for `rel` to `path`, over the version `over`, in its place if that isn't
/// where it is.
pub(crate) async fn placed(
    node: &Node,
    device: DeviceId,
    rel: &str,
    (path, over): (String, Option<PhoneVersion>),
    done: StorageWriteDone,
) -> Saved {
    let version = version_after(node, device, &path, done).await;
    if path == rel {
        return Saved::There { version, over };
    }
    match put_in_place(node, device, &path, rel).await {
        Ok(kept) => {
            // Some phones can't keep the date.
            let version = with_its_date(node, device, rel, version).await;
            kept.map_or(Saved::There { version, over: None }, |phones| Saved::Kept { version, phones })
        }
        Err(error) => {
            tracing::warn!(%error, "a file stays beside the phone's version");
            Saved::Beside(path)
        }
    }
}

/// Renames `new` to `rel` on the phone, and whatever is there to a name beside it, which is
/// returned if there was anything. All of the new file is on the phone before the other moves, so that
/// at no moment there's less than both.
async fn put_in_place(node: &Node, device: DeviceId, new: &str, rel: &str) -> Result<Option<String>, Error> {
    let mut kept = None;
    let mut tries = 0;
    loop {
        if phone_version(node, device, rel).await?.is_some() {
            let beside = free_beside(node, device, rel).await?;
            node.storage_rename(device, rel, beside.as_str(), false).await?;
            kept = Some(beside);
        }
        let Err(e) = node.storage_rename(device, new, rel, false).await else { return Ok(kept) };
        tries += 1;
        // Another program on the phone may have put one there at that very moment.
        if tries < TRIES && phone_version(node, device, rel).await?.is_some() {
            continue;
        }
        if let Some(beside) = kept
            && let Err(error) = node.storage_rename(device, beside, rel, false).await
        {
            tracing::warn!(%error, "the phone's version stays beside its place");
        }
        return Err(e);
    }
}

/// A free name for a new version of `rel` until it's in its place: not the one that the
/// phone's gets then ([`free_beside`]).
async fn name_for_new(node: &Node, device: DeviceId, rel: &str) -> Result<String, Error> {
    let beside = free_beside(node, device, rel).await?;
    let mut number = 2;
    loop {
        let new = numbered(&beside, number);
        if phone_version(node, device, &new).await?.is_none() {
            return Ok(new);
        }
        number += 1;
    }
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

/// Renames `from` to `to` on the phone for `who`. Many programs save by writing a new file
/// and renaming it over the old one: the path of the phone's version, if that was kept.
pub(crate) async fn rename(
    node: &Node,
    device: DeviceId,
    versions: &Mutex<Versions>,
    who: Option<Program>,
    from: &str,
    to: &str,
    replace: bool,
) -> Result<Option<String>, Error> {
    let (moving, replacing) = {
        let versions = lock(versions);
        (versions.took(who, from), versions.took(who, to))
    };
    let one = |took| if let Took::One(version) = took { Some(version) } else { None };
    // With nobody that has it, a file is replaced as `mv` does.
    let looks = replace && Known::key(from) != Known::key(to) && replacing != Took::Nothing;
    let place =
        if looks { place(one(replacing), phone_version(node, device, to).await?) } else { Place::Over(None) };
    // Only for a file known here: a folder, or one nobody opened, has nothing to compare.
    let known = moving != Took::Nothing;
    let before = if known { phone_version(node, device, from).await? } else { None };
    let (kept, over) = match place {
        Place::Keeping(_) => (put_in_place(node, device, from, to).await?, None),
        Place::Over(over) => {
            node.storage_rename(device, from, to, replace).await?;
            (None, over)
        }
    };
    // Some phones can't keep the date.
    let after = if known { phone_version(node, device, to).await.ok().flatten() } else { None };
    let after = after.filter(|after| before.is_some_and(|before| before.size == after.size));
    let mut versions = lock(versions);
    versions.moved(who, (from, to), (before, after), over, kept.is_some());
    if before.is_some() && before != one(moving) {
        versions.aside.insert(Known::key(to), from.to_owned());
    }
    Ok(kept)
}

/// The phone's version of the file `of`, which is at `path` now.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct PhonesKept {
    pub(crate) of: String,
    pub(crate) path: String,
}

/// Deletes the file `rel` on the phone. One a program moved aside to save another in its
/// place, which had changed on the phone and nobody saw, is kept beside that one.
pub(crate) async fn delete(
    node: &Node,
    device: DeviceId,
    versions: &Mutex<Versions>,
    who: Option<Program>,
    rel: &str,
) -> Result<Option<PhonesKept>, Error> {
    let from = lock(versions).aside.get(&Known::key(rel)).cloned();
    if let Some(from) = from
        && phone_version(node, device, &from).await?.is_some()
    {
        let kept = free_beside(node, device, &from).await?;
        node.storage_rename(device, rel, kept.as_str(), false).await?;
        lock(versions).gone(who, rel);
        return Ok(Some(PhonesKept { of: from, path: kept }));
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

/// The same when it's the phone's version that is at `copy` now.
pub(crate) fn tell_phones_kept(device: DeviceId, rel: &str, copy: &str) {
    let copy = name_of(copy);
    tell(device, rel, tr!("Storage", "Your version is saved. The phone's is now “%1”.", copy));
}

/// Says what a save did besides saving, if anything.
pub(crate) fn tell_saved(device: DeviceId, rel: &str, saved: &Saved) {
    match saved {
        Saved::There { .. } | Saved::Same(_) => {}
        Saved::Kept { phones, .. } => tell_phones_kept(device, rel, phones),
        Saved::Beside(copy) => tell_both(device, rel, copy),
    }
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
