// SPDX-License-Identifier: GPL-3.0-or-later
//! The phone's files in the app (#761, #734): the Files view of the Photos
//! page (`PhoneFilesPane.qml`) browses the phone's shared storage over the
//! storage service (`docs/protocol/storage.md`), the same messages File
//! Explorer's integration and the Messages picker use. Nothing new goes over
//! the wire, and the per-device storage switches gate it as they gate those.
//!
//! A folder is listed when it's opened, never ahead, then sorted and searched
//! here and handed to QML as one JSON list. **Open** brings one file to a
//! temporary copy and opens it in the PC's app for it; **Save** brings files
//! and folders to a folder on this PC; files dropped on the list go up to the
//! folder shown. One of those runs at a time, with its progress and a way to
//! stop it. Rename, New folder and Delete go straight to the phone.
//!
//! Files and folders drag out of the list onto the desktop or any folder
//! (#1389). A drag carries files that are on this PC, so the ones picked are
//! brought to a staging folder first, as a job with its progress and Stop,
//! and the system drag starts once they're here: at once while the button is
//! still held, or on the next drag. Nothing waits on the phone meanwhile.
//!
//! A path typed or pasted in the path bar is checked by listing it first, so
//! a wrong one leaves the folder shown and says so. **Move to** moves entries
//! to the folder shown with `storage.rename`, which the phone does within its
//! storage; there's no copy on the phone, so there's no Copy to (#1104).

use std::{
    cmp::Ordering as Order,
    collections::{HashMap, HashSet},
    path::{Component, Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use nectarlink_core::{DeviceId, Error, LinkState, Node, NodeEvent, StorageEntry};
use serde_json::{Value, json};

use crate::{
    core_host,
    i18n::tr,
    messages::Status,
    phone_picker::{crumbs, join},
    state::Changes,
    storage_thumbs::{self, ThumbKey},
};

const STREAM_CHUNK: usize = 64 * 1024;
/// The largest file Open brings to a temporary copy; Save takes any size.
const LARGEST_TO_OPEN: u64 = 4 * 1024 * 1024 * 1024;
/// The most files one Save or one drop walks through.
pub(crate) const MOST_FILES: usize = 10_000;
/// How deep a Save or a drop goes into folders.
const DEEPEST: usize = 16;
/// How often a running job's progress is shown.
const PROGRESS_EVERY: Duration = Duration::from_millis(120);
/// How long files brought over for a drag stay for the app they were dropped
/// on to read.
const KEEP_DRAGGED: Duration = Duration::from_secs(60 * 60);
/// What the drive keeps free when files come over to drag, as for files a
/// browser sends by QR code.
const DRAG_SPACE_MARGIN: u64 = 64 * 1024 * 1024;
/// Folders at the root kept out of sight unless hidden files are shown:
/// Android's own, and where it puts what a disk check recovers.
const SYSTEM_FOLDERS: [&str; 2] = ["Android", "LOST.DIR"];
/// Folders at the root listed as places, in this order, when the phone has them.
const PLACES: [&str; 6] = ["Download", "Documents", "DCIM", "Pictures", "Movies", "Music"];
/// What the phone moves to its trash instead of deleting (the phone app's
/// `PhoneStorage.MEDIA_EXTENSIONS`), on Android 11 and later.
const MEDIA: [&str; 19] = [
    "jpg", "jpeg", "png", "webp", "gif", "heic", "heif", "mp4", "mov", "mkv", "webm", "avi", "mp3", "m4a",
    "aac", "wav", "flac", "ogg", "opus",
];
/// Photo and video extensions the phone can make a thumbnail for (`storage.thumb`).
const THUMB_EXTENSIONS: [&str; 19] = [
    "jpg", "jpeg", "png", "webp", "gif", "heic", "heif", "bmp", "avif", "dng", "mp4", "mov", "mkv", "webm",
    "avi", "3gp", "m4v", "wmv", "ts",
];
/// Files that run code when opened: Open won't start them from the phone.
const RUNS_CODE: [&str; 40] = [
    "exe",
    "msi",
    "msp",
    "msix",
    "msixbundle",
    "appx",
    "appxbundle",
    "appinstaller",
    "bat",
    "cmd",
    "com",
    "scr",
    "pif",
    "cpl",
    "ps1",
    "psm1",
    "vbs",
    "vbe",
    "js",
    "jse",
    "wsf",
    "wsh",
    "hta",
    "lnk",
    "url",
    "reg",
    "jar",
    "msc",
    "inf",
    "sh",
    "bash",
    "run",
    "appimage",
    "desktop",
    "command",
    "app",
    "pkg",
    "dmg",
    "py",
    "pyw",
];

// ---- What a file is ----

/// What a file is, for its icon and the Kind sort.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Kind {
    Folder,
    Document,
    Image,
    Video,
    Audio,
    Archive,
    Package,
    Other,
}

impl Kind {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Kind::Folder => "folder",
            Kind::Document => "document",
            Kind::Image => "image",
            Kind::Video => "video",
            Kind::Audio => "audio",
            Kind::Archive => "archive",
            Kind::Package => "package",
            Kind::Other => "other",
        }
    }
}

/// The name's extension in lower case ("" for none; a name that only starts
/// with a dot, such as `.nomedia`, has none).
pub(crate) fn extension(name: &str) -> String {
    match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() && !ext.is_empty() => ext.to_lowercase(),
        _ => String::new(),
    }
}

pub(crate) fn kind_of(name: &str, is_dir: bool) -> Kind {
    if is_dir {
        return Kind::Folder;
    }
    match extension(name).as_str() {
        "jpg" | "jpeg" | "png" | "webp" | "gif" | "heic" | "heif" | "bmp" | "svg" | "tif" | "tiff"
        | "dng" | "avif" => Kind::Image,
        "mp4" | "mov" | "mkv" | "webm" | "avi" | "3gp" | "m4v" | "wmv" | "ts" => Kind::Video,
        "mp3" | "m4a" | "aac" | "wav" | "flac" | "ogg" | "opus" | "amr" | "wma" | "mid" | "midi" => {
            Kind::Audio
        }
        "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "odt" | "ods" | "odp" | "txt" | "rtf"
        | "csv" | "md" | "epub" | "json" | "xml" | "html" | "htm" | "log" => Kind::Document,
        "zip" | "rar" | "7z" | "tar" | "gz" | "tgz" | "bz2" | "xz" | "zst" => Kind::Archive,
        "apk" | "apks" | "xapk" | "apkm" | "aab" => Kind::Package,
        _ => Kind::Other,
    }
}

/// Whether the phone moves the file to its trash rather than deleting it.
pub(crate) fn is_media(name: &str) -> bool {
    MEDIA.contains(&extension(name).as_str())
}

/// Whether `storage.thumb` can produce a thumbnail for this entry (photos and videos only).
pub(crate) fn is_thumbnailable(name: &str, is_dir: bool) -> bool {
    !is_dir && THUMB_EXTENSIONS.contains(&extension(name).as_str())
}

/// Whether opening the file would run code on this PC.
pub(crate) fn runs_code(name: &str) -> bool {
    RUNS_CODE.contains(&extension(name).as_str())
}

/// A size as people read it ("" for a folder, which has none).
pub(crate) fn size_text(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    let b = bytes as f64;
    if bytes < 1024 {
        format!("{bytes} B")
    } else if b < KB * KB {
        format!("{} KB", ((b / KB).round() as u64).max(1))
    } else if b < KB * KB * KB {
        format!("{:.1} MB", b / (KB * KB))
    } else {
        format!("{:.1} GB", b / (KB * KB * KB))
    }
}

// ---- Sorting and searching ----

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SortKey {
    #[default]
    Name,
    Date,
    Size,
    Kind,
}

impl SortKey {
    pub fn parse(text: &str) -> Option<SortKey> {
        match text {
            "name" => Some(SortKey::Name),
            "date" => Some(SortKey::Date),
            "size" => Some(SortKey::Size),
            "kind" => Some(SortKey::Kind),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            SortKey::Name => "name",
            SortKey::Date => "date",
            SortKey::Size => "size",
            SortKey::Kind => "kind",
        }
    }

    /// The way it first goes: newest and largest first, names from A.
    fn starts_descending(self) -> bool {
        matches!(self, SortKey::Date | SortKey::Size)
    }
}

/// How the folder shown is listed.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct Options {
    pub sort: SortKey,
    pub descending: bool,
    /// Shows only names with this in them (any case), in the folder shown.
    pub query: String,
    /// Shows dot files and Android's own folders at the root.
    pub show_hidden: bool,
}

impl Options {
    /// Sorts by `key`; picking the key it's sorted by turns the order round.
    pub(crate) fn sort_by(&mut self, key: SortKey) {
        if self.sort == key {
            self.descending = !self.descending;
        } else {
            self.sort = key;
            self.descending = key.starts_descending();
        }
    }
}

/// Compares names the way people count: `IMG_2` before `IMG_10`, any case.
pub(crate) fn natural_cmp(a: &str, b: &str) -> Order {
    fn digits(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) -> String {
        let mut out = String::new();
        while let Some(c) = chars.peek().copied().filter(char::is_ascii_digit) {
            out.push(c);
            chars.next();
        }
        out
    }
    let (low_a, low_b) = (a.to_lowercase(), b.to_lowercase());
    let (mut x, mut y) = (low_a.chars().peekable(), low_b.chars().peekable());
    loop {
        match (x.peek().copied(), y.peek().copied()) {
            (None, None) => return a.cmp(b),
            (None, Some(_)) => return Order::Less,
            (Some(_), None) => return Order::Greater,
            (Some(c), Some(d)) if c.is_ascii_digit() && d.is_ascii_digit() => {
                let (m, n) = (digits(&mut x), digits(&mut y));
                let (tm, tn) = (m.trim_start_matches('0'), n.trim_start_matches('0'));
                let order =
                    tm.len().cmp(&tn.len()).then_with(|| tm.cmp(tn)).then_with(|| m.len().cmp(&n.len()));
                if order != Order::Equal {
                    return order;
                }
            }
            (Some(c), Some(d)) => {
                if c != d {
                    return c.cmp(&d);
                }
                x.next();
                y.next();
            }
        }
    }
}

/// Folders first, whichever way the rest goes; equals by name.
pub(crate) fn compare(a: &StorageEntry, b: &StorageEntry, sort: SortKey, descending: bool) -> Order {
    b.is_dir.cmp(&a.is_dir).then_with(|| {
        let by = match sort {
            SortKey::Name => natural_cmp(&a.name, &b.name),
            SortKey::Date => a.modified.cmp(&b.modified),
            SortKey::Size => a.size.cmp(&b.size),
            SortKey::Kind => kind_of(&a.name, a.is_dir)
                .cmp(&kind_of(&b.name, b.is_dir))
                .then_with(|| extension(&a.name).cmp(&extension(&b.name))),
        };
        let by = if descending { by.reverse() } else { by };
        by.then_with(|| natural_cmp(&a.name, &b.name))
    })
}

/// Whether the entry stays out of sight while hidden files aren't shown.
pub(crate) fn is_hidden(folder: &str, entry: &StorageEntry) -> bool {
    entry.name.starts_with('.')
        || (folder.is_empty()
            && entry.is_dir
            && SYSTEM_FOLDERS.iter().any(|s| s.eq_ignore_ascii_case(&entry.name)))
}

pub(crate) fn matches_query(name: &str, query: &str) -> bool {
    let query = query.trim();
    query.is_empty() || name.to_lowercase().contains(&query.to_lowercase())
}

/// The folder's entries as shown, in order.
pub(crate) fn shown_entries<'a>(
    folder: &str,
    entries: &'a [StorageEntry],
    options: &Options,
) -> Vec<&'a StorageEntry> {
    let mut shown: Vec<&StorageEntry> = entries
        .iter()
        .filter(|e| options.show_hidden || !is_hidden(folder, e))
        .filter(|e| matches_query(&e.name, &options.query))
        .collect();
    shown.sort_by(|a, b| compare(a, b, options.sort, options.descending));
    shown
}

/// One row of the list.
pub(crate) fn row(folder: &str, entry: &StorageEntry) -> Value {
    let file = !entry.is_dir;
    json!({
        "name": entry.name,
        "path": join(folder, &entry.name),
        "isDir": entry.is_dir,
        "kind": kind_of(&entry.name, entry.is_dir).as_str(),
        "size": entry.size,
        "sizeText": if file { size_text(entry.size) } else { String::new() },
        "modified": entry.modified,
        "media": file && is_media(&entry.name),
        "runsCode": file && runs_code(&entry.name),
    })
}

/// The phone's storage, then each known folder it has at its root.
pub(crate) fn places(root: &[StorageEntry]) -> Value {
    let mut out = vec![json!({ "name": "", "path": "" })];
    for place in PLACES {
        if let Some(e) = root.iter().find(|e| e.is_dir && e.name.eq_ignore_ascii_case(place)) {
            out.push(json!({ "name": e.name, "path": e.name }));
        }
    }
    Value::Array(out)
}

// ---- Names ----

/// Why a name can't be given.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NameProblem {
    Empty,
    /// Has `/`, `\` or a control character, is `.` or `..`, or is too long.
    Invalid,
    /// Something in the folder has it (any case).
    Taken,
}

/// The name to give, trimmed, or why it can't be: `current` is the entry
/// being renamed, which may keep its name or change only its case.
pub(crate) fn check_name(
    name: &str,
    entries: &[StorageEntry],
    current: Option<&str>,
) -> Result<String, NameProblem> {
    let name = name.trim();
    if name.is_empty() {
        return Err(NameProblem::Empty);
    }
    if !nectarlink_core::is_valid_storage_name(name) {
        return Err(NameProblem::Invalid);
    }
    let lower = name.to_lowercase();
    let renaming_itself = current.is_some_and(|c| c.to_lowercase() == lower);
    if !renaming_itself && entries.iter().any(|e| e.name.to_lowercase() == lower) {
        return Err(NameProblem::Taken);
    }
    Ok(name.to_owned())
}

/// `name`, or `name (2)`, `name (3)` and so on: the first one `taken` says is free.
pub(crate) fn free_name(name: &str, taken: impl Fn(&str) -> bool) -> String {
    if !taken(name) {
        return name.to_owned();
    }
    let (stem, ext) = match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() && !ext.is_empty() => (stem, Some(ext)),
        _ => (name, None),
    };
    let numbered = |n: u128| match ext {
        Some(ext) => format!("{stem} ({n}).{ext}"),
        None => format!("{stem} ({n})"),
    };
    for n in 2..10_000 {
        let candidate = numbered(n);
        if !taken(&candidate) {
            return candidate;
        }
    }
    // Never a name that's taken: the caller writes over what it gets.
    numbered(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos()))
}

/// A name for a phone file on this PC: the phone allows names Windows doesn't.
pub(crate) fn local_name(name: &str) -> String {
    nectarlink_core::storable_name(&nectarlink_core::safe_file_name(name))
}

// ---- Paths typed in the path bar ----

/// What phones call their storage's root, as a path starts with it.
const ROOT_NAMES: [&[&str]; 4] =
    [&["storage", "emulated", "*"], &["storage", "self", "primary"], &["sdcard"], &["mnt", "sdcard"]];

/// A path typed or pasted in the path bar, as a folder of the phone's
/// storage ("" for its root): `\` reads as `/`, quotes around it and the
/// phone's own names for its storage (`/storage/emulated/0`, `/sdcard`) go,
/// and so do empty parts. `None` when what's left can't be a path.
pub(crate) fn typed_path(text: &str) -> Option<String> {
    let text = text.trim();
    let text = text
        .strip_prefix('"')
        .and_then(|t| t.strip_suffix('"'))
        .or_else(|| text.strip_prefix('\'').and_then(|t| t.strip_suffix('\'')))
        .unwrap_or(text)
        .replace('\\', "/");
    let parts: Vec<&str> = text.split('/').filter(|p| !p.is_empty()).collect();
    let path = parts[storage_root_len(&parts)..].join("/");
    nectarlink_core::is_valid_storage_dir_path(&path).then_some(path)
}

/// How many of a path's `parts` are the phone's own name for its storage's
/// root (`storage/emulated/0`, `sdcard`): 0 when it doesn't start with one.
/// Folder sync takes them off too (#1166).
pub(crate) fn storage_root_len(parts: &[&str]) -> usize {
    ROOT_NAMES
        .iter()
        .find(|root| {
            parts.len() >= root.len()
                && root.iter().zip(parts).all(|(want, part)| {
                    if *want == "*" {
                        !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit())
                    } else {
                        part.eq_ignore_ascii_case(want)
                    }
                })
        })
        .map_or(0, |root| root.len())
}

/// The folder at `path` as the path bar shows it: from `/`, the storage's root.
pub(crate) fn shown_path(path: &str) -> String {
    format!("/{path}")
}

// ---- State ----

#[derive(Debug, Default)]
struct Folder {
    status: Status,
    /// The folder shown, relative to the phone's storage ("" for its root).
    path: String,
    entries: Vec<StorageEntry>,
    /// Bumped on each listing asked for, so a slow answer isn't shown late.
    visit: u64,
    /// Listed again while what's there stays shown.
    refreshing: bool,
}

/// What a job does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JobKind {
    Open,
    Save,
    Upload,
    Delete,
    Rename,
    NewFolder,
    Move,
    /// Brings files and folders over to drag them onto the PC.
    Drag,
}

impl JobKind {
    pub fn as_str(self) -> &'static str {
        match self {
            JobKind::Open => "open",
            JobKind::Save => "save",
            JobKind::Upload => "upload",
            JobKind::Delete => "delete",
            JobKind::Rename => "rename",
            JobKind::NewFolder => "newFolder",
            JobKind::Move => "move",
            JobKind::Drag => "drag",
        }
    }
}

#[derive(Debug)]
struct Job {
    token: u64,
    kind: JobKind,
    /// The one file or folder it's for ("" for several).
    name: String,
    files: usize,
    files_done: usize,
    bytes: u64,
    bytes_done: u64,
    stop: Arc<AtomicBool>,
    shown_at: Instant,
}

/// Files and folders brought over to drag onto the PC.
#[derive(Debug, Clone, PartialEq)]
struct Dragged {
    device: DeviceId,
    /// The phone's paths, each with its size and date when it came, sorted.
    picked: Vec<(String, u64, i64)>,
    /// What the drag carries: their copies here.
    copies: Vec<PathBuf>,
}

#[derive(Debug, Default)]
struct State {
    device: Option<DeviceId>,
    /// Bumped when another phone is opened, so late answers are dropped.
    generation: u64,
    connected: bool,
    /// Whether the Files view is on screen: changes on the phone refresh it
    /// only then (it lists the folder again as it comes back).
    shown: bool,
    folder: Folder,
    /// The phone's root, for the places.
    root: Vec<StorageEntry>,
    options: Options,
    /// The folder's rows as QML reads them, and how many are hidden.
    rows: Arc<String>,
    shown_count: usize,
    hidden_count: usize,
    job: Option<Job>,
    last_job: u64,
    /// Files the phone has no trash for, waiting to be deleted for good or kept.
    untrashable: Vec<String>,
    /// Why the path typed in the path bar wasn't opened ("" for nothing to say).
    path_problem: String,
    /// Bumped by each path typed and by opening another folder, so the answer
    /// to a path typed earlier neither opens it nor says it's missing.
    typed: u64,
    /// Copies Open brought over in this run: (phone, path) -> (size, modified, copy).
    opened: HashMap<(DeviceId, String), (u64, i64, PathBuf)>,
    /// Loaded thumbnail `file:` URLs for the folder shown: path -> (size, modified, url).
    thumbs: HashMap<String, (u64, i64, String)>,
    /// Bumped whenever `thumbs` changes, so delegates update without resetting the list.
    thumb_revision: u64,
    /// What's here to drag out, for the phone shown.
    dragged: Option<Dragged>,
    /// Rows currently visible in the Files view that still want a thumbnail.
    wanted_thumbs: HashMap<String, ThumbKey>,
    /// Disk lookups not yet registered with the phone scheduler.
    checking_thumbs: HashSet<(u64, ThumbKey)>,
    /// Subset of `wanted_thumbs` registered as active waiters in `storage_thumbs`.
    active_thumb_keys: HashMap<String, ThumbKey>,
    /// Keys that produced no thumbnail on the phone in this session.
    failed_thumbs: HashSet<ThumbKey>,
}

impl State {
    fn wants_thumb(&self, generation: u64, visit: u64, key: &ThumbKey) -> bool {
        self.shown
            && self.generation == generation
            && self.folder.visit == visit
            && self.wanted_thumbs.get(&key.path) == Some(key)
    }

    /// A path was typed: its number, which answers to earlier ones no longer match.
    fn ask_typed(&mut self) -> u64 {
        self.typed = self.typed.wrapping_add(1);
        self.typed
    }

    /// Another folder is being opened (a refresh of the one shown isn't):
    /// a path typed before it is no longer wanted.
    fn navigated(&mut self, path: &str, quiet: bool) {
        if !(quiet && self.folder.path == path) {
            self.typed = self.typed.wrapping_add(1);
        }
    }

    /// Whether the answer to path `typed` asked on `generation` still counts.
    fn typed_still_wanted(&self, generation: u64, typed: u64) -> bool {
        self.generation == generation && self.typed == typed
    }

    /// Lists the folder shown again from what's known.
    fn relist(&mut self) {
        let shown = shown_entries(&self.folder.path, &self.folder.entries, &self.options);
        self.shown_count = shown.len();
        self.hidden_count = if self.options.show_hidden {
            0
        } else {
            self.folder.entries.iter().filter(|e| is_hidden(&self.folder.path, e)).count()
        };
        self.rows =
            Arc::new(Value::Array(shown.iter().map(|e| row(&self.folder.path, e)).collect()).to_string());
    }

    /// The entry at `path` in the folder shown.
    fn find(&self, path: &str) -> Option<&StorageEntry> {
        self.folder.entries.iter().find(|e| join(&self.folder.path, &e.name) == path)
    }

    /// Starts a job: its number and stop flag, or `None` while another runs.
    fn begin_job(&mut self, kind: JobKind, name: String) -> Option<(u64, Arc<AtomicBool>)> {
        if self.job.is_some() {
            return None;
        }
        self.last_job += 1;
        let stop = Arc::new(AtomicBool::new(false));
        self.job = Some(Job {
            token: self.last_job,
            kind,
            name,
            files: 0,
            files_done: 0,
            bytes: 0,
            bytes_done: 0,
            stop: stop.clone(),
            shown_at: Instant::now(),
        });
        Some((self.last_job, stop))
    }

    fn job_mut(&mut self, token: u64) -> Option<&mut Job> {
        self.job.as_mut().filter(|j| j.token == token)
    }

    /// Counts what job `token` did; whether it's time to show it.
    fn advance(&mut self, token: u64, files: usize, bytes: u64, now: Instant) -> bool {
        let Some(job) = self.job_mut(token) else { return false };
        job.files_done += files;
        job.bytes_done = job.bytes_done.saturating_add(bytes);
        if now.duration_since(job.shown_at) >= PROGRESS_EVERY || (files > 0 && job.files_done >= job.files) {
            job.shown_at = now;
            return true;
        }
        false
    }

    /// The copies to drag for `paths` (in the folder shown), when they're
    /// here and the phone's files haven't changed since they came.
    fn drag_copies(&self, paths: &[String], exists: impl Fn(&Path) -> bool) -> Option<Vec<PathBuf>> {
        let dragged = self.dragged.as_ref().filter(|d| Some(d.device) == self.device)?;
        let mut wanted: Vec<&str> = paths.iter().map(String::as_str).collect();
        wanted.sort_unstable();
        wanted.dedup();
        let same = wanted.len() == dragged.picked.len()
            && wanted.iter().zip(&dragged.picked).all(|(path, (was, size, modified))| {
                *path == was
                    && self.find(path).is_some_and(|e| {
                        e.size == *size && storage_thumbs::normalize_mtime(e.modified) == *modified
                    })
            });
        (same && !dragged.copies.is_empty() && dragged.copies.iter().all(|c| exists(c.as_path())))
            .then(|| dragged.copies.clone())
    }

    /// Ends job `token`: whether it was the one running.
    fn finish_job(&mut self, token: u64) -> bool {
        if self.job.as_ref().is_some_and(|j| j.token == token) {
            self.job = None;
            return true;
        }
        false
    }
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn state<T>(f: impl FnOnce(&mut State) -> T) -> T {
    f(STATE.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default())
}

/// A system drag out of the list is under way (its own event loop runs):
/// the list hears of changes when it ends, so no row it started from goes
/// meanwhile.
static DRAGGING: AtomicBool = AtomicBool::new(false);
static MISSED: AtomicBool = AtomicBool::new(false);

fn changed() {
    if DRAGGING.load(Ordering::Acquire) {
        MISSED.store(true, Ordering::Release);
        return;
    }
    core_host::host().hub.changed(Changes::PHONE_FILES);
}

/// A system drag out of the list started (`true`) or ended.
pub fn set_dragging(on: bool) {
    DRAGGING.store(on, Ordering::Release);
    if !on && MISSED.swap(false, Ordering::AcqRel) {
        changed();
    }
}

fn show_message(text: String) {
    crate::bridge::app::show_message(text);
}

/// What the Files view shows.
#[derive(Debug, Clone, PartialEq)]
pub struct View {
    pub device: Option<DeviceId>,
    pub status: Status,
    pub refreshing: bool,
    pub connected: bool,
    pub can_write: bool,
    pub folder: String,
    pub crumbs: Value,
    pub places: Value,
    pub rows: Arc<String>,
    pub shown: usize,
    pub total: usize,
    pub hidden: usize,
    pub sort: SortKey,
    pub descending: bool,
    pub query: String,
    pub show_hidden: bool,
    pub job: Option<JobKind>,
    pub job_name: String,
    pub job_files: usize,
    pub job_files_done: usize,
    pub job_bytes: u64,
    pub job_bytes_done: u64,
    pub untrashable: usize,
    pub path_problem: String,
    pub thumb_revision: u64,
    /// The phone's paths whose copies are here to drag out.
    pub drag_ready: Vec<String>,
}

pub fn view() -> View {
    let device = state(|s| s.device);
    // The phone says what it allows as it connects: asked each time, as Settings does.
    let can_write = device
        .zip(core_host::node())
        .is_some_and(|(d, node)| node.peer_offers(d, nectarlink_core::STORAGE_WRITE));
    state(|s| View {
        device: s.device,
        status: s.folder.status,
        refreshing: s.folder.refreshing,
        connected: s.connected,
        can_write,
        folder: s.folder.path.clone(),
        crumbs: crumbs(&s.folder.path),
        places: places(&s.root),
        rows: s.rows.clone(),
        shown: s.shown_count,
        total: s.folder.entries.len(),
        hidden: s.hidden_count,
        sort: s.options.sort,
        descending: s.options.descending,
        query: s.options.query.clone(),
        show_hidden: s.options.show_hidden,
        job: s.job.as_ref().map(|j| j.kind),
        job_name: s.job.as_ref().map(|j| j.name.clone()).unwrap_or_default(),
        job_files: s.job.as_ref().map_or(0, |j| j.files),
        job_files_done: s.job.as_ref().map_or(0, |j| j.files_done),
        job_bytes: s.job.as_ref().map_or(0, |j| j.bytes),
        job_bytes_done: s.job.as_ref().map_or(0, |j| j.bytes_done),
        untrashable: s.untrashable.len(),
        path_problem: s.path_problem.clone(),
        thumb_revision: s.thumb_revision,
        drag_ready: s
            .dragged
            .as_ref()
            .filter(|d| Some(d.device) == s.device)
            .map(|d| d.picked.iter().map(|(path, _, _)| path.clone()).collect())
            .unwrap_or_default(),
    })
}

fn is_online(device: DeviceId) -> bool {
    core_host::host()
        .hub
        .read(|s| s.devices.iter().any(|d| d.id == device && matches!(d.link, LinkState::Online { .. })))
}

/// Why something didn't work, in a sentence.
fn why(error: &Error) -> String {
    match error {
        Error::Denied => tr!("PhoneFiles", "The phone doesn't share its files with this PC."),
        Error::Offline | Error::NotPaired | Error::Timeout => tr!("PhoneFiles", "The phone isn't connected."),
        Error::NotFound => tr!("PhoneFiles", "That's gone from the phone."),
        Error::Unsupported => tr!("PhoneFiles", "The phone doesn't let this PC change its files."),
        Error::Io(_) => tr!("PhoneFiles", "This PC couldn't write the file."),
        _ => tr!("PhoneFiles", "The phone couldn't do that."),
    }
}

// ---- Browsing ----

/// Shows the phone's files: its root the first time, the folder shown again
/// after that.
pub fn open(device: DeviceId) {
    let connected = is_online(device);
    let (fresh, cancelled) = state(|s| {
        s.shown = true;
        if s.device == Some(device) {
            s.connected = connected;
            return (false, Vec::new());
        }
        if let Some(job) = &s.job {
            job.stop.store(true, Ordering::Relaxed);
        }
        let cancelled: Vec<ThumbKey> = s.active_thumb_keys.drain().map(|(_, k)| k).collect();
        let thumb_revision = s.thumb_revision.wrapping_add(1);
        *s = State {
            device: Some(device),
            generation: s.generation.wrapping_add(1),
            connected,
            shown: true,
            options: Options { query: String::new(), ..s.options.clone() },
            last_job: s.last_job,
            opened: std::mem::take(&mut s.opened),
            thumb_revision,
            ..State::default()
        };
        s.relist();
        (true, cancelled)
    });
    for key in cancelled {
        storage_thumbs::cancel(&key);
    }
    if fresh {
        list(String::new(), false);
    } else {
        reload();
    }
}

/// The Files view left the screen.
pub fn hide() {
    let cancelled = state(|s| {
        s.shown = false;
        s.active_thumb_keys.drain().map(|(_, k)| k).collect::<Vec<_>>()
    });
    for key in cancelled {
        storage_thumbs::cancel(&key);
    }
}

/// Lists a folder of the phone ("" for its root).
pub fn open_folder(path: String) {
    list(path, false);
}

/// Lists the folder shown again, keeping it shown meanwhile.
pub fn refresh() {
    reload();
}

fn reload() {
    let (path, quiet) = state(|s| (s.folder.path.clone(), s.folder.status == Status::Ready));
    list(path, quiet);
}

fn list(path: String, quiet: bool) {
    let Some((device, generation, visit)) = begin_listing(&path, quiet) else { return };
    changed();
    let Some(node) = core_host::node() else {
        listed(generation, visit, &path, Err(Error::Offline));
        return;
    };
    core_host::spawn(async move {
        let result = node.storage_list(device, path.clone()).await;
        listed(generation, visit, &path, result);
    });
}

/// Shows `path` as being listed: the phone, the generation and the visit
/// its answer is for.
fn begin_listing(path: &str, quiet: bool) -> Option<(DeviceId, u64, u64)> {
    if !nectarlink_core::is_valid_storage_dir_path(path) {
        return None;
    }
    let (result, cancelled) = state(|s| {
        let Some(device) = s.device else { return (None, Vec::new()) };
        s.path_problem.clear();
        s.folder.visit += 1;
        s.navigated(path, quiet);
        let mut cancelled = Vec::new();
        if quiet && s.folder.path == path {
            s.folder.refreshing = true;
        } else {
            if s.folder.path != path {
                s.options.query.clear();
                s.untrashable.clear();
                s.thumbs.clear();
                s.wanted_thumbs.clear();
                cancelled = s.active_thumb_keys.drain().map(|(_, k)| k).collect();
                s.thumb_revision = s.thumb_revision.wrapping_add(1);
            }
            s.folder = Folder {
                status: Status::Loading,
                path: path.to_owned(),
                visit: s.folder.visit,
                ..Folder::default()
            };
            s.relist();
        }
        (Some((device, s.generation, s.folder.visit)), cancelled)
    });
    for key in cancelled {
        storage_thumbs::cancel(&key);
    }
    result
}

/// Opens a folder typed or pasted in the path bar: "" when it's asked for,
/// or why it can't be a path. The phone is asked first, so a folder it
/// hasn't got leaves the one shown and says so in [`View::path_problem`].
pub fn go_to_path(text: String) -> String {
    let Some(path) = typed_path(&text) else {
        return tr!("PhoneFiles", "That isn't a path on the phone. Try one like /DCIM/Camera.");
    };
    let Some((device, generation, typed, current)) = state(|s| {
        s.path_problem.clear();
        let typed = s.ask_typed();
        Some((s.device?, s.generation, typed, s.folder.path.clone()))
    }) else {
        return String::new();
    };
    changed();
    if path == current {
        reload();
        return String::new();
    }
    let Some(node) = core_host::node() else { return why(&Error::Offline) };
    core_host::spawn(async move {
        let result = node.storage_list(device, path.clone()).await;
        // Another phone, another path typed or another folder opened since.
        if !state(|s| s.typed_still_wanted(generation, typed)) {
            return;
        }
        match result {
            Ok(entries) => {
                if let Some((_, generation, visit)) = begin_listing(&path, false) {
                    listed(generation, visit, &path, Ok(entries));
                }
            }
            Err(e) => {
                tracing::debug!(error = %e, "can't open the path typed");
                let problem = match e {
                    Error::NotFound => {
                        tr!("PhoneFiles", "There's no folder at %1 on the phone.", shown_path(&path))
                    }
                    other => why(&other),
                };
                state(|s| {
                    if s.typed_still_wanted(generation, typed) {
                        s.path_problem = problem;
                    }
                });
                changed();
            }
        }
    });
    String::new()
}

/// The path bar was left or typed in again: what it said goes.
pub fn clear_path_problem() {
    let had = state(|s| !std::mem::take(&mut s.path_problem).is_empty());
    if had {
        changed();
    }
}

fn listed(generation: u64, visit: u64, path: &str, result: Result<Vec<StorageEntry>, Error>) {
    let mut gone = false;
    let applied = state(|s| {
        if s.generation != generation || s.folder.visit != visit {
            return false;
        }
        let quiet = s.folder.refreshing;
        s.folder.refreshing = false;
        match result {
            Ok(entries) => {
                if path.is_empty() {
                    s.root = entries.clone();
                }
                // Drop cached thumbnail URLs for entries that left or changed size/mtime.
                let fresh_meta: HashMap<String, (u64, i64)> = entries
                    .iter()
                    .map(|e| (join(path, &e.name), (e.size, storage_thumbs::normalize_mtime(e.modified))))
                    .collect();
                let before_thumbs = s.thumbs.len();
                s.thumbs.retain(|p, (sz, mt, _)| fresh_meta.get(p) == Some(&(*sz, *mt)));
                if s.thumbs.len() != before_thumbs {
                    s.thumb_revision = s.thumb_revision.wrapping_add(1);
                }
                s.folder.entries = entries;
                s.folder.status = Status::Ready;
                s.connected = true;
            }
            Err(e) => {
                tracing::debug!(error = %e, "can't list the phone's folder");
                if matches!(e, Error::Offline | Error::NotPaired | Error::Timeout) {
                    s.connected = false;
                }
                if quiet && matches!(e, Error::NotFound) && !path.is_empty() {
                    // The folder shown was deleted on the phone: on to the one above it.
                    gone = true;
                } else if !quiet {
                    s.folder.status = Status::of(&e);
                }
            }
        }
        s.relist();
        true
    });
    if !applied {
        return;
    }
    changed();
    if gone {
        let above = path.rsplit_once('/').map(|(above, _)| above.to_owned()).unwrap_or_default();
        list(above, false);
    }
}

/// Sorts by `key` ("name", "date", "size" or "kind"); the same key again
/// turns the order round.
pub fn set_sort(key: &str) {
    let Some(key) = SortKey::parse(key) else { return };
    state(|s| {
        s.options.sort_by(key);
        s.relist();
    });
    changed();
}

/// Shows only the names in the folder with `query` in them.
pub fn set_query(query: String) {
    let differs = state(|s| {
        if s.options.query == query {
            return false;
        }
        s.options.query = query;
        s.relist();
        true
    });
    if differs {
        changed();
    }
}

pub fn set_show_hidden(show: bool) {
    state(|s| {
        s.options.show_hidden = show;
        s.relist();
    });
    changed();
}

pub fn on_event(event: &NodeEvent) {
    let device = state(|s| s.device);
    match event {
        NodeEvent::LinkChanged { device: d, link } => match link {
            LinkState::Online { .. } if Some(*d) == device => {
                let (back, shown) = state(|s| (!std::mem::replace(&mut s.connected, true), s.shown));
                if back {
                    changed();
                    if shown {
                        reload();
                    }
                }
                if storage_thumbs::link_allows_fetch(link, None) {
                    if shown {
                        retry_wanted_thumbs();
                    }
                } else {
                    cancel_active_thumbs();
                }
            }
            LinkState::Offline { .. } => {
                if Some(*d) == device {
                    let went = state(|s| std::mem::replace(&mut s.connected, false));
                    cancel_active_thumbs();
                    if went {
                        changed();
                    }
                }
                if crate::settings::clear_photo_thumbnails_on_disconnect() {
                    storage_thumbs::clear_device_cache(*d);
                    if Some(*d) == device {
                        state(|s| {
                            s.thumbs.clear();
                            s.thumb_revision = s.thumb_revision.wrapping_add(1);
                        });
                        changed();
                    }
                }
            }
            LinkState::Connecting | LinkState::Online { .. } => {}
        },
        NodeEvent::Proximity { device: d, view } if Some(*d) == device => {
            if view.as_ref().is_some_and(|p| p.state == nectarlink_core::ProximityState::Away) {
                cancel_active_thumbs();
            } else if state(|s| s.shown) {
                retry_wanted_thumbs();
            }
        }
        NodeEvent::Capabilities(matrix) if Some(matrix.device) == device => {
            if state(|s| s.shown) {
                retry_wanted_thumbs();
            }
        }
        NodeEvent::StorageChanged { device: d, path } if Some(*d) == device => {
            let refresh = state(|s| s.shown && s.folder.path == *path && s.folder.status == Status::Ready);
            if refresh {
                reload();
            }
        }
        NodeEvent::DeviceRemoved(d) => {
            storage_thumbs::clear_device_cache(*d);
            if Some(*d) == device {
                let cancelled = state(|s| {
                    if let Some(job) = &s.job {
                        job.stop.store(true, Ordering::Relaxed);
                    }
                    let cancelled: Vec<ThumbKey> = s.active_thumb_keys.drain().map(|(_, k)| k).collect();
                    let thumb_revision = s.thumb_revision.wrapping_add(1);
                    *s = State {
                        generation: s.generation.wrapping_add(1),
                        options: s.options.clone(),
                        last_job: s.last_job,
                        thumb_revision,
                        ..State::default()
                    };
                    s.relist();
                    cancelled
                });
                for key in cancelled {
                    storage_thumbs::cancel(&key);
                }
                changed();
            }
        }
        _ => {}
    }
}

// ---- Thumbnails ----

/// Returns the loaded `file:` URL for `path` in the current folder, or `""`.
pub fn thumb_for(path: &str) -> String {
    state(|s| s.thumbs.get(path).map(|(_, _, url)| url.clone()).unwrap_or_default())
}

/// Requests a thumbnail for a visible row at `path`. Returns its `file:` URL
/// immediately when already loaded; otherwise queues a coalesced fetch
/// (up to 4 in flight per phone, skipped while relayed/away or unsupported) and
/// bumps `thumb_revision` once ready.
pub fn need_thumb(path: String) -> String {
    enum Prep {
        Ready(String),
        Skip,
        Fetch(u64, u64, ThumbKey),
    }
    let prep = state(|s| {
        if let Some((_, _, url)) = s.thumbs.get(&path) {
            return Prep::Ready(url.clone());
        }
        let Some(device) = s.device else { return Prep::Skip };
        let Some(entry) = s.find(&path) else { return Prep::Skip };
        if !is_thumbnailable(&entry.name, entry.is_dir) {
            return Prep::Skip;
        }
        let key = ThumbKey::new(device, path.clone(), entry.size, entry.modified);
        if s.failed_thumbs.contains(&key) {
            return Prep::Skip;
        }
        s.wanted_thumbs.insert(path.clone(), key.clone());
        Prep::Fetch(s.generation, s.folder.visit, key)
    });
    let (generation, visit, key) = match prep {
        Prep::Ready(url) => return url,
        Prep::Skip => return String::new(),
        Prep::Fetch(g, v, k) => (g, v, k),
    };
    request_thumb(generation, visit, key);
    String::new()
}

fn request_thumb(generation: u64, visit: u64, key: ThumbKey) {
    // The disk index has one lock. Don't occupy the blocking pool waiting for it.
    static DISK: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);
    if !state(|s| {
        s.wants_thumb(generation, visit, &key)
            && s.active_thumb_keys.get(&key.path) != Some(&key)
            && s.checking_thumbs.insert((visit, key.clone()))
    }) {
        return;
    }
    core_host::spawn(async move {
        let _permit = DISK.acquire().await.expect("thumbnail lookup stays open");
        let _ = tokio::task::spawn_blocking(move || check_thumb(generation, visit, key)).await;
    });
}

fn check_thumb(generation: u64, visit: u64, key: ThumbKey) {
    let lookup = (visit, key.clone());
    if !state(|s| {
        if s.generation != generation {
            return false;
        }
        if !s.wants_thumb(generation, visit, &key) || !s.checking_thumbs.contains(&lookup) {
            s.checking_thumbs.remove(&lookup);
            return false;
        }
        true
    }) {
        return;
    }
    let on_done: storage_thumbs::ThumbCallback = Arc::new(move |done_key, saved| {
        thumb_arrived(generation, visit, done_key, saved);
    });
    let result = storage_thumbs::request(key.clone(), on_done);
    let current = state(|s| s.generation == generation && s.checking_thumbs.contains(&lookup));
    match result {
        storage_thumbs::RequestResult::Hit(path) if current => {
            thumb_arrived(generation, visit, key, Some(path))
        }
        storage_thumbs::RequestResult::Scheduled => {
            let (keep, old) = state(|s| {
                if !current || !s.wants_thumb(generation, visit, &key) {
                    return (false, None);
                }
                (true, s.active_thumb_keys.insert(key.path.clone(), key.clone()))
            });
            if !keep {
                storage_thumbs::cancel(&key);
            } else if let Some(old_key) = old
                && old_key != key
            {
                storage_thumbs::cancel(&old_key);
            }
        }
        _ => {}
    }
    state(|s| {
        if s.generation == generation {
            s.checking_thumbs.remove(&lookup);
        }
    });
}

/// Cancels any queued or in-flight thumbnail request for a row leaving the view.
pub fn drop_thumb(path: &str) {
    let cancel_key = state(|s| {
        s.wanted_thumbs.remove(path);
        s.active_thumb_keys.remove(path)
    });
    if let Some(key) = cancel_key {
        storage_thumbs::cancel(&key);
    }
}

pub fn clear_thumbnails(device: Option<DeviceId>) {
    if let Some(device) = device {
        storage_thumbs::clear_device_cache(device);
    } else {
        storage_thumbs::clear_all();
    }
    if state(|s| {
        if device.is_some() && device != s.device {
            return false;
        }
        s.active_thumb_keys.clear();
        s.checking_thumbs.clear();
        s.thumbs.clear();
        s.thumb_revision = s.thumb_revision.wrapping_add(1);
        true
    }) {
        changed();
    }
}

fn cancel_active_thumbs() {
    let keys: Vec<ThumbKey> = state(|s| s.active_thumb_keys.drain().map(|(_, k)| k).collect());
    for key in keys {
        storage_thumbs::cancel(&key);
    }
}

fn retry_wanted_thumbs() {
    let pending: Vec<(u64, u64, ThumbKey)> = state(|s| {
        let Some(device) = s.device else { return Vec::new() };
        if !s.shown {
            return Vec::new();
        }
        s.wanted_thumbs
            .iter()
            .filter(|(p, k)| {
                k.device == device
                    && !s.thumbs.contains_key(*p)
                    && !s.active_thumb_keys.contains_key(*p)
                    && !s.failed_thumbs.contains(*k)
            })
            .map(|(_, k)| (s.generation, s.folder.visit, k.clone()))
            .collect()
    });
    for (generation, visit, key) in pending {
        if !storage_thumbs::can_fetch_from(key.device) {
            break;
        }
        request_thumb(generation, visit, key);
    }
}

fn thumb_arrived(generation: u64, visit: u64, key: ThumbKey, saved: Option<PathBuf>) {
    let updated = state(|s| {
        if !s.wants_thumb(generation, visit, &key) {
            return false;
        }
        if s.active_thumb_keys.get(&key.path) == Some(&key) {
            s.active_thumb_keys.remove(&key.path);
        }
        match saved {
            Some(disk_path) => {
                s.wanted_thumbs.remove(&key.path);
                let url = crate::icons::file_url(&disk_path);
                s.thumbs.insert(key.path, (key.size, key.mtime, url));
                s.thumb_revision = s.thumb_revision.wrapping_add(1);
                true
            }
            None => {
                s.wanted_thumbs.remove(&key.path);
                s.failed_thumbs.insert(key);
                false
            }
        }
    });
    if updated {
        changed();
    }
}

// ---- Jobs ----

/// How a job ended early.
#[derive(Debug)]
enum Failed {
    /// Stop was pressed.
    Stopped,
    Error(Error),
}

impl From<Error> for Failed {
    fn from(e: Error) -> Self {
        Failed::Error(e)
    }
}

impl From<std::io::Error> for Failed {
    fn from(e: std::io::Error) -> Self {
        Failed::Error(Error::Io(e))
    }
}

/// Whether `error` means the phone went away, so going on is pointless.
fn lost(error: &Error) -> bool {
    matches!(error, Error::Offline | Error::NotPaired | Error::Timeout)
}

fn begin(kind: JobKind, name: String) -> Option<(DeviceId, Node, u64, Arc<AtomicBool>)> {
    let node = core_host::node()?;
    let (device, token, stop) = state(|s| {
        let device = s.device.filter(|_| s.connected)?;
        let (token, stop) = s.begin_job(kind, name)?;
        Some((device, token, stop))
    })?;
    changed();
    Some((device, node, token, stop))
}

fn set_totals(token: u64, files: usize, bytes: u64) {
    state(|s| {
        if let Some(job) = s.job_mut(token) {
            job.files = files;
            job.bytes = bytes;
        }
    });
    changed();
}

fn advance(token: u64, files: usize, bytes: u64) {
    if state(|s| s.advance(token, files, bytes, Instant::now())) {
        changed();
    }
}

fn finish(token: u64) {
    if state(|s| s.finish_job(token)) {
        changed();
    }
}

/// Stops the job running (what's done stays done).
pub fn stop() {
    state(|s| {
        if let Some(job) = &s.job {
            job.stop.store(true, Ordering::Relaxed);
        }
    });
}

/// Resolves once Stop is pressed.
async fn stopped(stop: &AtomicBool) {
    while !stop.load(Ordering::Relaxed) {
        tokio::time::sleep(Duration::from_millis(150)).await;
    }
}

/// Writes the phone's file `remote` to `dest` (which must stay inside `root`),
/// with its date and the mark a download gets. Nothing is left behind when it
/// doesn't finish.
async fn read_to_file(
    node: &Node,
    device: DeviceId,
    remote: String,
    root: &Path,
    dest: &Path,
    token: u64,
    stop: &AtomicBool,
) -> Result<(), Failed> {
    let mut created = false;
    let result: Result<(), Failed> = async {
        use tokio::io::AsyncWriteExt;

        let (meta, mut recv) = node.storage_read_stream(device, remote, 0, None).await?;
        let mut file = open_exclusive_dest(root, dest, &mut created).await?;
        let mut written = 0u64;
        while let Some(chunk) =
            recv.read_chunk(STREAM_CHUNK).await.map_err(|e| Error::Network(e.to_string()))?
        {
            if stop.load(Ordering::Relaxed) {
                return Err(Failed::Stopped);
            }
            written += chunk.len() as u64;
            if written > meta.length {
                return Err(Error::Protocol("more bytes than announced".into()).into());
            }
            file.write_all(&chunk).await?;
            advance(token, 0, chunk.len() as u64);
        }
        if written != meta.length {
            return Err(Error::Network("the file came in part".into()).into());
        }
        file.flush().await?;
        let file = file.into_std().await;
        if let Ok(ms) = u64::try_from(meta.modified) {
            let _ = file.set_modified(std::time::UNIX_EPOCH + Duration::from_millis(ms));
        }
        drop(file);
        nectarlink_core::mark_from_elsewhere(dest);
        Ok(())
    }
    .await;
    if result.is_err() && created {
        let _ = tokio::fs::remove_file(dest).await;
    }
    result
}

/// Ensures `dir` (which must be `root` or inside `root`) exists one level at a
/// time without creating or traversing any symlink or junction below `root`.
async fn ensure_dir_under(root: &Path, dir: &Path) -> std::io::Result<()> {
    let rel = dir.strip_prefix(root).map_err(|_| {
        std::io::Error::new(std::io::ErrorKind::InvalidInput, "path escapes destination folder")
    })?;
    let mut cur = root.to_path_buf();
    for component in rel.components() {
        let Component::Normal(part) = component else {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "invalid path component in destination",
            ));
        };
        cur.push(part);
        match tokio::fs::symlink_metadata(&cur).await {
            Ok(meta) => {
                if meta.file_type().is_symlink() || !meta.is_dir() {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::AlreadyExists,
                        "destination directory component is a symlink or not a directory",
                    ));
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                if let Err(create_err) = tokio::fs::create_dir(&cur).await
                    && create_err.kind() != std::io::ErrorKind::AlreadyExists
                {
                    return Err(create_err);
                }
                let meta = tokio::fs::symlink_metadata(&cur).await?;
                if meta.file_type().is_symlink() || !meta.is_dir() {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::AlreadyExists,
                        "destination directory component is a symlink or not a directory",
                    ));
                }
            }
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

async fn open_exclusive_dest(
    root: &Path,
    dest: &Path,
    created: &mut bool,
) -> std::io::Result<tokio::fs::File> {
    let Some(parent) = dest.parent() else {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "destination path has no parent directory",
        ));
    };
    ensure_dir_under(root, parent).await?;
    if let Ok(meta) = tokio::fs::symlink_metadata(dest).await
        && meta.file_type().is_symlink()
    {
        return Err(std::io::Error::new(std::io::ErrorKind::AlreadyExists, "destination path is a symlink"));
    }
    let mut opts = tokio::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(windows)]
    {
        // FILE_FLAG_OPEN_REPARSE_POINT: don't follow a dangling file symlink to
        // create its target outside the destination folder.
        const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        opts.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let file = opts.open(dest).await?;
    *created = true;
    Ok(file)
}

// ---- Open ----

/// Where Open's copies wait for their app. Emptied when the app quits.
fn open_dir() -> PathBuf {
    core_host::host().data_dir.join("cache").join("phone-files")
}

/// Opens the file at `path` (in the folder shown) in this PC's app for it,
/// from a copy brought here first; a folder opens in the list.
pub fn open_file(path: String) {
    let Some(entry) = state(|s| s.find(&path).cloned()) else { return };
    if entry.is_dir {
        open_folder(path);
        return;
    }
    if runs_code(&entry.name) {
        show_message(tr!(
            "PhoneFiles",
            "%1 could run a program on this PC, so it doesn't open from here. Save it to the PC first if you trust it.",
            entry.name
        ));
        return;
    }
    if entry.size > LARGEST_TO_OPEN {
        show_message(tr!(
            "PhoneFiles",
            "%1 is too large to open from here. Save it to the PC instead.",
            entry.name
        ));
        return;
    }
    // A copy brought over in this run opens again while the phone's file is the same.
    let copy = state(|s| {
        let (size, modified, copy) = s.opened.get(&(s.device?, path.clone()))?;
        (*size == entry.size && *modified == entry.modified && copy.exists()).then(|| copy.clone())
    });
    if let Some(copy) = copy {
        crate::transfers::open(&copy);
        return;
    }
    let Some((device, node, token, stop)) = begin(JobKind::Open, entry.name.clone()) else { return };
    set_totals(token, 1, entry.size);
    core_host::spawn(async move {
        // Fresh random folder per open so a copy left behind by an earlier run or
        // crash never collides with `create_new(true)`.
        let base = open_dir();
        let dir = base.join(drag_folder_name());
        let dest = dir.join(local_name(&entry.name));
        let result = match tokio::fs::create_dir_all(&base).await {
            Ok(()) => read_to_file(&node, device, path.clone(), &base, &dest, token, &stop).await,
            Err(e) => Err(e.into()),
        };
        finish(token);
        match result {
            Ok(()) => {
                state(|s| {
                    s.opened.insert((device, path), (entry.size, entry.modified, dest.clone()));
                });
                crate::transfers::open(&dest);
            }
            Err(failed) => {
                let _ = tokio::fs::remove_dir_all(&dir).await;
                if let Failed::Error(e) = failed {
                    tracing::debug!(error = %e, "can't bring a phone file over to open it");
                    show_message(why(&e));
                }
            }
        }
    });
}

/// Removes Open's copies and the files brought over to drag (when the app
/// quits; one still open in its app stays).
pub fn clean_up() {
    if let Some(host) = core_host::try_host() {
        let _ = std::fs::remove_dir_all(host.data_dir.join("cache").join("phone-files"));
        let _ = std::fs::remove_dir_all(drag_root_at(&host.data_dir));
    }
}

// ---- Dragging out ----

/// Where files brought over for a drag wait: a folder per drag.
fn drag_dir() -> PathBuf {
    drag_root_at(&core_host::host().data_dir)
}

/// [`drag_dir`] for the app's data folder `data_dir`.
pub(crate) fn drag_root_at(data_dir: &Path) -> PathBuf {
    data_dir.join("cache").join("phone-drag")
}

/// A new drag's own folder name: never one an earlier run (or a crash) left
/// behind, so nothing of another drag is in it.
fn drag_folder_name() -> String {
    format!("{:016x}", rand::random::<u64>())
}

/// Removes drags' folders in `root` older than [`KEEP_DRAGGED`].
fn sweep_dragged(root: &Path) {
    let Ok(entries) = std::fs::read_dir(root) else { return };
    for entry in entries.flatten() {
        let old = entry
            .metadata()
            .and_then(|m| m.modified())
            .is_ok_and(|t| t.elapsed().unwrap_or_default() > KEEP_DRAGGED);
        if old && entry.file_type().is_ok_and(|t| t.is_dir()) {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

/// Sweeps `root` once the files a drag just brought over are an hour old
/// (the rest go at quit, see [`clean_up`]).
fn sweep_later(root: PathBuf) {
    core_host::spawn(async move {
        tokio::time::sleep(KEEP_DRAGGED + Duration::from_secs(60)).await;
        let _ = tokio::task::spawn_blocking(move || sweep_dragged(&root)).await;
    });
}

/// Whether a drive with `free` bytes free (`None`: can't tell) takes `bytes`
/// more and keeps [`DRAG_SPACE_MARGIN`].
fn has_room(free: Option<u64>, bytes: u64) -> bool {
    free.is_none_or(|free| free >= bytes.saturating_add(DRAG_SPACE_MARGIN))
}

/// What a drag carries: the files and folders it brought over to their place
/// in its folder (`top`, one for each picked), the ones that came.
fn present(top: &[PathBuf], exists: impl Fn(&Path) -> bool) -> Vec<PathBuf> {
    top.iter().filter(|p| exists(p.as_path())).cloned().collect()
}

/// How bringing files over to drag went.
#[derive(Debug)]
enum Staged {
    /// What came, and the copies to drag.
    Done(SaveReport, Vec<PathBuf>),
    /// The drive under `root` hasn't room for these bytes.
    NoRoom(u64),
}

/// Brings `picked` over to `dest`, a new folder in `root`, once the drive has
/// room for all of it.
async fn stage_drag(
    node: &Node,
    device: DeviceId,
    token: u64,
    stop: &AtomicBool,
    picked: Vec<(String, StorageEntry)>,
    root: &Path,
    dest: &Path,
) -> Result<Staged, Failed> {
    tokio::fs::create_dir_all(dest).await?;
    let single = (picked.len() == 1 && !picked[0].1.is_dir).then(|| picked[0].1.name.clone());
    let plan = plan_download(node, device, stop, picked, dest).await?;
    let bytes: u64 = plan.files.iter().map(|f| f.size).sum();
    let at = root.to_path_buf();
    let free = tokio::task::spawn_blocking(move || crate::platform::free_space(&at)).await.ok().flatten();
    if !has_room(free, bytes) {
        return Ok(Staged::NoRoom(bytes));
    }
    let report = download_planned(node, device, token, stop, &plan, single).await?;
    Ok(Staged::Done(report, present(&plan.top, Path::exists)))
}

/// The copies to drag for `paths` (in the folder shown), when they're here.
pub fn drag_copies(paths: &[String]) -> Option<Vec<PathBuf>> {
    state(|s| s.drag_copies(paths, Path::exists))
}

/// Brings the files and folders at `paths` (in the folder shown) over, so
/// they can be dragged onto the PC; nothing when they're here already.
pub fn prepare_drag(paths: Vec<String>) {
    if drag_copies(&paths).is_some() {
        return;
    }
    let picked: Vec<(String, StorageEntry)> =
        state(|s| paths.iter().filter_map(|p| s.find(p).map(|e| (p.clone(), e.clone()))).collect());
    if picked.is_empty() {
        return;
    }
    let name = if picked.len() == 1 { picked[0].1.name.clone() } else { String::new() };
    let Some((device, node, token, stop)) = begin(JobKind::Drag, name) else { return };
    core_host::spawn(async move {
        let root = drag_dir();
        let dest = root.join(drag_folder_name());
        {
            let root = root.clone();
            let _ = tokio::task::spawn_blocking(move || sweep_dragged(&root)).await;
        }
        let mut sums: Vec<(String, u64, i64)> = picked
            .iter()
            .map(|(path, e)| (path.clone(), e.size, storage_thumbs::normalize_mtime(e.modified)))
            .collect();
        sums.sort_by(|a, b| a.0.cmp(&b.0));
        sums.dedup_by(|a, b| a.0 == b.0);
        let result = stage_drag(&node, device, token, &stop, picked, &root, &dest).await;
        let copies = match &result {
            Ok(Staged::Done(_, copies)) => copies.clone(),
            _ => Vec::new(),
        };
        if copies.is_empty() {
            let _ = tokio::fs::remove_dir_all(&dest).await;
        } else {
            state(|s| {
                if s.device == Some(device) {
                    s.dragged = Some(Dragged { device, picked: sums, copies });
                }
            });
            sweep_later(root);
        }
        finish(token);
        match result {
            Ok(Staged::Done(report, _)) => {
                if let Some(text) = drag_message(&report) {
                    show_message(text);
                }
            }
            Ok(Staged::NoRoom(bytes)) => show_message(tr!(
                "PhoneFiles",
                "There isn't room on this PC to bring them over to drag: they need %1. Free up some space and drag again.",
                size_text(bytes)
            )),
            Err(Failed::Stopped) => {}
            Err(Failed::Error(e)) => {
                tracing::debug!(error = %e, "can't bring phone files over to drag them");
                show_message(why(&e));
            }
        }
    });
}

/// What to say when bringing files over to drag didn't all go well.
fn drag_message(report: &SaveReport) -> Option<String> {
    let mut parts = Vec::new();
    if report.saved == 0 && report.failed > 0 {
        parts.push(tr!("PhoneFiles", "Nothing could be brought over to drag."));
    } else if report.failed > 0 {
        parts.push(tr!("PhoneFiles", "%1 couldn't be brought over.", report.failed));
    }
    if report.left_out {
        parts.push(tr!(
            "PhoneFiles",
            "Some were left out: one drag takes up to %1 files, %2 folders deep.",
            MOST_FILES,
            DEEPEST
        ));
    }
    (!parts.is_empty()).then(|| parts.join(" "))
}

// ---- Save ----

/// A file to bring over.
#[derive(Debug, Clone, PartialEq)]
struct Download {
    remote: String,
    local: PathBuf,
    size: u64,
}

#[derive(Debug, Default)]
struct DownloadPlan {
    /// Destination folder all planned paths stay inside.
    root: PathBuf,
    /// Where each picked file or folder goes, in the order picked.
    top: Vec<PathBuf>,
    dirs: Vec<PathBuf>,
    files: Vec<Download>,
    /// Files left out past [`MOST_FILES`] or [`DEEPEST`].
    left_out: bool,
}

/// A free name in `dir` for `name`, not one already planned.
fn reserve(dir: &Path, name: &str, taken: &mut HashSet<(PathBuf, String)>) -> PathBuf {
    let free = free_name(&local_name(name), |n| {
        if taken.contains(&(dir.to_path_buf(), n.to_lowercase())) {
            return true;
        }
        // `symlink_metadata` sees broken symlinks too, unlike `Path::exists`.
        std::fs::symlink_metadata(dir.join(n)).is_ok()
    });
    let path = dir.join(&free);
    taken.insert((dir.to_path_buf(), free.to_lowercase()));
    path
}

/// What saving `picked` (paths in the folder shown, with their entries) to
/// `dest` brings over, walking the folders on the phone.
async fn plan_download(
    node: &Node,
    device: DeviceId,
    stop: &AtomicBool,
    picked: Vec<(String, StorageEntry)>,
    dest: &Path,
) -> Result<DownloadPlan, Failed> {
    let mut plan = DownloadPlan { root: dest.to_path_buf(), ..DownloadPlan::default() };
    let mut taken = HashSet::new();
    for (path, entry) in picked {
        let local = reserve(dest, &entry.name, &mut taken);
        plan.top.push(local.clone());
        if !entry.is_dir {
            plan.files.push(Download { remote: path, local, size: entry.size });
            continue;
        }
        plan.dirs.push(local.clone());
        let mut pending = vec![(path, local, 0usize)];
        while let Some((remote, local, depth)) = pending.pop() {
            if stop.load(Ordering::Relaxed) {
                return Err(Failed::Stopped);
            }
            for child in node.storage_list(device, remote.clone()).await? {
                let child_remote = join(&remote, &child.name);
                // Two names the phone tells apart can be one name here (`a?` and `a_`).
                let child_local = reserve(&local, &child.name, &mut taken);
                if child.is_dir {
                    if depth + 1 >= DEEPEST {
                        plan.left_out = true;
                        continue;
                    }
                    plan.dirs.push(child_local.clone());
                    pending.push((child_remote, child_local, depth + 1));
                } else if plan.files.len() >= MOST_FILES {
                    plan.left_out = true;
                } else {
                    plan.files.push(Download { remote: child_remote, local: child_local, size: child.size });
                }
            }
        }
    }
    Ok(plan)
}

/// Saves the files and folders at `paths` (in the folder shown) to `folder`,
/// or the folder received files go to.
pub fn save_items(paths: Vec<String>, folder: Option<PathBuf>) {
    let picked: Vec<(String, StorageEntry)> =
        state(|s| paths.iter().filter_map(|p| s.find(p).map(|e| (p.clone(), e.clone()))).collect());
    if picked.is_empty() {
        return;
    }
    let dest = folder.unwrap_or_else(core_host::downloads_dir);
    let name = if picked.len() == 1 { picked[0].1.name.clone() } else { String::new() };
    let Some((device, node, token, stop)) = begin(JobKind::Save, name) else { return };
    core_host::spawn(async move {
        let result = save(&node, device, token, &stop, picked, &dest).await;
        finish(token);
        let place = core_host::folder_label(&dest);
        match result {
            Ok(report) => show_message(report.message(&place)),
            Err(Failed::Stopped) => {}
            Err(Failed::Error(e)) => {
                tracing::debug!(error = %e, "can't save files from the phone");
                show_message(why(&e));
            }
        }
    });
}

/// What a Save did.
#[derive(Debug, Default)]
struct SaveReport {
    saved: usize,
    failed: usize,
    left_out: bool,
    /// The file's name when it was one file.
    single: Option<String>,
}

impl SaveReport {
    fn message(&self, place: &str) -> String {
        let done = match (&self.single, self.saved) {
            (Some(name), 1) => tr!("PhoneFiles", "Saved %1 to %2.", name, place),
            (None, 1) => tr!("PhoneFiles", "Saved 1 file to %1.", place),
            (_, 0) => tr!("PhoneFiles", "Nothing was saved."),
            (_, n) => tr!("PhoneFiles", "Saved %1 files to %2.", n, place),
        };
        let mut out = done;
        if self.failed > 0 {
            out.push(' ');
            out.push_str(&tr!("PhoneFiles", "%1 couldn't be brought over.", self.failed));
        }
        if self.left_out {
            out.push(' ');
            out.push_str(&tr!(
                "PhoneFiles",
                "Some were left out: one Save takes up to %1 files, %2 folders deep.",
                MOST_FILES,
                DEEPEST
            ));
        }
        out
    }
}

async fn save(
    node: &Node,
    device: DeviceId,
    token: u64,
    stop: &AtomicBool,
    picked: Vec<(String, StorageEntry)>,
    dest: &Path,
) -> Result<SaveReport, Failed> {
    tokio::fs::create_dir_all(dest).await?;
    let single = (picked.len() == 1 && !picked[0].1.is_dir).then(|| picked[0].1.name.clone());
    let plan = plan_download(node, device, stop, picked, dest).await?;
    download_planned(node, device, token, stop, &plan, single).await
}

/// Brings over what `plan` lists; `single` is the file's name when it's one.
async fn download_planned(
    node: &Node,
    device: DeviceId,
    token: u64,
    stop: &AtomicBool,
    plan: &DownloadPlan,
    single: Option<String>,
) -> Result<SaveReport, Failed> {
    set_totals(token, plan.files.len(), plan.files.iter().map(|f| f.size).sum());
    for dir in &plan.dirs {
        ensure_dir_under(&plan.root, dir).await?;
    }
    let mut report = SaveReport { left_out: plan.left_out, single, ..SaveReport::default() };
    for file in &plan.files {
        if stop.load(Ordering::Relaxed) {
            return Err(Failed::Stopped);
        }
        match read_to_file(node, device, file.remote.clone(), &plan.root, &file.local, token, stop).await {
            Ok(()) => report.saved += 1,
            Err(Failed::Error(e)) if !lost(&e) => {
                tracing::debug!(error = %e, "can't save a file from the phone");
                report.failed += 1;
            }
            Err(failed) => return Err(failed),
        }
        advance(token, 1, 0);
    }
    Ok(report)
}

// ---- Upload ----

/// A file to send.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Upload {
    pub local: PathBuf,
    pub remote: String,
    pub size: u64,
}

#[derive(Debug, Default, PartialEq)]
pub(crate) struct UploadPlan {
    /// Folders to make on the phone, each after the one it's in.
    pub dirs: Vec<String>,
    pub files: Vec<Upload>,
    /// Entries left out: past the limits, links, or names the phone can't take.
    pub left_out: usize,
}

/// What sending `sources` (files and folders on this PC) to `folder` on the
/// phone, which has `existing` in it, sends. Names already in the folder get a
/// number, and links inside folders are skipped.
pub(crate) fn plan_upload(sources: &[PathBuf], folder: &str, existing: &[String]) -> UploadPlan {
    let mut plan = UploadPlan::default();
    let mut taken: HashSet<String> = existing.iter().map(|n| n.to_lowercase()).collect();
    for source in sources {
        let Ok(meta) = std::fs::metadata(source) else {
            plan.left_out += 1;
            continue;
        };
        let Some(name) = source.file_name().and_then(|n| n.to_str()) else {
            plan.left_out += 1;
            continue;
        };
        let name = free_name(name, |n| taken.contains(&n.to_lowercase()));
        taken.insert(name.to_lowercase());
        let remote = join(folder, &name);
        if !nectarlink_core::is_valid_storage_path(&remote) {
            plan.left_out += 1;
            continue;
        }
        if meta.is_dir() {
            plan.dirs.push(remote.clone());
            walk_local(source, &remote, 0, &mut plan);
        } else if plan.files.len() < MOST_FILES {
            plan.files.push(Upload { local: source.clone(), remote, size: meta.len() });
        } else {
            plan.left_out += 1;
        }
    }
    plan
}

fn walk_local(dir: &Path, remote: &str, depth: usize, plan: &mut UploadPlan) {
    let Ok(read) = std::fs::read_dir(dir) else {
        plan.left_out += 1;
        return;
    };
    let mut children: Vec<_> = read.filter_map(Result::ok).collect();
    children.sort_by_key(|e| e.file_name());
    for child in children {
        let Ok(kind) = child.file_type() else { continue };
        let path = child.path();
        let name = child.file_name();
        let child_remote = name.to_str().map(|n| join(remote, n));
        let Some(child_remote) = child_remote.filter(|r| nectarlink_core::is_valid_storage_path(r)) else {
            plan.left_out += 1;
            continue;
        };
        if kind.is_symlink() {
            plan.left_out += 1;
        } else if kind.is_dir() {
            if depth + 1 >= DEEPEST {
                plan.left_out += 1;
                continue;
            }
            plan.dirs.push(child_remote.clone());
            walk_local(&path, &child_remote, depth + 1, plan);
        } else if plan.files.len() >= MOST_FILES {
            plan.left_out += 1;
        } else {
            let size = child.metadata().map(|m| m.len()).unwrap_or(0);
            plan.files.push(Upload { local: path, remote: child_remote, size });
        }
    }
}

/// Sends files and folders on this PC to the folder shown.
pub fn upload(sources: Vec<PathBuf>) {
    let sources: Vec<PathBuf> = sources.into_iter().filter(|p| !p.as_os_str().is_empty()).collect();
    if sources.is_empty() {
        return;
    }
    let Some((folder, existing)) = state(|s| {
        (s.folder.status == Status::Ready).then(|| {
            (s.folder.path.clone(), s.folder.entries.iter().map(|e| e.name.clone()).collect::<Vec<_>>())
        })
    }) else {
        return;
    };
    let name = match sources.as_slice() {
        [one] => one.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
        _ => String::new(),
    };
    let Some((device, node, token, stop)) = begin(JobKind::Upload, name) else { return };
    core_host::spawn(async move {
        let plan = tokio::task::spawn_blocking(move || plan_upload(&sources, &folder, &existing)).await;
        let result = match plan {
            Ok(plan) => send(&node, device, token, &stop, plan).await,
            Err(e) => Err(Failed::Error(Error::Internal(e.to_string()))),
        };
        finish(token);
        match result {
            Ok((sent, failed, single)) => {
                let mut text = match (single, sent) {
                    (Some(name), 1) => tr!("PhoneFiles", "Sent %1 to the phone.", name),
                    (None, 1) => tr!("PhoneFiles", "Sent 1 file to the phone."),
                    (_, 0) => tr!("PhoneFiles", "Nothing was sent."),
                    (_, n) => tr!("PhoneFiles", "Sent %1 files to the phone.", n),
                };
                if failed > 0 {
                    text.push(' ');
                    text.push_str(&tr!("PhoneFiles", "%1 couldn't be sent.", failed));
                }
                show_message(text);
            }
            Err(Failed::Stopped) => {}
            Err(Failed::Error(e)) => {
                tracing::debug!(error = %e, "can't send files to the phone");
                show_message(why(&e));
            }
        }
        reload();
    });
}

/// Sends what `plan` holds: (sent, not sent, the one file's name).
async fn send(
    node: &Node,
    device: DeviceId,
    token: u64,
    stop: &AtomicBool,
    plan: UploadPlan,
) -> Result<(usize, usize, Option<String>), Failed> {
    set_totals(token, plan.files.len(), plan.files.iter().map(|f| f.size).sum());
    for dir in &plan.dirs {
        if stop.load(Ordering::Relaxed) {
            return Err(Failed::Stopped);
        }
        node.storage_mkdir(device, dir.clone()).await?;
    }
    let single = match (plan.dirs.is_empty(), plan.files.as_slice()) {
        (true, [one]) => one.local.file_name().map(|n| n.to_string_lossy().into_owned()),
        _ => None,
    };
    // What was left out counts as not sent.
    let (mut sent, mut failed) = (0usize, plan.left_out);
    for file in &plan.files {
        let written = tokio::select! {
            written = node.storage_write(device, file.remote.clone(), &file.local) => written,
            () = stopped(stop) => return Err(Failed::Stopped),
        };
        match written {
            Ok(_) => sent += 1,
            Err(e) if !lost(&e) && !matches!(e, Error::Denied | Error::Unsupported) => {
                tracing::debug!(error = %e, "can't send a file to the phone");
                failed += 1;
            }
            Err(e) => return Err(e.into()),
        }
        advance(token, 1, file.size);
    }
    Ok((sent, failed, single))
}

// ---- Rename and New folder ----

fn name_problem(problem: NameProblem, name: &str) -> String {
    match problem {
        NameProblem::Empty => tr!("PhoneFiles", "Type a name."),
        NameProblem::Invalid => tr!("PhoneFiles", "A name can't have / or \\ in it, or be . or .."),
        NameProblem::Taken => tr!("PhoneFiles", "There's already something called %1 here.", name.trim()),
    }
}

/// Renames the entry at `path` (in the folder shown) to `name`: "" when it
/// goes ahead, or why it can't.
pub fn rename(path: String, name: String) -> String {
    let checked = state(|s| {
        let entry = s.find(&path)?.clone();
        Some(
            check_name(&name, &s.folder.entries, Some(&entry.name))
                .map(|n| (n, s.folder.path.clone(), entry)),
        )
    });
    let (new_name, folder, entry) = match checked {
        None => return String::new(),
        Some(Err(problem)) => return name_problem(problem, &name),
        Some(Ok(found)) => found,
    };
    if new_name == entry.name {
        return String::new();
    }
    let Some((device, node, token, _stop)) = begin(JobKind::Rename, entry.name.clone()) else {
        return String::new();
    };
    core_host::spawn(async move {
        let result = node.storage_rename(device, path, join(&folder, &new_name), false).await;
        finish(token);
        if let Err(e) = result {
            tracing::debug!(error = %e, "can't rename on the phone");
            show_message(why(&e));
        }
        reload();
    });
    String::new()
}

/// A name for a new folder that isn't taken in the folder shown.
pub fn new_folder_name() -> String {
    let base = tr!("PhoneFiles", "New folder");
    state(|s| free_name(&base, |n| s.folder.entries.iter().any(|e| e.name.eq_ignore_ascii_case(n))))
}

/// Makes a folder called `name` in the folder shown: "" when it goes ahead,
/// or why it can't.
pub fn new_folder(name: String) -> String {
    let checked = state(|s| {
        (s.folder.status == Status::Ready)
            .then(|| check_name(&name, &s.folder.entries, None).map(|n| (n, s.folder.path.clone())))
    });
    let (new_name, folder) = match checked {
        None => return String::new(),
        Some(Err(problem)) => return name_problem(problem, &name),
        Some(Ok(found)) => found,
    };
    let Some((device, node, token, _stop)) = begin(JobKind::NewFolder, new_name.clone()) else {
        return String::new();
    };
    core_host::spawn(async move {
        let result = node.storage_mkdir(device, join(&folder, &new_name)).await;
        finish(token);
        if let Err(e) = result {
            tracing::debug!(error = %e, "can't make a folder on the phone");
            show_message(why(&e));
        }
        reload();
    });
    String::new()
}

// ---- Move within the phone ----

/// Where each entry at `paths` goes in the folder `to`: beside what's there
/// (`existing`, its names), numbered when its name is taken. Left out: what's
/// already in `to`, `to` and the folders it's in (a folder can't go into
/// itself), the same path twice, and anything that isn't a path.
pub(crate) fn plan_move(paths: &[String], to: &str, existing: &[String]) -> Vec<(String, String)> {
    let mut taken: HashSet<String> = existing.iter().map(|n| n.to_lowercase()).collect();
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for path in paths {
        if !nectarlink_core::is_valid_storage_path(path) || !seen.insert(path.as_str()) {
            continue;
        }
        let (parent, name) = path.rsplit_once('/').unwrap_or(("", path.as_str()));
        if parent == to || to == path || to.starts_with(&format!("{path}/")) {
            continue;
        }
        let name = free_name(name, |n| taken.contains(&n.to_lowercase()));
        taken.insert(name.to_lowercase());
        out.push((path.clone(), join(to, &name)));
    }
    out
}

/// What a Move did.
#[derive(Debug, Default, PartialEq)]
struct MoveReport {
    moved: usize,
    failed: usize,
    /// The name, when it was one.
    single: Option<String>,
    /// Where they went, as the path bar shows it.
    to: String,
}

impl MoveReport {
    fn message(&self) -> Option<String> {
        let done = match (self.moved, &self.single) {
            (0, _) => None,
            (1, Some(name)) => Some(tr!("PhoneFiles", "Moved %1 to %2.", name, self.to)),
            (1, None) => Some(tr!("PhoneFiles", "Moved 1 item to %1.", self.to)),
            (n, _) => Some(tr!("PhoneFiles", "Moved %1 items to %2.", n, self.to)),
        };
        let failed = (self.failed > 0).then(|| tr!("PhoneFiles", "%1 couldn't be moved.", self.failed));
        match (done, failed) {
            (Some(done), Some(failed)) => Some(format!("{done} {failed}")),
            (done, failed) => done.or(failed),
        }
    }
}

/// Moves the entries at `paths` (picked in another folder) to the folder
/// shown, on the phone. A name that's taken there gets a number.
pub fn move_items(paths: Vec<String>) {
    let planned = state(|s| {
        (s.folder.status == Status::Ready).then(|| {
            let existing: Vec<String> = s.folder.entries.iter().map(|e| e.name.clone()).collect();
            (plan_move(&paths, &s.folder.path, &existing), s.folder.path.clone())
        })
    });
    let Some((planned, to)) = planned else { return };
    if planned.is_empty() {
        return;
    }
    let single =
        (planned.len() == 1).then(|| planned[0].0.rsplit('/').next().unwrap_or(&planned[0].0).to_owned());
    let Some((device, node, token, stop)) = begin(JobKind::Move, single.clone().unwrap_or_default()) else {
        return;
    };
    set_totals(token, planned.len(), 0);
    core_host::spawn(async move {
        let mut report = MoveReport { single, to: shown_path(&to), ..MoveReport::default() };
        let mut ended = None;
        for (from, dest) in planned {
            if stop.load(Ordering::Relaxed) {
                break;
            }
            match node.storage_rename(device, from, dest, false).await {
                Ok(()) => report.moved += 1,
                Err(e) if lost(&e) => {
                    ended = Some(e);
                    break;
                }
                Err(e) => {
                    tracing::debug!(error = %e, "can't move on the phone");
                    report.failed += 1;
                }
            }
            advance(token, 1, 0);
        }
        finish(token);
        if let Some(text) = report.message() {
            show_message(text);
        } else if let Some(e) = ended {
            show_message(why(&e));
        }
        reload();
    });
}

// ---- Delete ----

/// What a Delete did.
#[derive(Debug, Default, PartialEq)]
struct DeleteReport {
    trashed: usize,
    deleted: usize,
    failed: usize,
    /// Asked to go to the trash, but the phone has none for them.
    untrashable: Vec<String>,
    /// The name, when it was one.
    single: Option<String>,
}

impl DeleteReport {
    fn message(&self) -> Option<String> {
        let name = self.single.as_deref().unwrap_or_default();
        let done = match (self.trashed, self.deleted) {
            (0, 0) => None,
            (1, 0) if self.single.is_some() => {
                Some(tr!("PhoneFiles", "Moved %1 to the phone's trash.", name))
            }
            (1, 0) => Some(tr!("PhoneFiles", "Moved 1 item to the phone's trash.")),
            (n, 0) => Some(tr!("PhoneFiles", "Moved %1 items to the phone's trash.", n)),
            (0, 1) if self.single.is_some() => Some(tr!("PhoneFiles", "Deleted %1.", name)),
            (0, 1) => Some(tr!("PhoneFiles", "Deleted 1 item.")),
            (0, n) => Some(tr!("PhoneFiles", "Deleted %1 items.", n)),
            (t, d) => Some(tr!("PhoneFiles", "Moved %1 items to the phone's trash and deleted %2.", t, d)),
        };
        let failed = (self.failed > 0).then(|| tr!("PhoneFiles", "%1 couldn't be deleted.", self.failed));
        match (done, failed) {
            (Some(done), Some(failed)) => Some(format!("{done} {failed}")),
            (done, failed) => done.or(failed),
        }
    }
}

/// Deletes the entries at `paths` (in the folder shown). Photos, videos and
/// music go to the phone's trash where it has one. With `for_good` (asked
/// as "Delete for good?"), the rest is deleted for good; without it, what
/// can't go to the trash waits for [`delete_untrashable`] or [`keep_untrashable`].
pub fn delete_items(paths: Vec<String>, for_good: bool) {
    let picked: Vec<(String, String)> =
        state(|s| paths.iter().filter_map(|p| s.find(p).map(|e| (p.clone(), e.name.clone()))).collect());
    run_delete(picked, for_good, false);
}

/// Deletes for good what couldn't go to the phone's trash.
pub fn delete_untrashable() {
    let picked: Vec<(String, String)> = state(|s| {
        std::mem::take(&mut s.untrashable)
            .into_iter()
            .map(|p| {
                let name = p.rsplit('/').next().unwrap_or(&p).to_owned();
                (p, name)
            })
            .collect()
    });
    run_delete(picked, true, true);
}

/// Keeps what couldn't go to the phone's trash.
pub fn keep_untrashable() {
    state(|s| s.untrashable.clear());
    changed();
}

fn run_delete(picked: Vec<(String, String)>, for_good: bool, skip_trash: bool) {
    if picked.is_empty() {
        changed();
        return;
    }
    let single = (picked.len() == 1).then(|| picked[0].1.clone());
    let Some((device, node, token, stop)) = begin(JobKind::Delete, single.clone().unwrap_or_default()) else {
        return;
    };
    set_totals(token, picked.len(), 0);
    core_host::spawn(async move {
        let mut report = DeleteReport { single, ..DeleteReport::default() };
        let mut ended = None;
        for (path, _) in picked {
            if stop.load(Ordering::Relaxed) {
                break;
            }
            // The phone moves a photo, video or song to its trash, and says
            // DENIED for anything else unless deleting it was confirmed.
            let to_trash = if skip_trash {
                Err(Error::Denied)
            } else {
                node.storage_delete(device, path.clone(), false).await
            };
            match to_trash {
                Ok(()) => report.trashed += 1,
                Err(Error::Denied) if for_good => match node.storage_delete(device, path, true).await {
                    Ok(()) => report.deleted += 1,
                    Err(e) if lost(&e) => {
                        ended = Some(e);
                        break;
                    }
                    Err(e) => {
                        tracing::debug!(error = %e, "can't delete on the phone");
                        report.failed += 1;
                    }
                },
                Err(Error::Denied) => report.untrashable.push(path),
                Err(e) if lost(&e) => {
                    ended = Some(e);
                    break;
                }
                Err(e) => {
                    tracing::debug!(error = %e, "can't delete on the phone");
                    report.failed += 1;
                }
            }
            advance(token, 1, 0);
        }
        state(|s| {
            if s.device == Some(device) {
                s.untrashable = std::mem::take(&mut report.untrashable);
            }
        });
        finish(token);
        if let Some(text) = report.message() {
            show_message(text);
        } else if let Some(e) = ended {
            show_message(why(&e));
        }
        reload();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_disk_thumbnail_only_returns_to_the_same_visible_file() {
        let mut s = State { shown: true, ..State::default() };
        let key = ThumbKey::new(DeviceId([1; 32]), "a.jpg".into(), 12, 1);
        s.wanted_thumbs.insert(key.path.clone(), key.clone());
        assert!(s.wants_thumb(0, 0, &key));
        assert!(!s.wants_thumb(1, 0, &key));
        assert!(!s.wants_thumb(0, 1, &key));
        s.wanted_thumbs.get_mut(&key.path).unwrap().size += 1;
        assert!(!s.wants_thumb(0, 0, &key));
        s.wanted_thumbs.clear();
        assert!(!s.wants_thumb(0, 0, &key));
    }

    fn file(name: &str, size: u64, modified: i64) -> StorageEntry {
        StorageEntry { name: name.into(), size, modified, is_dir: false }
    }

    fn dir(name: &str) -> StorageEntry {
        StorageEntry { name: name.into(), size: 0, modified: 1, is_dir: true }
    }

    fn names(entries: Vec<&StorageEntry>) -> Vec<&str> {
        entries.into_iter().map(|e| e.name.as_str()).collect()
    }

    #[test]
    fn copies_drag_only_for_the_same_files_unchanged() {
        let device = DeviceId([2; 32]);
        let mut s = State { device: Some(device), ..State::default() };
        s.folder.path = "DCIM".into();
        s.folder.entries = vec![file("a.jpg", 10, 1_700_000_000_000), dir("Trip")];
        let copies = vec![PathBuf::from("drag/1/a.jpg"), PathBuf::from("drag/1/Trip")];
        let mtime = storage_thumbs::normalize_mtime(1_700_000_000_000);
        s.dragged = Some(Dragged {
            device,
            picked: vec![
                ("DCIM/Trip".into(), 0, storage_thumbs::normalize_mtime(1)),
                ("DCIM/a.jpg".into(), 10, mtime),
            ],
            copies: copies.clone(),
        });
        let here = |_: &Path| true;
        let paths = |list: &[&str]| list.iter().map(|p| (*p).to_owned()).collect::<Vec<_>>();
        assert_eq!(s.drag_copies(&paths(&["DCIM/a.jpg", "DCIM/Trip"]), here), Some(copies.clone()));
        assert_eq!(s.drag_copies(&paths(&["DCIM/Trip", "DCIM/a.jpg", "DCIM/a.jpg"]), here), Some(copies));
        assert_eq!(s.drag_copies(&paths(&["DCIM/a.jpg"]), here), None, "another pick");
        assert_eq!(
            s.drag_copies(&paths(&["DCIM/a.jpg", "DCIM/Trip"]), |_: &Path| false),
            None,
            "copies gone"
        );

        s.folder.entries[0].size = 11;
        assert_eq!(s.drag_copies(&paths(&["DCIM/a.jpg", "DCIM/Trip"]), here), None, "changed on the phone");
        s.folder.entries[0].size = 10;
        s.device = Some(DeviceId([3; 32]));
        assert_eq!(s.drag_copies(&paths(&["DCIM/a.jpg", "DCIM/Trip"]), here), None, "another phone");
    }

    #[test]
    fn a_drag_says_only_what_went_wrong() {
        assert_eq!(drag_message(&SaveReport { saved: 3, ..SaveReport::default() }), None);
        let failed = drag_message(&SaveReport { saved: 2, failed: 1, ..SaveReport::default() }).unwrap();
        assert!(failed.contains('1'), "{failed}");
        assert!(drag_message(&SaveReport { saved: 0, failed: 2, ..SaveReport::default() }).is_some());
        assert!(drag_message(&SaveReport { saved: 1, left_out: true, ..SaveReport::default() }).is_some());
    }

    #[test]
    fn old_drags_are_swept() {
        let dir = tempfile::tempdir().unwrap();
        let old = dir.path().join("0011223344556677");
        let kept = dir.path().join("8899aabbccddeeff");
        let fresh = dir.path().join("0123456789abcdef");
        for d in [&old, &kept, &fresh] {
            std::fs::create_dir_all(d).unwrap();
        }
        let long_ago = std::time::SystemTime::now() - KEEP_DRAGGED - Duration::from_secs(60);
        for d in [&old, &kept] {
            let _ = std::fs::File::open(d).and_then(|f| f.set_modified(long_ago));
        }
        // Not every system lets a folder's time be set: only check when it took.
        let aged = std::fs::metadata(&old).and_then(|m| m.modified()).is_ok_and(|t| t <= long_ago);
        sweep_dragged(dir.path());
        if aged {
            assert!(!old.exists() && !kept.exists(), "old drags go, the latest one too");
        }
        assert!(fresh.exists(), "a recent one stays");
        sweep_dragged(&dir.path().join("missing"));
    }

    #[test]
    fn a_drag_carries_only_what_it_brought_over() {
        // A folder a crash left behind, with a file of the same name in it.
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.jpg"), b"another session's").unwrap();
        std::fs::write(dir.path().join("a (2).jpg"), b"this drag's").unwrap();
        std::fs::create_dir(dir.path().join("Trip")).unwrap();
        let top = [dir.path().join("a (2).jpg"), dir.path().join("Trip"), dir.path().join("failed.mp4")];
        assert_eq!(
            present(&top, Path::exists),
            vec![dir.path().join("a (2).jpg"), dir.path().join("Trip")],
            "the stale file stays out, and so does one that didn't come"
        );
        let names: HashSet<String> = (0..64).map(|_| drag_folder_name()).collect();
        assert_eq!(names.len(), 64, "each drag gets a folder of its own");
        assert!(names.iter().all(|n| n.len() == 16 && n.chars().all(|c| c.is_ascii_hexdigit())));
    }

    #[test]
    fn a_drag_needs_room_for_all_of_it_and_a_margin() {
        let gib = 1024 * 1024 * 1024;
        assert!(has_room(Some(10 * gib), gib));
        assert!(!has_room(Some(gib), gib), "the margin stays free");
        assert!(has_room(None, 100 * gib), "unknown free space doesn't refuse");
    }

    #[test]
    fn names_sort_the_way_people_count() {
        assert_eq!(natural_cmp("IMG_2.jpg", "IMG_10.jpg"), Order::Less);
        assert_eq!(natural_cmp("img_10.jpg", "IMG_9.jpg"), Order::Greater);
        assert_eq!(natural_cmp("a", "B"), Order::Less, "any case");
        assert_eq!(natural_cmp("track 01", "track 1"), Order::Greater, "the same number, more zeros after");
        assert_eq!(natural_cmp("x", "x1"), Order::Less);
        assert_eq!(
            natural_cmp("Report", "report"),
            "Report".cmp("report"),
            "only case apart: still one order"
        );
        assert_eq!(
            natural_cmp("99999999999999999999999", "100000000000000000000000"),
            Order::Less,
            "no overflow"
        );
    }

    #[test]
    fn folders_come_first_whichever_way_the_rest_goes() {
        let entries =
            vec![file("b.txt", 5, 30), dir("Zed"), file("a.txt", 50, 10), dir("Alpha"), file("c.txt", 1, 20)];
        let mut options = Options::default();
        assert_eq!(names(shown_entries("", &entries, &options)), ["Alpha", "Zed", "a.txt", "b.txt", "c.txt"]);
        options.sort_by(SortKey::Date);
        assert!(options.descending, "newest first");
        assert_eq!(names(shown_entries("", &entries, &options)), ["Alpha", "Zed", "b.txt", "c.txt", "a.txt"]);
        options.sort_by(SortKey::Size);
        assert!(options.descending, "largest first");
        assert_eq!(names(shown_entries("", &entries, &options)), ["Alpha", "Zed", "a.txt", "b.txt", "c.txt"]);
        options.sort_by(SortKey::Size);
        assert!(!options.descending, "the same key again turns it round");
        assert_eq!(names(shown_entries("", &entries, &options)), ["Alpha", "Zed", "c.txt", "b.txt", "a.txt"]);
        options.sort_by(SortKey::Name);
        assert!(!options.descending, "names start from A");
        options.sort_by(SortKey::Name);
        assert_eq!(names(shown_entries("", &entries, &options)), ["Zed", "Alpha", "c.txt", "b.txt", "a.txt"]);
    }

    #[test]
    fn kind_sorts_by_what_a_file_is_then_by_name() {
        let entries =
            vec![file("song.mp3", 1, 1), file("b.pdf", 1, 1), file("a.zip", 1, 1), file("a.pdf", 1, 1)];
        let options = Options { sort: SortKey::Kind, ..Options::default() };
        assert_eq!(names(shown_entries("", &entries, &options)), ["a.pdf", "b.pdf", "song.mp3", "a.zip"]);
    }

    #[test]
    fn equal_dates_keep_names_in_order() {
        let entries = vec![file("b", 1, 5), file("a", 1, 5), file("c", 1, 9)];
        let options = Options { sort: SortKey::Date, descending: true, ..Options::default() };
        assert_eq!(names(shown_entries("", &entries, &options)), ["c", "a", "b"]);
    }

    #[test]
    fn hidden_files_and_androids_folders_stay_out_of_sight_until_asked() {
        let entries =
            vec![dir("Android"), dir("LOST.DIR"), dir(".thumbnails"), file(".nomedia", 0, 1), dir("DCIM")];
        let mut options = Options::default();
        assert_eq!(names(shown_entries("", &entries, &options)), ["DCIM"]);
        assert_eq!(
            names(shown_entries("DCIM", &[dir("Android"), file(".x", 1, 1)], &options)),
            ["Android"],
            "only the root's Android folder is the system's"
        );
        options.show_hidden = true;
        assert_eq!(shown_entries("", &entries, &options).len(), 5);
    }

    #[test]
    fn search_finds_names_in_any_case() {
        let entries = vec![file("Holiday.JPG", 1, 1), file("notes.txt", 1, 1), dir("Holidays 2025")];
        let options = Options { query: "  holi ".into(), ..Options::default() };
        assert_eq!(names(shown_entries("", &entries, &options)), ["Holidays 2025", "Holiday.JPG"]);
        assert!(matches_query("Ünïcode", "ÜNÏ"));
        assert!(matches_query("anything", ""));
    }

    #[test]
    fn a_row_says_what_the_file_is() {
        let r = row("Download", &file("Setup.EXE", 2048, 7));
        assert_eq!(r["path"], "Download/Setup.EXE");
        assert_eq!(r["kind"], "other");
        assert_eq!(r["sizeText"], "2 KB");
        assert_eq!(r["runsCode"], true);
        assert_eq!(r["media"], false);
        let r = row("", &file("IMG_1.heic", 3 * 1024 * 1024, 7));
        assert_eq!(r["path"], "IMG_1.heic");
        assert_eq!(r["kind"], "image");
        assert_eq!(r["media"], true, "the phone moves it to its trash");
        let r = row("", &dir("Music"));
        assert_eq!(r["kind"], "folder");
        assert_eq!(r["sizeText"], "");
        assert_eq!(r["media"], false, "a folder is deleted, not trashed");
    }

    #[test]
    fn kinds_and_extensions() {
        assert_eq!(extension(".nomedia"), "");
        assert_eq!(extension("archive.tar.GZ"), "gz");
        assert_eq!(extension("README"), "");
        assert_eq!(extension("trailing."), "");
        assert_eq!(kind_of("a.apk", false), Kind::Package);
        assert_eq!(kind_of("a.apk", true), Kind::Folder);
        assert_eq!(kind_of("Voice 001.m4a", false), Kind::Audio);
        assert_eq!(kind_of("clip.MP4", false), Kind::Video);
        assert_eq!(kind_of("report.docx", false), Kind::Document);
        assert_eq!(kind_of("backup.7z", false), Kind::Archive);
        assert!(runs_code("script.PS1"));
        assert!(runs_code("install.msi"));
        assert!(!runs_code("photo.jpg"));
        assert!(!runs_code(".exe"), "a dot file has no extension");
        assert!(is_thumbnailable("IMG_001.JPG", false));
        assert!(is_thumbnailable("clip.mp4", false));
        assert!(!is_thumbnailable("IMG_001.JPG", true), "folders never request thumbnails");
        assert!(!is_thumbnailable("diagram.svg", false));
        assert!(!is_thumbnailable("report.pdf", false));
        assert!(!is_thumbnailable("song.mp3", false));
    }

    #[test]
    fn sizes_read_as_people_say_them() {
        assert_eq!(size_text(0), "0 B");
        assert_eq!(size_text(1023), "1023 B");
        assert_eq!(size_text(1024), "1 KB");
        assert_eq!(size_text(1536), "2 KB");
        assert_eq!(size_text(5 * 1024 * 1024 + 512 * 1024), "5.5 MB");
        assert_eq!(size_text(3 * 1024 * 1024 * 1024), "3.0 GB");
    }

    #[test]
    fn places_list_the_known_folders_the_phone_has() {
        let root = vec![dir("Music"), dir("download"), dir("Signal"), file("DCIM", 1, 1), dir("Pictures")];
        assert_eq!(
            places(&root),
            json!([
                { "name": "", "path": "" },
                { "name": "download", "path": "download" },
                { "name": "Pictures", "path": "Pictures" },
                { "name": "Music", "path": "Music" }
            ]),
            "in their own order, as the phone names them, folders only"
        );
        assert_eq!(places(&[]), json!([{ "name": "", "path": "" }]));
    }

    #[test]
    fn names_are_checked_before_they_reach_the_phone() {
        let entries = vec![file("notes.txt", 1, 1), dir("Work")];
        assert_eq!(check_name("  plan.txt ", &entries, None), Ok("plan.txt".into()));
        assert_eq!(check_name("   ", &entries, None), Err(NameProblem::Empty));
        assert_eq!(check_name("a/b", &entries, None), Err(NameProblem::Invalid));
        assert_eq!(check_name("a\\b", &entries, None), Err(NameProblem::Invalid));
        assert_eq!(check_name("..", &entries, None), Err(NameProblem::Invalid));
        assert_eq!(check_name(&"x".repeat(256), &entries, None), Err(NameProblem::Invalid));
        assert_eq!(check_name("work", &entries, None), Err(NameProblem::Taken), "any case");
        assert_eq!(
            check_name("Notes.TXT", &entries, Some("notes.txt")),
            Ok("Notes.TXT".into()),
            "only its case"
        );
        assert_eq!(check_name("work", &entries, Some("notes.txt")), Err(NameProblem::Taken));
    }

    #[test]
    fn a_taken_name_gets_a_number() {
        let taken = ["a.txt", "a (2).txt", "folder", ".bashrc"];
        let is_taken = |n: &str| taken.contains(&n);
        assert_eq!(free_name("b.txt", is_taken), "b.txt");
        assert_eq!(free_name("a.txt", is_taken), "a (3).txt");
        assert_eq!(free_name("folder", is_taken), "folder (2)");
        assert_eq!(free_name(".bashrc", is_taken), ".bashrc (2)", "a dot file has no extension to keep");
    }

    #[test]
    fn local_names_are_ones_windows_takes() {
        assert_eq!(local_name("what?.txt"), "what_.txt");
        assert_eq!(local_name("CON.txt"), "_CON.txt");
        assert_eq!(local_name("ends with dot."), "ends with dot");
        assert_eq!(local_name("Makefile"), "Makefile", "no extension is added");
    }

    #[test]
    fn one_job_at_a_time_with_its_progress() {
        let mut s = State::default();
        let (first, stop) = s.begin_job(JobKind::Save, "a".into()).unwrap();
        assert!(s.begin_job(JobKind::Open, "b".into()).is_none(), "the second waits for the first");
        s.job_mut(first).unwrap().files = 2;
        let start = s.job.as_ref().unwrap().shown_at;
        assert!(!s.advance(first, 0, 10, start), "not shown again straight away");
        assert!(s.advance(first, 0, 10, start + PROGRESS_EVERY), "shown after a moment");
        assert!(!s.advance(first + 1, 1, 0, start), "someone else's progress changes nothing");
        assert!(s.advance(first, 2, 0, start + PROGRESS_EVERY), "the last file shows at once");
        let job = s.job.as_ref().unwrap();
        assert_eq!((job.files_done, job.bytes_done), (2, 20));
        assert!(!stop.load(Ordering::Relaxed));
        assert!(!s.finish_job(first + 1));
        assert!(s.finish_job(first));
        assert!(!s.finish_job(first), "a job ends once");
        let (second, _) = s.begin_job(JobKind::Open, "b".into()).unwrap();
        assert_ne!(first, second);
    }

    #[test]
    fn the_rows_follow_the_options() {
        let mut s = State::default();
        s.folder.entries = vec![file("b.txt", 1, 1), dir(".cache"), file("a.txt", 1, 1)];
        s.relist();
        assert_eq!((s.shown_count, s.hidden_count), (2, 1));
        let rows: Value = serde_json::from_str(&s.rows).unwrap();
        assert_eq!(rows[0]["name"], "a.txt");
        s.options.query = "b".into();
        s.relist();
        assert_eq!(s.shown_count, 1);
        s.options.show_hidden = true;
        s.options.query.clear();
        s.relist();
        assert_eq!((s.shown_count, s.hidden_count), (3, 0));
        assert_eq!(s.find("a.txt").map(|e| e.size), Some(1));
        s.folder.path = "Download".into();
        assert!(s.find("a.txt").is_none(), "paths are in the folder shown");
        assert!(s.find("Download/a.txt").is_some());
    }

    #[test]
    fn a_drop_names_around_whats_there_and_walks_folders() {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path();
        let album = base.join("Album");
        std::fs::create_dir_all(album.join("Inner")).unwrap();
        std::fs::write(base.join("notes.txt"), b"hello").unwrap();
        std::fs::write(album.join("one.jpg"), b"12").unwrap();
        std::fs::write(album.join("Inner").join("two.jpg"), b"123").unwrap();

        let plan = plan_upload(
            &[base.join("notes.txt"), album.clone(), base.join("missing.bin")],
            "Download",
            &["NOTES.txt".into()],
        );
        assert_eq!(plan.dirs, ["Download/Album", "Download/Album/Inner"]);
        let remotes: Vec<&str> = plan.files.iter().map(|f| f.remote.as_str()).collect();
        assert_eq!(
            remotes,
            ["Download/notes (2).txt", "Download/Album/Inner/two.jpg", "Download/Album/one.jpg"]
        );
        assert_eq!(plan.files[0].size, 5);
        assert_eq!(plan.left_out, 1, "the file that isn't there");

        let root = plan_upload(&[base.join("notes.txt")], "", &[]);
        assert_eq!(root.files[0].remote, "notes.txt", "the phone's root");
    }

    #[test]
    fn a_typed_path_reads_as_the_phone_names_it() {
        assert_eq!(typed_path("DCIM/Camera").as_deref(), Some("DCIM/Camera"));
        assert_eq!(typed_path("  /DCIM/Camera/ ").as_deref(), Some("DCIM/Camera"), "slashes around it go");
        assert_eq!(typed_path("\\DCIM\\Screenshots").as_deref(), Some("DCIM/Screenshots"), "Windows slashes");
        assert_eq!(typed_path("\"/sdcard/Download\"").as_deref(), Some("Download"), "quotes and /sdcard");
        assert_eq!(typed_path("/storage/emulated/0/Pictures//Saved").as_deref(), Some("Pictures/Saved"));
        assert_eq!(typed_path("/Storage/Self/Primary/Music").as_deref(), Some("Music"), "any case");
        assert_eq!(typed_path("/mnt/sdcard").as_deref(), Some(""), "the root");
        assert_eq!(typed_path("/").as_deref(), Some(""));
        assert_eq!(typed_path("").as_deref(), Some(""));
        assert_eq!(
            typed_path("/storage/emulated/legacy/DCIM").as_deref(),
            Some("storage/emulated/legacy/DCIM"),
            "only a numbered user is the root"
        );
        assert_eq!(typed_path("sdcardfolder/x").as_deref(), Some("sdcardfolder/x"), "a whole name only");
        assert_eq!(typed_path("DCIM/../Android"), None, "no way out");
        assert_eq!(typed_path("./DCIM"), None);
        assert_eq!(typed_path(&"a/".repeat(40)), None, "too deep");
        assert_eq!(shown_path("DCIM/Camera"), "/DCIM/Camera");
        assert_eq!(shown_path(""), "/");
    }

    #[test]
    fn a_typed_path_answers_only_while_nothing_else_was_opened() {
        let mut s =
            State { folder: Folder { path: "/DCIM".into(), ..Folder::default() }, ..State::default() };
        let first = s.ask_typed();
        assert!(s.typed_still_wanted(0, first));
        s.navigated("/DCIM", true);
        assert!(s.typed_still_wanted(0, first), "a refresh of the folder shown leaves it");
        let second = s.ask_typed();
        assert!(!s.typed_still_wanted(0, first), "a second path typed replaces the first");
        assert!(s.typed_still_wanted(0, second));
        s.navigated("/Music", false);
        assert!(!s.typed_still_wanted(0, second), "opening another folder replaces it");
        let third = s.ask_typed();
        assert!(!s.typed_still_wanted(1, third), "another phone drops it");
    }

    #[test]
    fn a_move_names_around_whats_there_and_never_into_itself() {
        let paths = vec![
            "Download/report.pdf".to_owned(),
            "Download/Receipts".to_owned(),
            "Download/Report.PDF".to_owned(),
            "Download/report.pdf".to_owned(),
            "Documents/keep.txt".to_owned(),
            "../escape".to_owned(),
        ];
        let plan = plan_move(&paths, "Documents", &["REPORT.pdf".into()]);
        assert_eq!(
            plan,
            [
                ("Download/report.pdf".to_owned(), "Documents/report (2).pdf".to_owned()),
                ("Download/Receipts".to_owned(), "Documents/Receipts".to_owned()),
                ("Download/Report.PDF".to_owned(), "Documents/Report (3).PDF".to_owned()),
            ],
            "taken names get a number; the same path once; what's there already and bad paths stay"
        );
        // A folder can't go into itself or a folder in it.
        assert!(plan_move(&["Download".into()], "Download", &[]).is_empty());
        assert!(plan_move(&["Download".into()], "Download/Receipts", &[]).is_empty());
        assert_eq!(
            plan_move(&["Download".into()], "Downloads", &[]),
            [("Download".to_owned(), "Downloads/Download".to_owned())],
            "a folder whose name only starts the same"
        );
        // To the root.
        assert_eq!(
            plan_move(&["DCIM/a.jpg".into()], "", &[]),
            [("DCIM/a.jpg".to_owned(), "a.jpg".to_owned())]
        );
    }

    #[test]
    fn a_move_says_what_happened() {
        let one = MoveReport {
            moved: 1,
            single: Some("a.jpg".into()),
            to: "/DCIM".into(),
            ..MoveReport::default()
        };
        assert_eq!(one.message().as_deref(), Some("Moved a.jpg to /DCIM."));
        let some = MoveReport { moved: 2, failed: 1, to: "/DCIM".into(), ..MoveReport::default() };
        assert_eq!(some.message().as_deref(), Some("Moved 2 items to /DCIM. 1 couldn't be moved."));
        assert_eq!(MoveReport::default().message(), None, "nothing done, nothing said");
    }

    #[test]
    fn a_delete_says_what_happened() {
        let report = DeleteReport { trashed: 2, ..DeleteReport::default() };
        assert!(report.message().is_some());
        assert_eq!(DeleteReport::default().message(), None, "nothing done, nothing said");
        let report = DeleteReport { untrashable: vec!["a.pdf".into()], ..DeleteReport::default() };
        assert_eq!(report.message(), None, "what waits is asked about in the list");
    }

    #[test]
    fn reserve_avoids_case_only_collisions_and_dangling_symlinks() {
        let dir = tempfile::tempdir().unwrap();
        let mut taken = HashSet::new();

        // Files and folders differing only in case get numbered names so saving on
        // Windows or macOS never silently overwrites or merges them.
        let first = reserve(dir.path(), "Notes.txt", &mut taken);
        let second = reserve(dir.path(), "notes.txt", &mut taken);
        assert_eq!(first, dir.path().join("Notes.txt"));
        assert_eq!(second, dir.path().join("notes (2).txt"));

        let folder_a = reserve(dir.path(), "Work", &mut taken);
        let folder_b = reserve(dir.path(), "work", &mut taken);
        assert_eq!(folder_a, dir.path().join("Work"));
        assert_eq!(folder_b, dir.path().join("work (2)"));

        // A dangling symlink (or broken NTFS junction on Windows) is treated as
        // occupied rather than overwritten/followed.
        let link = dir.path().join("report.txt");
        let missing_target = dir.path().join("nonexistent-target.txt");
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&missing_target, &link).unwrap();
            assert!(!link.exists());
            let reserved = reserve(dir.path(), "report.txt", &mut taken);
            assert_eq!(reserved, dir.path().join("report (2).txt"));
        }
        #[cfg(windows)]
        {
            let target_dir = dir.path().join("temp-junction-target");
            std::fs::create_dir(&target_dir).unwrap();
            let junction = dir.path().join("linked-folder");
            let status = std::process::Command::new("cmd")
                .args(["/C", "mklink", "/J"])
                .arg(&junction)
                .arg(&target_dir)
                .status()
                .unwrap();
            assert!(status.success());
            std::fs::remove_dir(&target_dir).unwrap();
            assert!(!junction.exists(), "junction target is gone");
            let reserved = reserve(dir.path(), "linked-folder", &mut taken);
            assert_eq!(reserved, dir.path().join("linked-folder (2)"));
            if std::os::windows::fs::symlink_file(&missing_target, &link).is_ok() {
                let reserved = reserve(dir.path(), "report.txt", &mut taken);
                assert_eq!(reserved, dir.path().join("report (2).txt"));
            }
        }
    }

    #[tokio::test]
    async fn open_exclusive_dest_refuses_existing_file_and_dangling_symlink_without_touching_them() {
        let dir = tempfile::tempdir().unwrap();
        let existing = dir.path().join("keep.txt");
        std::fs::write(&existing, b"original").unwrap();

        let mut created = false;
        let err = open_exclusive_dest(dir.path(), &existing, &mut created).await.unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::AlreadyExists);
        assert!(!created, "pre-existing file must not be marked created for error cleanup");
        assert_eq!(std::fs::read(&existing).unwrap(), b"original");

        let fresh = dir.path().join("sub").join("fresh.txt");
        let _file = open_exclusive_dest(dir.path(), &fresh, &mut created).await.unwrap();
        assert!(created);

        let outside = dir.path().join("outside-target.txt");
        let dangling = dir.path().join("dangling.txt");
        let created_file_link = {
            #[cfg(unix)]
            {
                std::os::unix::fs::symlink(&outside, &dangling).unwrap();
                true
            }
            #[cfg(windows)]
            {
                std::os::windows::fs::symlink_file(&outside, &dangling).is_ok()
            }
        };
        if created_file_link {
            let mut link_created = false;
            let err = open_exclusive_dest(dir.path(), &dangling, &mut link_created).await.unwrap_err();
            assert_eq!(err.kind(), std::io::ErrorKind::AlreadyExists);
            assert!(!link_created);
            assert!(!outside.exists(), "dangling symlink target must never be created");
        }
    }

    #[tokio::test]
    async fn ensure_dir_under_and_open_exclusive_dest_refuse_dir_symlinks_and_junctions() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("dest");
        let outside = dir.path().join("outside");
        std::fs::create_dir(&root).unwrap();
        std::fs::create_dir(&outside).unwrap();

        let linked = root.join("linked");
        #[cfg(unix)]
        std::os::unix::fs::symlink(&outside, &linked).unwrap();
        #[cfg(windows)]
        {
            let status = std::process::Command::new("cmd")
                .args(["/C", "mklink", "/J"])
                .arg(&linked)
                .arg(&outside)
                .status()
                .unwrap();
            assert!(status.success());
        }

        assert!(ensure_dir_under(&root, &linked).await.is_err());
        assert!(ensure_dir_under(&root, &linked.join("nested")).await.is_err());
        assert!(!outside.join("nested").exists(), "must not create directories through a symlink/junction");

        let mut created = false;
        let err = open_exclusive_dest(&root, &linked.join("escape.txt"), &mut created).await.unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::AlreadyExists);
        assert!(!created);
        assert!(!outside.join("escape.txt").exists(), "must not write files through a symlink/junction");

        let err = open_exclusive_dest(&root, &linked.join("nested").join("escape.txt"), &mut created)
            .await
            .unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::AlreadyExists);
        assert!(!created);
        assert!(!outside.join("nested").exists());

        // Normal nested directories under `root` still succeed one level at a time.
        let nested = root.join("a").join("b");
        ensure_dir_under(&root, &nested).await.unwrap();
        assert!(nested.is_dir());
    }
}
