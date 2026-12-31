// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

#![allow(unsafe_code)]

use std::path::{Path, PathBuf};

use nectarlink_core::{DeviceId, NodeEvent};

#[cfg(windows)]
use super::moving;
use crate::{core_host, platform};

mod deleting;
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) use deleting::remove_folder;
#[cfg(windows)]
use deleting::*;
mod saving;
mod waiting;
pub(crate) use saving::*;
pub(crate) use waiting::*;
#[cfg(windows)]
mod win;
#[cfg(windows)]
pub use win::*;
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod unix;
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub use unix::*;

/// Difference between Windows FILETIME epoch (1601-01-01) and Unix epoch
/// (1970-01-01) in 100-nanosecond intervals.
#[cfg_attr(not(windows), allow(dead_code))]
const EPOCH_DIFF_100NS: i64 = 116_444_736_000_000_000;

/// Folders being read again after the phone said they changed, each with
/// whether another change came while it was read. A burst of changes to
/// one folder reads it now and once more after, not once per change (#1283).
#[derive(Debug, Default)]
#[cfg_attr(not(windows), allow(dead_code))]
struct Rereads(std::collections::HashMap<(DeviceId, String), bool>);

#[cfg_attr(not(windows), allow(dead_code))]
impl Rereads {
    /// Whether to read `folder` now: false when it's being read, which
    /// then reads it once more.
    fn begin(&mut self, device: DeviceId, folder: &str) -> bool {
        match self.0.get_mut(&(device, folder.to_owned())) {
            Some(again) => {
                *again = true;
                false
            }
            None => {
                self.0.insert((device, folder.to_owned()), false);
                true
            }
        }
    }

    /// A read of `folder` finished: whether to read it once more.
    fn finish(&mut self, device: DeviceId, folder: &str) -> bool {
        let key = (device, folder.to_owned());
        match self.0.get_mut(&key) {
            Some(again) if *again => {
                *again = false;
                true
            }
            _ => {
                self.0.remove(&key);
                false
            }
        }
    }
}

/// Reads `folder` of `device`'s with `read` after the phone said it changed: once at a time, and
/// not again for a moment after ([`crate::worker::rest_after`]). What changes in between is read
/// at the end of that.
#[cfg_attr(not(windows), allow(dead_code))]
async fn reread<F: Future>(
    rereads: &std::sync::Mutex<Rereads>,
    device: DeviceId,
    folder: &str,
    read: impl Fn() -> F,
) {
    let rereads = || rereads.lock().unwrap_or_else(|e| e.into_inner());
    if !rereads().begin(device, folder) {
        return;
    }
    loop {
        let asked = tokio::time::Instant::now();
        read().await;
        tokio::time::sleep(crate::worker::rest_after(asked.elapsed())).await;
        if !rereads().finish(device, folder) {
            return;
        }
    }
}

/// How a phone's shared storage tells names apart: letter case and the way
/// accents are written don't count (the phone app's `PhoneStorage.nameKey`).
pub fn name_key(name: &str) -> String {
    use unicode_normalization::UnicodeNormalization;
    name.to_lowercase().nfc().collect()
}

/// The entry in a listed folder that `name` means on the phone: the one by
/// exactly that name, else one the phone takes for the same. Without this,
/// saving `Readme.txt` would replace `readme.txt` with no question asked.
pub fn find_named<'a>(
    entries: &'a [nectarlink_core::StorageEntry],
    name: &str,
) -> Option<&'a nectarlink_core::StorageEntry> {
    let shown = |e: &'a nectarlink_core::StorageEntry| e.name.trim_matches('/');
    entries.iter().find(|e| shown(e) == name).or_else(|| {
        let key = name_key(name);
        entries.iter().find(|e| name_key(shown(e)) == key)
    })
}

/// The folder `rel` is in, on the phone.
#[cfg_attr(not(windows), allow(dead_code))]
fn parent_of(rel: &str) -> &str {
    rel.rsplit_once('/').map_or("", |(folder, _)| folder)
}

/// Which version of a file the phone has: its size and date there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PhoneVersion {
    pub(crate) size: u64,
    pub(crate) modified: i64,
}

#[cfg_attr(not(windows), allow(dead_code))]
impl PhoneVersion {
    fn listed(entry: &nectarlink_core::StorageEntry) -> Self {
        PhoneVersion { size: entry.size, modified: entry.modified.max(0) }
    }
}

impl From<PhoneVersion> for nectarlink_core::StorageVersion {
    fn from(version: PhoneVersion) -> Self {
        Self { size: version.size, modified: version.modified }
    }
}

/// What a placeholder carries for the app: the phone's version of the file it
/// was made from. Where the file is on the phone follows from where it is here.
/// Placeholders made before 0.1.8 carry its path instead, and some made since
/// carry the path before the version; both still read right.
#[cfg_attr(not(windows), allow(dead_code))]
fn identity_of(version: Option<PhoneVersion>) -> Vec<u8> {
    // Never empty: Windows wants something for every file.
    version.map_or_else(|| b"\0".to_vec(), |v| format!("\0{}:{}", v.size, v.modified).into_bytes())
}

/// The version in what [`identity_of`] made.
#[cfg_attr(not(windows), allow(dead_code))]
fn version_in(identity: &[u8]) -> Option<PhoneVersion> {
    let text = std::str::from_utf8(identity).ok()?;
    let (size, modified) = text.split_once('\0')?.1.split_once(':')?;
    Some(PhoneVersion { size: size.parse().ok()?, modified: modified.parse().ok()? })
}

/// [`identity_of`], with how long the file is here while it's just what the phone has. That's put
/// before the version, where versions that don't know it skip it. No path starts like that.
#[cfg_attr(not(windows), allow(dead_code))]
fn identity_with_size(version: Option<PhoneVersion>, size: u64) -> Vec<u8> {
    let mut identity = format!(":{size}").into_bytes();
    identity.extend(identity_of(version));
    identity
}

/// The size in what [`identity_with_size`] made.
#[cfg_attr(not(windows), allow(dead_code))]
fn size_in(identity: &[u8]) -> Option<u64> {
    let text = std::str::from_utf8(identity).ok()?;
    text.split_once('\0')?.0.strip_prefix(':')?.parse().ok()
}

/// Whether something was appended to a downloaded file that Windows calls in sync: the one change
/// it takes no notice of, when a program opened the file only to append. Every other write clears
/// the mark.
///
/// Only the size tells, as an append always makes the file longer. A date can differ with nothing
/// changed: the phone rounds it, a memory card shifts it with the time zone, or a program puts
/// back an old one. A file nobody touched may never count as changed, as it would be sent.
///
/// `noted`: its size when it was fetched or sent. Versions before 0.1.9 noted only the phone's
/// `version`, and then it also has to be newer than that by more than rounding. For files shown by
/// 0.1.7 there's neither, and Windows' word counts.
#[cfg_attr(not(windows), allow(dead_code))]
fn was_appended_to(noted: Option<u64>, version: Option<PhoneVersion>, here: PhoneVersion) -> bool {
    match (noted, version) {
        (Some(size), _) => here.size != size,
        (None, Some(version)) => {
            here.size > version.size && here.modified > version.modified.saturating_add(CLOCK_SLACK_MS)
        }
        (None, None) => false,
    }
}

/// How much later a date has to be to count as later.
#[cfg_attr(not(windows), allow(dead_code))]
const CLOCK_SLACK_MS: i64 = 2_000;

/// What to do with a file the PC shows, in sync, when the phone is listed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(windows), allow(dead_code))]
enum Shown {
    /// It's the version the phone has.
    Current,
    /// The phone has another: show that one.
    Outdated,
    /// It may hold a save the phone never got: keep both.
    MaybeNewer,
}

/// Compares the version a placeholder was made from (`base`), its size and
/// date `here`, and what the phone lists. Without a `base`, a downloaded file
/// that's newer here may be a save an earlier version of the app took for the
/// phone's copy.
#[cfg_attr(not(windows), allow(dead_code))]
fn compare_shown(
    base: Option<PhoneVersion>,
    here: PhoneVersion,
    listed: PhoneVersion,
    downloaded: bool,
) -> Shown {
    match base {
        Some(base) if base == listed => Shown::Current,
        Some(_) => Shown::Outdated,
        None if here == listed => Shown::Current,
        None if downloaded && here.modified > listed.modified.saturating_add(CLOCK_SLACK_MS) => {
            Shown::MaybeNewer
        }
        None => Shown::Outdated,
    }
}

/// The places at `key` and in it.
fn keys_at_and_in<T>(files: &std::collections::BTreeMap<String, T>, key: &str) -> Vec<String> {
    let inside = format!("{key}/");
    let below = files.range(inside.clone()..).map(|(k, _)| k).take_while(|k| k.starts_with(&inside));
    files.get_key_value(key).map(|(k, _)| k).into_iter().chain(below).cloned().collect()
}

/// The version of the phone's file that each file here was made from, by its
/// place in the phone's folder. A placeholder carries its own, but a program
/// that saves by putting a new file in its place takes that away, and the new
/// file is still made from it. Only what a placeholder here showed is noted, or
/// what this PC sent: never what the phone merely listed, which may be a file
/// nobody saw here. Linux and the Mac keep what each program read ([`Versions`]).
#[derive(Debug, Default)]
#[cfg_attr(not(windows), allow(dead_code))]
struct Known(std::collections::BTreeMap<String, PhoneVersion>);

#[cfg_attr(not(windows), allow(dead_code))]
impl Known {
    /// Windows and phones take names in any letter case for one file. Accents written
    /// another way are two files here, so they stay apart.
    fn key(rel: &str) -> String {
        rel.to_lowercase()
    }

    /// The places at `rel` and in it.
    fn at_and_in(&self, rel: &str) -> Vec<String> {
        keys_at_and_in(&self.0, &Self::key(rel))
    }

    fn get(&self, rel: &str) -> Option<PhoneVersion> {
        self.0.get(&Self::key(rel)).copied()
    }

    fn note(&mut self, rel: &str, version: PhoneVersion) {
        // Not a version of the phone's (`NO_VERSION`).
        if version.modified >= 0 {
            self.0.insert(Self::key(rel), version);
        }
    }

    /// `rel`, and everything in it, isn't here any more.
    fn forget(&mut self, rel: &str) {
        for key in self.at_and_in(rel) {
            self.0.remove(&key);
        }
    }

    /// The phone's `version` of `rel` is gone. Another one may be there since.
    fn forget_version(&mut self, rel: &str, version: PhoneVersion) {
        if self.get(rel) == Some(version) {
            self.0.remove(&Self::key(rel));
        }
    }

    /// `from`, with everything in it, is at `to` now, here and on the phone.
    fn moved(&mut self, from: &str, to: &str) {
        let (from_key, to_key) = (Self::key(from), Self::key(to));
        let moving: Vec<(String, PhoneVersion)> =
            self.at_and_in(from).into_iter().filter_map(|key| self.0.remove_entry(&key)).collect();
        for (key, version) in moving {
            self.0.insert(format!("{to_key}{}", &key[from_key.len()..]), version);
        }
    }
}

/// The largest file read back from the phone to compare it with the one here.
/// It costs about what sending it does.
const MOST_COMPARED: u64 = 2 << 30;

/// What to do with a file here that the phone may have a file of the same name for.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(not(windows), allow(dead_code))]
enum Sending {
    /// Send it, over one of these versions or where nothing is.
    Over(Vec<PhoneVersion>),
    /// Compare it with the phone's, which is as long. The same: nothing to
    /// send. Another, or it can't be told: keep both.
    Compare(PhoneVersion),
    /// Neither may replace the other.
    KeepBoth(PhoneVersion),
}

/// Whether the file here may take the place of the one on the phone (`there`).
/// Only if it was made from that version (`base`), or is it (`ours`: its own
/// size and date), sent before with the phone's answer lost on the way. A file
/// without a `base` was put here with nobody seeing what the phone has.
#[cfg_attr(not(windows), allow(dead_code))]
fn sending(base: Option<PhoneVersion>, ours: PhoneVersion, there: Option<PhoneVersion>) -> Sending {
    match there {
        None => Sending::Over(Vec::new()),
        Some(there) if base == Some(there) || (base.is_some() && there == ours) => Sending::Over(vec![there]),
        Some(there) if there.size == ours.size && there.size <= MOST_COMPARED => Sending::Compare(there),
        Some(there) => Sending::KeepBoth(there),
    }
}

/// How sending a file or folder to the phone went.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(windows), allow(dead_code))]
enum Sent {
    /// The phone has it as it is here, or there's nothing to send.
    Done,
    /// It was saved again while it was sent: the phone has an older version.
    Changed,
    /// Something here has it open so it can't be read yet.
    Busy,
    /// The phone is away or couldn't take it.
    Waiting,
    /// That device takes no changes to its files.
    Refused,
}

/// Files and folders on their way to one phone: each is sent by one task at a
/// time, sent again when it changes meanwhile, and kept to try later when it
/// couldn't be sent.
#[derive(Debug)]
#[cfg_attr(not(windows), allow(dead_code))]
struct Uploads {
    /// What's being sent, with whether it changed again meanwhile.
    active: std::collections::HashMap<String, bool>,
    /// What the phone hasn't got yet.
    waiting: std::collections::BTreeSet<String>,
    /// What couldn't be read here yet.
    busy: std::collections::BTreeSet<String>,
    /// A task is waiting to try again.
    retrying: bool,
    delay: std::time::Duration,
}

impl Default for Uploads {
    fn default() -> Self {
        Uploads {
            active: Default::default(),
            waiting: Default::default(),
            busy: Default::default(),
            retrying: false,
            delay: Self::FIRST_RETRY,
        }
    }
}

#[cfg_attr(not(windows), allow(dead_code))]
impl Uploads {
    const FIRST_RETRY: std::time::Duration = std::time::Duration::from_secs(10);
    const LAST_RETRY: std::time::Duration = std::time::Duration::from_secs(30 * 60);

    /// Whether to send `rel` now: false when it's being sent, which then
    /// sends it once more.
    fn begin(&mut self, rel: &str) -> bool {
        match self.active.get_mut(rel) {
            Some(again) => {
                *again = true;
                false
            }
            None => {
                self.active.insert(rel.to_owned(), false);
                true
            }
        }
    }

    /// Sending `rel` ended: whether to send it once more now.
    fn finish(&mut self, rel: &str, sent: Sent) -> bool {
        let again = self.active.remove(rel).unwrap_or(false) || sent == Sent::Changed;
        self.waiting.remove(rel);
        self.busy.remove(rel);
        match sent {
            Sent::Waiting => {
                self.waiting.insert(rel.to_owned());
            }
            Sent::Busy => {
                self.busy.insert(rel.to_owned());
            }
            Sent::Done => self.delay = Self::FIRST_RETRY,
            Sent::Changed | Sent::Refused => {}
        }
        // What the phone can't take now waits for the next try.
        let again = again && !matches!(sent, Sent::Waiting | Sent::Refused);
        if again {
            self.active.insert(rel.to_owned(), false);
        }
        again
    }

    /// What still has to be sent.
    fn unsent(&self) -> Vec<String> {
        self.waiting.union(&self.busy).cloned().collect()
    }

    /// When to try what's left again, or `None` when nothing is, or a task
    /// is already waiting to. Twice as long each time nothing went through.
    fn retry_in(&mut self) -> Option<std::time::Duration> {
        if self.retrying || (self.waiting.is_empty() && self.busy.is_empty()) {
            return None;
        }
        self.retrying = true;
        let delay = self.delay;
        self.delay = (delay * 2).min(Self::LAST_RETRY);
        Some(delay)
    }

    fn retry_due(&mut self) {
        self.retrying = false;
    }
}

/// Returns the local sync root path for a paired phone (`%USERPROFILE%\Nectarlink\<Phone name>`).
pub fn sync_root_path_for(device: DeviceId) -> Option<PathBuf> {
    #[cfg(windows)]
    {
        // Never by its name alone: that can be another phone's.
        own_folder(device)
    }
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    if let Some(path) = platform::storage::mounted_path_for(&device) {
        return Some(path);
    }
    #[cfg(not(windows))]
    {
        let mut folders = core_host::host()
            .hub
            .read(|s| folder_names(s.devices.iter().map(|d| (d.id, d.info.name.as_str()))));
        Some(base_sync_dir()?.join(folders.remove(&device)?))
    }
}

/// Each phone's folder under `Nectarlink`: its name, or its name and
/// short ID when another paired phone has the same name, so two phones
/// of the same model never share one folder (or remove each other's).
pub fn folder_names<'a>(
    devices: impl Iterator<Item = (DeviceId, &'a str)>,
) -> std::collections::HashMap<DeviceId, String> {
    let named: Vec<(DeviceId, String)> = devices.map(|(id, name)| (id, sanitize_folder_name(name))).collect();
    named
        .iter()
        .map(|(id, folder)| {
            let shared = named.iter().any(|(other, f)| other != id && f.eq_ignore_ascii_case(folder));
            let folder = if shared { format!("{folder} ({})", id.short()) } else { folder.clone() };
            (*id, folder)
        })
        .collect()
}

/// Opens a paired phone's sync root folder in File Explorer.
pub fn open_in_explorer(device: DeviceId) -> Result<(), String> {
    // It may have been ejected in Finder: it's mounted again first, which takes
    // a moment, so not on the thread that asked.
    #[cfg(target_os = "macos")]
    {
        let _ = std::thread::Builder::new().name("storage-open".into()).spawn(move || {
            platform::storage::bring_back(device);
            if let Err(e) = open_folder(device) {
                tracing::warn!(error = %e, "can't open a phone's folder");
            }
        });
        Ok(())
    }
    #[cfg(not(target_os = "macos"))]
    {
        open_folder(device)
    }
}

fn not_there() -> String {
    crate::i18n::tr!("Storage", "The phone's folder isn't available")
}

fn open_folder(device: DeviceId) -> Result<(), String> {
    // An empty folder says nothing about why the phone isn't in it.
    #[cfg(target_os = "linux")]
    if !platform::storage::mount_again(device) {
        return Err(platform::storage::needs_fuse().unwrap_or_else(not_there));
    }
    let path = sync_root_path_for(device).ok_or_else(not_there)?;
    if !path.exists() {
        std::fs::create_dir_all(&path).map_err(|e| e.to_string())?;
    }
    #[cfg(windows)]
    {
        platform::shell::run(Path::new("explorer.exe"), &format!("\"{}\"", path.display()))
    }
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        platform::shell::open_folder(&path)
    }
}

/// The folder the phones' folders are in.
#[cfg(target_os = "linux")]
pub(crate) fn base_sync_dir() -> Option<PathBuf> {
    platform::storage::phones_folder()
}

/// The folder the phones' folders are in.
#[cfg(not(target_os = "linux"))]
pub(crate) fn base_sync_dir() -> Option<PathBuf> {
    dirs::home_dir().map(|h| h.join("Nectarlink"))
}

/// Sanitizes a phone's display name into a valid Windows directory name.
pub fn sanitize_folder_name(device_name: &str) -> String {
    let cleaned: String = device_name
        .chars()
        .map(|c| if c.is_control() || r#"<>:"/\|?*"#.contains(c) { ' ' } else { c })
        .collect();
    let mut name = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    name = name.trim_end_matches(['.', ' ']).chars().take(64).collect();
    let stem = name.split('.').next().unwrap_or_default().to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || ((stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.len() == 4
            && stem.as_bytes()[3].is_ascii_digit());
    if name.is_empty() {
        "Phone".into()
    } else if reserved {
        format!("{name} phone")
    } else {
        name
    }
}

/// Whether Windows can store a name from the phone as is. It can't show
/// one with `:`, `CON` or a trailing dot, and `C:x` would even join to a
/// path outside the folder.
#[cfg_attr(not(windows), allow(dead_code))]
fn windows_can_store(name: &str) -> bool {
    nectarlink_core::storable_name(name) == name
}

/// Whether a listed file is in the phone's trash: Android keeps it in its folder, called
/// `.trashed-<when it goes>-<its name>`. The phone's own trash shows it, and a program that
/// deleted it here would delete it for good.
pub(crate) fn in_trash(entry: &nectarlink_core::StorageEntry) -> bool {
    !entry.is_dir && is_trash_name(&entry.name)
}

/// Whether a file of this name is in the phone's trash ([`in_trash`]).
pub(crate) fn is_trash_name(name: &str) -> bool {
    const PREFIX: &str = ".trashed-";
    name.get(..PREFIX.len()).is_some_and(|start| start.eq_ignore_ascii_case(PREFIX))
        && name[PREFIX.len()..].split_once('-').is_some_and(|(when, name)| {
            !name.is_empty() && !when.is_empty() && when.bytes().all(|b| b.is_ascii_digit())
        })
}

/// Whether File Explorer shows a listed file or folder.
#[cfg_attr(not(windows), allow(dead_code))]
fn shows_here(entry: &nectarlink_core::StorageEntry) -> bool {
    windows_can_store(&entry.name) && !in_trash(entry)
}

/// Converts a Unix timestamp in milliseconds to Windows FILETIME 100ns ticks
/// since 1601-01-01. Negative (pre-1970) timestamps clamp to 1970-01-01 so
/// Cloud Files placeholders never get zero or negative `FILE_BASIC_INFO` times.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn unix_ms_to_filetime_ticks(unix_ms: i64) -> i64 {
    EPOCH_DIFF_100NS.saturating_add(unix_ms.max(0).saturating_mul(10_000))
}

/// Converts Windows FILETIME 100ns ticks since 1601-01-01 to Unix milliseconds.
/// Pre-1970 ticks clamp to `0`, matching [`unix_ms_to_filetime_ticks`] and
/// [`crate::storage_thumbs::normalize_mtime`] so File Explorer and the Files
/// view produce the same cache key.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn filetime_ticks_to_unix_ms(ticks: i64) -> i64 {
    ticks.saturating_sub(EPOCH_DIFF_100NS).max(0) / 10_000
}

/// Computes the slash-separated relative path inside `root_path` from a full
/// local path (`""` for the sync root itself). Returns `None` if `full_path` is
/// not inside `root_path`.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn relative_path_under_root(root_path: &Path, full_path: &Path) -> Option<String> {
    let root_norm = normalize_win_path(root_path);
    let full_norm = normalize_win_path(full_path);
    // Compared name by name, ignoring case. (Cutting the path at the length
    // of a lowercased copy breaks on letters whose lowercase is longer,
    // such as the Turkish "İ" in a phone's name.)
    let root_parts: Vec<&str> = root_norm.split('\\').filter(|s| !s.is_empty()).collect();
    let full_parts: Vec<&str> = full_norm.split('\\').filter(|s| !s.is_empty()).collect();
    if full_parts.len() < root_parts.len()
        || !root_parts.iter().zip(&full_parts).all(|(a, b)| a.to_lowercase() == b.to_lowercase())
    {
        return None;
    }
    let parts = &full_parts[root_parts.len()..];
    if parts.iter().any(|p| *p == "." || *p == "..") {
        return None;
    }
    Some(parts.join("/"))
}

/// How long a program waits for a folder of a phone that let the last one
/// time out.
#[cfg_attr(not(windows), allow(dead_code))]
const SILENT_WAIT: std::time::Duration = std::time::Duration::from_secs(1);

/// Runs `listing`, a folder of the phone's that a program on this PC waits for,
/// once it's its `turn`: only a few are read from a phone at once.
/// `silent` says whether the phone let the last one time out: many programs
/// ask on their window's thread, for one folder after the other, and with the
/// full wait each time they froze until NectarLink was closed (#1850). So the
/// next ones wait [`SILENT_WAIT`] only. A listing the phone was asked for by then
/// goes on, and any answer, however late, brings the full wait back. One whose
/// turn hasn't come is dropped: nobody waits for it, and the next would have to.
#[cfg_attr(not(windows), allow(dead_code))]
async fn list_for_program<T: Send + 'static, P: Send + 'static>(
    silent: std::sync::Arc<std::sync::atomic::AtomicBool>,
    turn: impl Future<Output = P> + Send + 'static,
    listing: impl Future<Output = nectarlink_core::Result<T>> + Send + 'static,
) -> nectarlink_core::Result<T> {
    use std::sync::atomic::Ordering;
    let wait = silent.load(Ordering::Relaxed).then_some(SILENT_WAIT);
    let mut listing = tokio::spawn(async move {
        // Held until the phone has answered.
        let _turn = match wait {
            Some(wait) => {
                tokio::time::timeout(wait, turn).await.map_err(|_| nectarlink_core::Error::Timeout)?
            }
            None => turn.await,
        };
        let listed = listing.await;
        silent.store(matches!(listed, Err(nectarlink_core::Error::Timeout)), Ordering::Relaxed);
        listed
    });
    let listed = match wait {
        Some(wait) => match tokio::time::timeout(wait, &mut listing).await {
            Ok(listed) => listed,
            Err(_) => return Err(nectarlink_core::Error::Timeout),
        },
        None => listing.await,
    };
    listed.unwrap_or_else(|e| Err(nectarlink_core::Error::Internal(e.to_string())))
}

/// When to try registering a phone's folder again after it failed: a
/// minute, then twice as long each time up to half an hour. A new name
/// or folder is worth trying at once.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(not(windows), allow(dead_code))]
struct RetryLater {
    name: String,
    folder: String,
    next: std::time::Instant,
    delay: std::time::Duration,
}

#[cfg_attr(not(windows), allow(dead_code))]
impl RetryLater {
    const FIRST: std::time::Duration = std::time::Duration::from_secs(60);
    const MOST: std::time::Duration = std::time::Duration::from_secs(30 * 60);

    fn new(name: &str, folder: &str, now: std::time::Instant) -> RetryLater {
        RetryLater {
            name: name.to_owned(),
            folder: folder.to_owned(),
            next: now + Self::FIRST,
            delay: Self::FIRST,
        }
    }

    /// Whether to leave this phone alone for now.
    fn waits(&self, name: &str, folder: &str, now: std::time::Instant) -> bool {
        self.name == name && self.folder == folder && now < self.next
    }

    fn failed_again(&mut self, name: &str, folder: &str, now: std::time::Instant) {
        if self.name != name || self.folder != folder {
            *self = RetryLater::new(name, folder, now);
            return;
        }
        self.delay = (self.delay * 2).min(Self::MOST);
        self.next = now + self.delay;
    }
}

#[cfg_attr(not(windows), allow(dead_code))]
fn normalize_win_path(path: &Path) -> String {
    let s = path.to_string_lossy();
    let stripped = s.strip_prefix(r"\\?\").unwrap_or(&s);
    stripped.trim_end_matches('\\').to_owned()
}

#[cfg(test)]
mod tests;
