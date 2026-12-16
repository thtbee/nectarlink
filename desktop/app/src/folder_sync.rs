// SPDX-License-Identifier: GPL-3.0-or-later
//! Folder Sync (§3.6 P2): one-way (Phone → PC) and two-way folder
//! synchronization over the NectarLink storage service (`storage.list`,
//! `storage.read`, `storage.write`), with conflict-safe renaming so neither
//! side's edits are ever lost.

use crate::i18n::tr;
use std::{
    collections::{HashMap, HashSet},
    hash::{DefaultHasher, Hash, Hasher},
    path::{Component, Path, PathBuf},
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use nectarlink_core::{ConnectionPath, DeviceId, LinkState, Node, NodeEvent};
use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;

use crate::{core_host, settings};

/// User-configured folder synchronization rule persisted in `settings.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderSyncRule {
    pub id: String,
    pub phone_id: String,
    /// Relative path on the phone (e.g. `"DCIM/Camera"` or `"Download"`).
    pub phone_folder: String,
    /// Absolute path on this PC (e.g. `"C:\\Users\\Alice\\Pictures\\Phone"`).
    pub pc_folder: String,
    /// [`MODE_PHONE_TO_PC`], [`MODE_PC_TO_PHONE`] or [`MODE_TWO_WAY`].
    pub mode: String,
    pub enabled: bool,
    /// A synced file removed on the side it's copied from also leaves the other: the
    /// PC's goes to the Recycle Bin, the phone's to its trash where Android has one.
    /// Not for PC to phone.
    #[serde(default)]
    pub remove_deleted: bool,
    /// Gitignore-style patterns (relative to the synced folder root) to skip on
    /// both the phone and PC. Negation (`!pattern`) re-includes matching paths,
    /// including specific dotfiles when [`include_dotfiles`](Self::include_dotfiles)
    /// is false.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ignore_patterns: Vec<String>,
    /// Sync dot-prefixed files and folders (such as `.env` or `.config`) unless
    /// excluded by [`ignore_patterns`](Self::ignore_patterns). Off by default,
    /// matching earlier releases.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub include_dotfiles: bool,
}

impl FolderSyncRule {
    /// Compiles this rule's ignore patterns and dotfile setting into a matcher
    /// evaluated identically on both the phone and PC listings.
    pub fn ignore_matcher(&self) -> IgnoreMatcher {
        IgnoreMatcher::new(&self.ignore_patterns, self.include_dotfiles)
    }
}

/// Maximum number of ignore pattern lines stored per folder sync rule.
pub const MAX_IGNORE_PATTERNS: usize = 500;
/// Maximum byte length of a single ignore pattern line.
pub const MAX_IGNORE_PATTERN_BYTES: usize = 512;

/// Splits a multiline ignore-pattern string into saved pattern lines.
/// Blank lines are dropped; `#` comments and pattern order are preserved.
pub fn parse_ignore_patterns(raw: &str) -> Vec<String> {
    raw.lines()
        .map(|line| line.trim_end_matches('\r'))
        .filter(|line| !line.trim().is_empty())
        .take(MAX_IGNORE_PATTERNS)
        .map(|line| {
            if line.len() <= MAX_IGNORE_PATTERN_BYTES {
                line.to_owned()
            } else {
                let mut end = MAX_IGNORE_PATTERN_BYTES;
                while end > 0 && !line.is_char_boundary(end) {
                    end -= 1;
                }
                line[..end].to_owned()
            }
        })
        .collect()
}

/// Validates a multiline ignore-pattern string with `ignore::gitignore`,
/// returning `(1-based line number, message)` for the first invalid pattern.
pub fn validate_ignore_patterns(raw: &str) -> Option<(usize, String)> {
    let mut builder = ignore::gitignore::GitignoreBuilder::new("");
    let _ = builder.case_insensitive(cfg!(windows));
    builder.allow_unclosed_class(false);
    for (idx, raw_line) in raw.lines().enumerate() {
        let line = raw_line.trim_end_matches('\r');
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        if let Err(err) = builder.add_line(None, line) {
            return Some((idx + 1, err.to_string()));
        }
    }
    if let Err(err) = builder.build() {
        return Some((1, err.to_string()));
    }
    None
}

/// Names owned by NectarLink itself that are never synced regardless of user
/// ignore patterns or `include_dotfiles`.
fn is_internal_sync_name(name: &str) -> bool {
    name.starts_with(".nectarlink")
        || name.ends_with(".nectarlink.part")
        || name.ends_with(".nectarlink-part")
        || name.contains(" (conflict-")
}

/// Collects literal ancestor directory prefixes that contain a dot-prefixed
/// segment from a negated (`!`) pattern, e.g. `!.config/settings.json` records
/// `.config` so traversal enters `.config` without descending into unrelated
/// dot-directories such as `.git`.
fn collect_dot_ancestors(pattern: &str, case_insensitive: bool, out: &mut HashSet<String>) {
    let trimmed = pattern.trim_start_matches('/').trim_end_matches('/');
    let parts: Vec<&str> = trimmed.split('/').filter(|p| !p.is_empty()).collect();
    if parts.len() < 2 {
        return;
    }
    let mut prefix = String::new();
    let mut saw_dot = false;
    for part in &parts[..parts.len() - 1] {
        if part.contains(['*', '?', '[', ']']) {
            break;
        }
        if !prefix.is_empty() {
            prefix.push('/');
        }
        prefix.push_str(part);
        if part.starts_with('.') {
            saw_dot = true;
        }
        if saw_dot {
            let key = if case_insensitive { sync_key(&prefix) } else { prefix.clone() };
            out.insert(key);
        }
    }
}

/// Compiled per-folder ignore and dotfile rules evaluated identically on both
/// the phone and PC listings.
#[derive(Debug, Clone)]
pub struct IgnoreMatcher {
    user: ignore::gitignore::Gitignore,
    include_dotfiles: bool,
    case_insensitive: bool,
    whitelisted_dot_ancestors: HashSet<String>,
}

impl Default for IgnoreMatcher {
    fn default() -> Self {
        Self::new(&[], false)
    }
}

impl IgnoreMatcher {
    /// Builds a matcher using platform case sensitivity (`true` on Windows).
    pub fn new(patterns: &[String], include_dotfiles: bool) -> Self {
        Self::with_case_insensitive(patterns, include_dotfiles, cfg!(windows))
    }

    /// Builds a matcher with explicit case sensitivity.
    pub fn with_case_insensitive(
        patterns: &[String],
        include_dotfiles: bool,
        case_insensitive: bool,
    ) -> Self {
        let mut builder = ignore::gitignore::GitignoreBuilder::new("");
        let _ = builder.case_insensitive(case_insensitive);
        builder.allow_unclosed_class(false);
        let mut whitelisted_dot_ancestors = HashSet::new();
        for raw in patterns {
            let line = raw.trim_end_matches('\r');
            if line.trim().is_empty() || line.starts_with('#') {
                continue;
            }
            if builder.add_line(None, line).is_ok()
                && !include_dotfiles
                && let Some(rest) = line.strip_prefix('!')
            {
                collect_dot_ancestors(rest, case_insensitive, &mut whitelisted_dot_ancestors);
            }
        }
        let user = builder.build().unwrap_or_else(|_| ignore::gitignore::Gitignore::empty());
        Self { user, include_dotfiles, case_insensitive, whitelisted_dot_ancestors }
    }

    /// Whether `rel_path` (slash-separated, relative to the synced folder root)
    /// is excluded from synchronization.
    pub fn is_ignored(&self, rel_path: &str, is_dir: bool) -> bool {
        let parts: Vec<&str> = rel_path.split('/').filter(|p| !p.is_empty()).collect();
        if parts.is_empty() {
            return false;
        }
        // Gitignore invariant: once a user ignore rule excludes an ancestor
        // directory (such as `build/` or `.git/`), nothing inside it can be
        // re-included by a later `!` rule.
        let mut prefix = String::new();
        for part in &parts[..parts.len() - 1] {
            if !prefix.is_empty() {
                prefix.push('/');
            }
            prefix.push_str(part);
            if self.user.matched(Path::new(&prefix), true).is_ignore() {
                return true;
            }
        }
        match self.user.matched(Path::new(rel_path), is_dir) {
            ignore::Match::Ignore(_) => return true,
            ignore::Match::Whitelist(_) => return false,
            ignore::Match::None => {}
        }
        if self.include_dotfiles {
            return false;
        }
        // Default dotfile rule: skip any dot-prefixed component unless that
        // component (or the full path above) was explicitly whitelisted with `!`.
        prefix.clear();
        for (idx, part) in parts.iter().enumerate() {
            if !prefix.is_empty() {
                prefix.push('/');
            }
            prefix.push_str(part);
            if part.starts_with('.') {
                let seg_is_dir = is_dir || idx + 1 < parts.len();
                if !self.user.matched(Path::new(&prefix), seg_is_dir).is_whitelist() {
                    return true;
                }
            }
        }
        false
    }

    /// Whether directory traversal should descend into `rel_dir`.
    /// Directories matched by a user ignore pattern (such as `build/` or `.git/`)
    /// are pruned immediately; a dot-directory excluded only by the default
    /// dotfile rule is entered only when a `!` pattern targets a path inside it.
    pub fn should_descend_dir(&self, rel_dir: &str) -> bool {
        if self.user.matched_path_or_any_parents(Path::new(rel_dir), true).is_ignore() {
            return false;
        }
        if !self.is_ignored(rel_dir, true) {
            return true;
        }
        let key = if self.case_insensitive { sync_key(rel_dir) } else { rel_dir.to_owned() };
        self.whitelisted_dot_ancestors.contains(&key)
    }
}

/// Sync keys of files and pruned directories excluded by [`IgnoreMatcher`] during
/// a scan, so newly-ignored entries stop syncing without ever being deleted on
/// the other side (even when casing differs across filesystems).
#[derive(Debug, Default, Clone)]
struct IgnoredEntries {
    files: HashSet<String>,
    dirs: HashSet<String>,
}

impl IgnoredEntries {
    fn extend(&mut self, other: Self) {
        self.files.extend(other.files);
        self.dirs.extend(other.dirs);
    }

    fn covers_key(&self, key: &str, matcher: &IgnoreMatcher) -> bool {
        if self.files.contains(key) || matcher.is_ignored(key, false) {
            return true;
        }
        self.dirs
            .iter()
            .any(|dir| key == dir || key.strip_prefix(dir.as_str()).is_some_and(|rest| rest.starts_with('/')))
    }
}

pub const MODE_PHONE_TO_PC: &str = "one_way_phone_to_pc";

/// The notification group for a sync in progress (#491); its key is the rule's ID.
pub const TOAST_GROUP: &str = "folder_sync";

/// `base` with the phone folder's own name added (`DCIM/Camera` in
/// `D:\\Phone` is `D:\\Phone\\Camera`), for "Keep each folder's name" (#491).
pub fn pc_folder_keeping_name(base: &str, phone_folder: &str) -> Option<String> {
    let path = phone_folder_path(phone_folder)?;
    let name = path.rsplit('/').next().unwrap_or(&path);
    let base = base.trim().trim_end_matches(['/', '\\']);
    if base.is_empty() {
        return None;
    }
    // Already ends in that name: picked that folder itself.
    if base.rsplit(['/', '\\']).next().is_some_and(|last| last.eq_ignore_ascii_case(name)) {
        return Some(base.to_owned());
    }
    Some(PathBuf::from(base).join(name).to_string_lossy().into_owned())
}

/// Shows (`first`) or moves the notification for a sync of `rule` in progress.
fn show_progress(rule: &FolderSyncRule, phone: &str, done: usize, total: usize, first: bool) {
    let status = tr!("FolderSync", "Syncing with %1", phone);
    let label = tr!("FolderSync", "%1 of %2 files", done, total);
    let progress = crate::platform::toast::Progress {
        status,
        value: Some(if total == 0 { 1.0 } else { done as f64 / total as f64 }),
        label,
    };
    if first {
        crate::platform::toast::show(crate::platform::toast::Toast {
            device: TOAST_GROUP.into(),
            key: rule.id.clone(),
            title: rule.phone_folder.clone(),
            body: rule.pc_folder.clone(),
            attribution: "NectarLink".into(),
            icon: None,
            image: None,
            actions: Vec::new(),
            reply: None,
            silent: true,
            progress: Some(progress),
            call: false,
            persistent: false,
        });
    } else {
        crate::platform::toast::update_progress(TOAST_GROUP, &rule.id, progress);
    }
}
pub const MODE_PC_TO_PHONE: &str = "one_way_pc_to_phone";
pub const MODE_TWO_WAY: &str = "two_way";

/// Metadata for a single file compared during folder synchronization.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncEntry {
    pub rel_path: String,
    pub size: u64,
    pub modified_ms: i64,
}

/// Reconciliation action produced by [`plan_two_way_sync`]. Each side's path
/// is spelled as that side has it: the two can differ in case or accents.
/// A conflict is a file both sides may have changed. The phone's copy takes
/// the PC's place, and the PC's is kept as `conflict_rel_path` (or a free name
/// beside it) unless the two hold the same bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SyncAction {
    PullToPc { phone_path: String, pc_path: String },
    PushToPhone { pc_path: String, phone_path: String },
    ConflictRenamePcAndPull { phone_path: String, pc_path: String, conflict_rel_path: String },
}

impl SyncAction {
    fn key(&self) -> String {
        match self {
            Self::PullToPc { phone_path, .. } | Self::ConflictRenamePcAndPull { phone_path, .. } => {
                sync_key(phone_path)
            }
            Self::PushToPhone { pc_path, .. } => sync_key(pc_path),
        }
    }
}

/// How a file is matched across the two sides. The phone's shared storage
/// ignores case and how accents are encoded, and Windows ignores case, so
/// `Rock/Canción.mp3` and `rock/Cancio\u{301}n.mp3` are one file to both.
pub fn sync_key(rel_path: &str) -> String {
    rel_path.chars().flat_map(char::to_lowercase).nfc().collect()
}

/// A synced file as each side had it when they last matched. The two dates
/// can differ for good: a phone that can't keep a copy's date gives it the
/// time it was written, and that copy is still the same file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "SavedSynced", into = "SavedSynced")]
pub struct Synced {
    pub size: u64,
    pub phone_ms: i64,
    pub pc_ms: i64,
    /// Kept while its name was [shared](ambiguous_keys). The file left under
    /// that name may be the one never synced, so the record can't speak for it:
    /// nothing is removed or replaced on its word. Cleared once the copies are
    /// compared byte for byte, or a copy goes across.
    pub unverified: bool,
}

/// How [`Synced`] is kept on disk. Before 0.1.6 one date stood for both sides.
/// A record not yet [verified](Synced::unverified) carries a fourth field.
#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum SavedSynced {
    Unverified(u64, i64, i64, bool),
    Sides(u64, i64, i64),
    OneDate(u64, i64),
}

impl From<SavedSynced> for Synced {
    fn from(saved: SavedSynced) -> Self {
        let (size, phone_ms, pc_ms, unverified) = match saved {
            SavedSynced::Unverified(size, phone_ms, pc_ms, unverified) => (size, phone_ms, pc_ms, unverified),
            SavedSynced::Sides(size, phone_ms, pc_ms) => (size, phone_ms, pc_ms, false),
            SavedSynced::OneDate(size, ms) => (size, ms, ms, false),
        };
        Self { size, phone_ms, pc_ms, unverified }
    }
}

impl From<Synced> for SavedSynced {
    fn from(s: Synced) -> Self {
        if s.unverified {
            Self::Unverified(s.size, s.phone_ms, s.pc_ms, true)
        } else {
            Self::Sides(s.size, s.phone_ms, s.pc_ms)
        }
    }
}

impl Synced {
    pub fn new(size: u64, phone_ms: i64, pc_ms: i64) -> Self {
        Self { size, phone_ms, pc_ms, unverified: false }
    }

    pub fn of(phone: &SyncEntry, pc: &SyncEntry) -> Self {
        Self::new(phone.size, phone.modified_ms, pc.modified_ms)
    }

    fn phone_unchanged(&self, phone: &SyncEntry) -> bool {
        matches_state(phone, (self.size, self.phone_ms))
    }

    fn pc_unchanged(&self, pc: &SyncEntry) -> bool {
        matches_state(pc, (self.size, self.pc_ms))
    }
}

/// What a rule last synced, by [`sync_key`].
pub type Baseline = HashMap<String, Synced>;

/// The record for `key` that can be acted on: none while it's
/// [unverified](Synced::unverified).
fn trusted<'a>(last_synced: &'a Baseline, key: &str) -> Option<&'a Synced> {
    last_synced.get(key).filter(|s| !s.unverified)
}

fn unverified(last_synced: &Baseline, key: &str) -> bool {
    last_synced.get(key).is_some_and(|s| s.unverified)
}

type RuleBaselineMap = HashMap<String, Baseline>;

static LAST_SYNCED: OnceLock<Mutex<RuleBaselineMap>> = OnceLock::new();

/// A phone folder as typed or picked (`DCIM/Camera`, `/Download/`,
/// `Documents\Notes`, `/storage/emulated/0/Download`), relative to the
/// phone's storage and tidied; `None` for an empty path or one that climbs
/// out with `..`.
pub fn phone_folder_path(raw: &str) -> Option<String> {
    let parts: Vec<&str> =
        raw.split(['/', '\\']).map(str::trim).filter(|p| !p.is_empty() && *p != ".").collect();
    // Typed from the storage's root, as file managers show paths
    // (`/storage/emulated/0/Download`): folders on the phone are sent
    // relative to it, and the phone looked for `storage/emulated/0/Download`
    // inside it, where it isn't (#1166). The Files page's path bar does the same.
    let parts = &parts[crate::phone_files::storage_root_len(&parts)..];
    (!parts.is_empty() && !parts.contains(&"..")).then(|| parts.join("/"))
}

/// A rule's phone folder as the phone's storage takes it: relative, without
/// the storage root that rules saved before #1166 may still start with.
/// `None` when nothing is left: a rule saved as the root alone
/// (`storage/emulated/0`, `sdcard`) named a folder that couldn't be read
/// then, and mustn't become the whole of the phone's storage now.
fn phone_storage_relative(folder: &str) -> Option<String> {
    let parts: Vec<&str> = folder.split('/').filter(|p| !p.is_empty()).collect();
    let root = crate::phone_files::storage_root_len(&parts);
    (root == 0 || root < parts.len()).then(|| parts[root..].join("/"))
}

/// Where `phone_folder` could go on this PC: photos and screenshots in
/// Pictures, music in Music, videos in Videos, anything else in Documents,
/// each in a "Phone <name>" folder.
pub fn suggested_pc_folder(phone_folder: &str) -> Option<PathBuf> {
    let path = phone_folder_path(phone_folder)?;
    let lower = path.to_ascii_lowercase();
    let name = path.rsplit('/').next().unwrap_or(&path);
    let base = if lower.starts_with("dcim") || lower.starts_with("pictures") {
        dirs::picture_dir()
    } else if lower.starts_with("music") {
        dirs::audio_dir()
    } else if lower.starts_with("movies") {
        dirs::video_dir()
    } else {
        dirs::document_dir()
    }?;
    Some(base.join(format!("Phone {name}")))
}

/// Publish the new folders and forget the old baseline together, before another pass can commit.
pub fn replace_rules(rules: Vec<FolderSyncRule>, forgotten: &str) {
    let mut map = baselines().lock().unwrap_or_else(|e| e.into_inner());
    settings::set_folder_sync_rules(rules);
    map.remove(forgotten);
    backoff().forget_rule(forgotten);
    save_baselines(&map);
}

fn still_syncing(rule: &FolderSyncRule, rules: &[FolderSyncRule]) -> bool {
    rules.iter().any(|r| {
        r.id == rule.id
            && r.phone_id == rule.phone_id
            && r.phone_folder == rule.phone_folder
            && r.pc_folder == rule.pc_folder
    })
}

fn baselines() -> &'static Mutex<RuleBaselineMap> {
    LAST_SYNCED.get_or_init(|| {
        let saved: Option<RuleBaselineMap> =
            std::fs::read(baselines_path()).ok().and_then(|b| serde_json::from_slice(&b).ok());
        Mutex::new(saved.map(keyed).unwrap_or_default())
    })
}

/// Files kept by path before 0.1.6 are looked up by [`sync_key`] now. Two
/// paths that share a key were two files, and neither one's record can stand
/// for the other, so both are dropped.
fn keyed(saved: RuleBaselineMap) -> RuleBaselineMap {
    saved
        .into_iter()
        .map(|(rule, files)| {
            let mut out = Baseline::with_capacity(files.len());
            let mut shared = HashSet::new();
            for (path, synced) in files {
                let key = sync_key(&path);
                if out.insert(key.clone(), synced).is_some() {
                    shared.insert(key);
                }
            }
            out.retain(|key, _| !shared.contains(key));
            (rule, out)
        })
        .collect()
}

fn baselines_path() -> PathBuf {
    core_host::host().data_dir.join("folder-sync-state.json")
}

/// Kept across restarts, so a file removed while the app was closed is still
/// recognised as removed rather than as one that was never synced.
fn save_baselines(map: &std::sync::MutexGuard<'_, RuleBaselineMap>) {
    // Keep the map locked from snapshot through rename so saves cannot overtake one another.
    let bytes = serde_json::to_vec(&**map);
    let path = baselines_path();
    let tmp = path.with_extension("json.tmp");
    let saved = bytes
        .map_err(std::io::Error::other)
        .and_then(|bytes| std::fs::write(&tmp, bytes))
        .and_then(|()| std::fs::rename(&tmp, &path));
    if let Err(error) = saved {
        tracing::warn!(%error, "can't save what folder sync last synced");
    }
}

/// Formats a conflict-safe relative path by inserting
/// ` (conflict-<date_yyyymmdd>-<hostname>)` before the file extension.
pub fn conflict_file_name(rel_path: &str, date_yyyymmdd: &str, hostname: &str) -> String {
    let clean_host: String =
        hostname.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').take(32).collect();
    let host = if clean_host.is_empty() { "PC" } else { &clean_host };
    let suffix = format!(" (conflict-{date_yyyymmdd}-{host})");

    let (dir_prefix, file_name) = match rel_path.rfind('/') {
        Some(idx) => (&rel_path[..=idx], &rel_path[idx + 1..]),
        None => ("", rel_path),
    };

    match file_name.rfind('.') {
        Some(dot) if dot > 0 => {
            let stem = &file_name[..dot];
            let ext = &file_name[dot..];
            format!("{dir_prefix}{stem}{suffix}{ext}")
        }
        _ => format!("{dir_prefix}{file_name}{suffix}"),
    }
}

fn current_date_yyyymmdd() -> String {
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    // Civil date from Unix days (Howard Hinnant's algorithm).
    let z = secs.div_euclid(86_400) + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u32;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    format!("{year:04}{m:02}{d:02}")
}

fn matches_state(entry: &SyncEntry, state: (u64, i64)) -> bool {
    entry.size == state.0 && (entry.modified_ms - state.1).abs() <= 2_000
}

/// Whether the two sides' copies look like the same file.
fn look_alike(phone: &SyncEntry, pc: &SyncEntry) -> bool {
    matches_state(phone, (pc.size, pc.modified_ms))
}

/// Keys that two files on one side share. Windows can keep both encodings of
/// `é` side by side, and a folder can be set to tell case apart. The other side
/// holds at most one file under such a key, so no copy, replacement or removal
/// can be matched to the right one. Nothing under these keys is touched or
/// recorded as synced until only one is left.
pub fn ambiguous_keys(phone_files: &[SyncEntry], pc_files: &[SyncEntry]) -> HashSet<String> {
    let mut ambiguous = HashSet::new();
    for side in [phone_files, pc_files] {
        let mut seen = HashSet::with_capacity(side.len());
        for e in side {
            let key = sync_key(&e.rel_path);
            if !seen.insert(key.clone()) {
                ambiguous.insert(key);
            }
        }
    }
    ambiguous
}

/// Files by [`sync_key`], leaving out the `ambiguous` ones.
fn by_key<'a>(files: &'a [SyncEntry], ambiguous: &HashSet<String>) -> HashMap<String, &'a SyncEntry> {
    files.iter().map(|e| (sync_key(&e.rel_path), e)).filter(|(key, _)| !ambiguous.contains(key)).collect()
}

/// What should leave the PC because it's gone from the phone. Only a file we
/// synced before and that nobody has changed on the PC since, so nothing that's
/// only ever been on the PC is touched. An empty phone folder removes nothing: a
/// missing folder or storage permission looks the same as one emptied on purpose.
/// Neither does a file that shares its key with another (see [`ambiguous_keys`]),
/// or did since it was last synced: the record could be the other file's.
pub fn plan_removals(
    phone_files: &[SyncEntry],
    pc_files: &[SyncEntry],
    last_synced: &Baseline,
) -> Vec<String> {
    removals_from(pc_files, phone_files, last_synced, Synced::pc_unchanged)
}

/// Files on `side` gone from `other` that `unchanged` finds as last synced.
fn removals_from(
    side: &[SyncEntry],
    other: &[SyncEntry],
    last_synced: &Baseline,
    unchanged: fn(&Synced, &SyncEntry) -> bool,
) -> Vec<String> {
    if side.is_empty() || other.is_empty() {
        return Vec::new();
    }
    let ambiguous = ambiguous_keys(side, other);
    let other_keys: HashSet<String> = other.iter().map(|e| sync_key(&e.rel_path)).collect();
    side.iter()
        .filter(|e| {
            let key = sync_key(&e.rel_path);
            !ambiguous.contains(&key)
                && !other_keys.contains(&key)
                && trusted(last_synced, &key).is_some_and(|base| unchanged(base, e))
        })
        .map(|e| e.rel_path.clone())
        .collect()
}

/// Most of a folder vanishing at once looks like a moved or missing folder rather
/// than someone deleting files, so a pass past this size and share removes nothing.
const MANY_REMOVALS: usize = 10;

fn too_many_removals(removals: usize, synced: usize) -> bool {
    removals > MANY_REMOVALS && removals * 2 > synced
}

/// Both ways: what should leave the PC, and what should leave the phone. Each is a
/// file synced before, gone from one side and unchanged on the other. A file changed
/// since is copied back instead. See [`plan_removals`] for why an empty side removes nothing.
pub fn plan_two_way_removals(
    phone_files: &[SyncEntry],
    pc_files: &[SyncEntry],
    last_synced: &Baseline,
) -> (Vec<String>, Vec<String>) {
    let from_pc = plan_removals(phone_files, pc_files, last_synced);
    let from_phone = removals_from(phone_files, pc_files, last_synced, Synced::phone_unchanged);
    if too_many_removals(from_pc.len() + from_phone.len(), last_synced.len()) {
        return (Vec::new(), Vec::new());
    }
    (from_pc, from_phone)
}

/// Drops copy actions for files already scheduled for removal in this pass so
/// a removed file isn't copied back from the side it's leaving.
fn filter_removed_actions(
    actions: Vec<SyncAction>,
    removals: &[String],
    phone_removals: &[String],
) -> Vec<SyncAction> {
    if removals.is_empty() && phone_removals.is_empty() {
        return actions;
    }
    let removal_set: HashSet<String> = removals.iter().map(|p| sync_key(p)).collect();
    let phone_removal_set: HashSet<String> = phone_removals.iter().map(|p| sync_key(p)).collect();
    actions
        .into_iter()
        .filter(|action| match action {
            SyncAction::PullToPc { .. } => !phone_removal_set.contains(&action.key()),
            SyncAction::PushToPhone { .. } => !removal_set.contains(&action.key()),
            SyncAction::ConflictRenamePcAndPull { .. } => true,
        })
        .collect()
}

fn under_skipped_symlink(rel_path: &str, skipped_symlinks: &[String]) -> bool {
    if skipped_symlinks.is_empty() {
        return false;
    }
    let key = sync_key(rel_path);
    skipped_symlinks
        .iter()
        .any(|s| key == *s || key.strip_prefix(s.as_str()).is_some_and(|rest| rest.starts_with('/')))
}

fn filter_symlink_actions(actions: Vec<SyncAction>, skipped_symlinks: &[String]) -> Vec<SyncAction> {
    if skipped_symlinks.is_empty() {
        return actions;
    }
    actions
        .into_iter()
        .filter(|action| match action {
            SyncAction::PullToPc { pc_path, .. } | SyncAction::PushToPhone { pc_path, .. } => {
                !under_skipped_symlink(pc_path, skipped_symlinks)
            }
            SyncAction::ConflictRenamePcAndPull { pc_path, conflict_rel_path, .. } => {
                !under_skipped_symlink(pc_path, skipped_symlinks)
                    && !under_skipped_symlink(conflict_rel_path, skipped_symlinks)
            }
        })
        .collect()
}

fn filter_symlink_baseline(last_synced: &Baseline, skipped_symlinks: &[String]) -> Baseline {
    if skipped_symlinks.is_empty() {
        return last_synced.clone();
    }
    last_synced
        .iter()
        .filter(|(key, _)| !under_skipped_symlink(key, skipped_symlinks))
        .map(|(key, synced)| (key.clone(), *synced))
        .collect()
}

fn filter_ignored_actions(
    actions: Vec<SyncAction>,
    ignored: &IgnoredEntries,
    matcher: &IgnoreMatcher,
) -> Vec<SyncAction> {
    actions.into_iter().filter(|action| !ignored.covers_key(&action.key(), matcher)).collect()
}

fn filter_ignored_baseline(
    last_synced: &Baseline,
    ignored: &IgnoredEntries,
    matcher: &IgnoreMatcher,
) -> Baseline {
    last_synced
        .iter()
        .filter(|(key, _)| !ignored.covers_key(key, matcher))
        .map(|(key, synced)| (key.clone(), *synced))
        .collect()
}

/// Prunes baseline entries gone from both sides and records files currently in
/// sync across phone and PC. A file whose copies don't look alike keeps what
/// was recorded: its dates may differ for good (see [`Synced`]). An
/// [ambiguous](ambiguous_keys) key keeps its record, marked
/// [unverified](Synced::unverified): once one file is left under it, that may
/// be the one never synced. Copies that merely look alike don't clear the mark.
fn reconcile_baseline(
    mut last_synced: Baseline,
    phone_files: &[SyncEntry],
    pc_files: &[SyncEntry],
) -> Baseline {
    let ambiguous = ambiguous_keys(phone_files, pc_files);
    let phone_map = by_key(phone_files, &ambiguous);
    let pc_map = by_key(pc_files, &ambiguous);
    last_synced
        .retain(|key, _| ambiguous.contains(key) || phone_map.contains_key(key) || pc_map.contains_key(key));
    for (key, synced) in &mut last_synced {
        synced.unverified |= ambiguous.contains(key);
    }
    for (key, ph) in &phone_map {
        if let Some(pc) = pc_map.get(key).filter(|pc| look_alike(ph, pc))
            && !unverified(&last_synced, key)
        {
            last_synced.insert(key.clone(), Synced::of(ph, pc));
        }
    }
    last_synced
}

/// When a write to the phone ran, by this PC's clock, in Unix milliseconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct WriteWindow {
    from_ms: i64,
    to_ms: i64,
}

/// How far the phone's clock and this PC's may disagree about when a write ran.
const CLOCK_SLACK_MS: i64 = 5_000;

/// What a write to the phone leaves on both sides. A phone from 0.1.6 on
/// answers with the date the file really has, and that's the one recorded.
/// One before answers with the date asked for, whatever the file kept, so
/// `window` is kept to check its listing against (see [`keep_listed_phone_dates`]).
fn pushed(done: &nectarlink_core::StorageWriteDone, pc_ms: Option<i64>, window: WriteWindow) -> Copied {
    // The PC's date from before the copy: an edit made while it went across
    // is still an edit.
    let pc_ms = pc_ms.unwrap_or(done.modified);
    Copied { synced: Synced::new(done.size, done.modified, pc_ms), unsure: (!done.actual).then_some(window) }
}

/// Records the date the phone lists for each file just copied to a phone from
/// before 0.1.6 (by [`sync_key`]). A phone that can't set a file's date lists
/// the time it was written. A listed date outside the write's window isn't
/// taken: it can be an edit made on the phone since, and recording it would
/// hide that edit. Such a file is copied back once on the next pass instead.
fn keep_listed_phone_dates(baseline: &mut Baseline, pushed: &[(String, WriteWindow)], listed: &[SyncEntry]) {
    let listed = by_key(listed, &ambiguous_keys(listed, &[]));
    for (key, window) in pushed {
        if let (Some(synced), Some(entry)) = (baseline.get_mut(key), listed.get(key))
            && entry.size == synced.size
            && entry.modified_ms >= window.from_ms - CLOCK_SLACK_MS
            && entry.modified_ms <= window.to_ms + CLOCK_SLACK_MS
        {
            synced.phone_ms = entry.modified_ms;
        }
    }
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

/// Pure reconciliation planner for the one-way ([`MODE_PHONE_TO_PC`],
/// [`MODE_PC_TO_PHONE`]) and two-way ([`MODE_TWO_WAY`]) modes.
pub fn plan_two_way_sync(
    phone_files: &[SyncEntry],
    pc_files: &[SyncEntry],
    last_synced: &Baseline,
    mode: &str,
    pc_hostname: &str,
) -> Vec<SyncAction> {
    plan_two_way_sync_with_date(
        phone_files,
        pc_files,
        last_synced,
        mode,
        pc_hostname,
        &current_date_yyyymmdd(),
    )
}

pub fn plan_two_way_sync_with_date(
    phone_files: &[SyncEntry],
    pc_files: &[SyncEntry],
    last_synced: &Baseline,
    mode: &str,
    pc_hostname: &str,
    date_yyyymmdd: &str,
) -> Vec<SyncAction> {
    let ambiguous = ambiguous_keys(phone_files, pc_files);
    let phone_map = by_key(phone_files, &ambiguous);
    let pc_map = by_key(pc_files, &ambiguous);
    // Each file in path order. A key two files share on one side is left alone.
    let unique = |e: &(String, &SyncEntry)| !ambiguous.contains(&e.0);
    let phones: Vec<(String, &SyncEntry)> =
        phone_files.iter().map(|e| (sync_key(&e.rel_path), e)).filter(unique).collect();
    let pcs: Vec<(String, &SyncEntry)> =
        pc_files.iter().map(|e| (sync_key(&e.rel_path), e)).filter(unique).collect();

    let pull = |ph: &SyncEntry, pc: Option<&SyncEntry>| SyncAction::PullToPc {
        phone_path: ph.rel_path.clone(),
        pc_path: pc.unwrap_or(ph).rel_path.clone(),
    };
    let push = |pc: &SyncEntry, ph: Option<&SyncEntry>| SyncAction::PushToPhone {
        pc_path: pc.rel_path.clone(),
        phone_path: ph.unwrap_or(pc).rel_path.clone(),
    };
    let conflict = |ph: &SyncEntry, pc: &SyncEntry| SyncAction::ConflictRenamePcAndPull {
        phone_path: ph.rel_path.clone(),
        pc_path: pc.rel_path.clone(),
        conflict_rel_path: conflict_file_name(&pc.rel_path, date_yyyymmdd, pc_hostname),
    };
    // Neither side changed since they last matched, whatever their dates say.
    let in_sync = |key: &str, ph: &SyncEntry, pc: &SyncEntry| {
        trusted(last_synced, key).is_some_and(|base| base.phone_unchanged(ph) && base.pc_unchanged(pc))
    };

    let mut actions = Vec::new();

    if mode == MODE_PC_TO_PHONE {
        for (key, pc) in &pcs {
            let changed = match phone_map.get(key) {
                None => true,
                // Its name was shared: the PC's file may not be the one synced,
                // and alike dates don't prove the same bytes. The phone can't
                // hash a file, so comparing would read all of it across, which
                // costs what writing it does, and the PC's copy is the one the
                // phone keeps in this mode either way. Written once, it's
                // recorded as checked.
                Some(_) if unverified(last_synced, key) => true,
                Some(ph) => {
                    !in_sync(key, ph, pc)
                        && (pc.size != ph.size
                            || pc.modified_ms > ph.modified_ms + 2_000
                            // Same size, and older than the phone's copy: an edit
                            // with an old timestamp still counts.
                            || trusted(last_synced, key).is_some_and(|base| !base.pc_unchanged(pc)))
                }
            };
            if changed {
                actions.push(push(pc, phone_map.get(key).copied()));
            }
        }
        return actions;
    }

    if mode == MODE_PHONE_TO_PC {
        for (key, ph) in &phones {
            match pc_map.get(key) {
                None => actions.push(pull(ph, None)),
                // Its name was shared: the PC's file may not be the one synced.
                // The copy compares their bytes and keeps both if they differ.
                Some(pc) if unverified(last_synced, key) => actions.push(conflict(ph, pc)),
                Some(pc) => {
                    if !in_sync(key, ph, pc)
                        && !look_alike(ph, pc)
                        && (ph.size != pc.size || ph.modified_ms > pc.modified_ms + 2_000)
                    {
                        actions.push(pull(ph, Some(pc)));
                    }
                }
            }
        }
        return actions;
    }

    // Two-way mode:
    for (key, ph) in &phones {
        let Some(pc) = pc_map.get(key).copied() else {
            actions.push(pull(ph, None));
            continue;
        };
        // A record kept while the name was shared can't tell which file is
        // left, and alike dates don't prove the same bytes: settled as a
        // conflict, which compares them and keeps both if they differ.
        if look_alike(ph, pc) && !unverified(last_synced, key) {
            continue;
        }
        match trusted(last_synced, key) {
            Some(base) => match (!base.phone_unchanged(ph), !base.pc_unchanged(pc)) {
                (true, false) => actions.push(pull(ph, Some(pc))),
                (false, true) => actions.push(push(pc, Some(ph))),
                (true, true) => actions.push(conflict(ph, pc)),
                (false, false) => {}
            },
            // Never synced, or its record went with an older version or a
            // shared name: the dates can't say which side changed, and the
            // newer one may not be the one to keep. Both are kept unless they
            // hold the same bytes, which the copy checks before it makes a
            // conflict copy. So a first pass over two folders already alike
            // makes none.
            None => actions.push(conflict(ph, pc)),
        }
    }

    for (key, pc) in &pcs {
        if !phone_map.contains_key(key) {
            actions.push(push(pc, None));
        }
    }

    actions
}

/// Maximum subfolder nesting depth traversed during folder synchronization.
pub const MAX_SUBFOLDER_DEPTH: usize = 3;

const STREAM_CHUNK_SIZE: usize = 64 * 1024;

#[cfg(test)]
fn read_pc_entries(dir: &Path) -> Vec<SyncEntry> {
    read_pc_entries_filtered(dir, &IgnoreMatcher::default())
}

fn read_pc_entries_filtered(dir: &Path, matcher: &IgnoreMatcher) -> Vec<SyncEntry> {
    read_pc_entries_with_filter(dir, matcher).0
}

#[cfg(test)]
fn read_pc_entries_with_symlinks(dir: &Path) -> (Vec<SyncEntry>, Vec<String>) {
    let (entries, symlinks, _) = read_pc_entries_with_filter(dir, &IgnoreMatcher::default());
    (entries, symlinks)
}

fn read_pc_entries_with_filter(
    dir: &Path,
    matcher: &IgnoreMatcher,
) -> (Vec<SyncEntry>, Vec<String>, IgnoredEntries) {
    let mut out = Vec::new();
    let mut skipped_symlinks = Vec::new();
    let mut ignored = IgnoredEntries::default();
    read_pc_entries_inner(dir, "", 0, matcher, &mut out, &mut skipped_symlinks, &mut ignored);
    out.sort_by(|a, b| a.rel_path.cmp(&b.rel_path));
    (out, skipped_symlinks, ignored)
}

fn read_pc_entries_inner(
    dir: &Path,
    prefix: &str,
    depth: usize,
    matcher: &IgnoreMatcher,
    out: &mut Vec<SyncEntry>,
    skipped_symlinks: &mut Vec<String>,
    ignored: &mut IgnoredEntries,
) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for item in rd.flatten() {
        let Ok(name) = item.file_name().into_string() else {
            continue;
        };
        if is_internal_sync_name(&name) {
            continue;
        }
        let Ok(ft) = item.file_type() else {
            continue;
        };
        let rel_path = if prefix.is_empty() { name.clone() } else { format!("{prefix}/{name}") };
        if ft.is_symlink() {
            skipped_symlinks.push(sync_key(&rel_path));
            continue;
        }
        let Ok(meta) = item.metadata() else {
            continue;
        };
        if hidden_by_windows(&meta) {
            continue;
        }
        if ft.is_dir() {
            if matcher.should_descend_dir(&rel_path) {
                if depth < MAX_SUBFOLDER_DEPTH {
                    read_pc_entries_inner(
                        &item.path(),
                        &rel_path,
                        depth + 1,
                        matcher,
                        out,
                        skipped_symlinks,
                        ignored,
                    );
                }
            } else {
                ignored.dirs.insert(sync_key(&rel_path));
            }
            continue;
        }
        if !ft.is_file() {
            continue;
        }
        if matcher.is_ignored(&rel_path, false) {
            ignored.files.insert(sync_key(&rel_path));
            continue;
        }
        out.push(SyncEntry { rel_path, size: meta.len(), modified_ms: mtime_ms(&meta) });
    }
}

/// Resolves `rel_path` inside `pc_dir`, refusing path traversal, any symlink or
/// junction component along the path, non-directory parents, and any existing
/// ancestor whose canonical path escapes `pc_dir`.
fn resolve_inside_pc_dir(pc_dir: &Path, rel_path: &str) -> std::io::Result<PathBuf> {
    let canon_root = std::fs::canonicalize(pc_dir).ok();
    let mut parts = Vec::new();
    for component in Path::new(rel_path).components() {
        match component {
            Component::Normal(part) => parts.push(part),
            _ => {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidInput,
                    "path must stay relative inside the synced folder",
                ));
            }
        }
    }
    if parts.is_empty() {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "empty relative path"));
    }

    let mut cur = pc_dir.to_path_buf();
    let mut deepest_existing = pc_dir.to_path_buf();
    let mut missing_seen = false;
    for (idx, part) in parts.iter().enumerate() {
        let is_last = idx + 1 == parts.len();
        cur.push(part);
        if missing_seen {
            continue;
        }
        match std::fs::symlink_metadata(&cur) {
            Ok(meta) => {
                if meta.file_type().is_symlink() {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::InvalidInput,
                        "refusing to follow symlink inside synced folder",
                    ));
                }
                if !is_last && !meta.is_dir() {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::InvalidInput,
                        "parent inside synced folder is not a directory",
                    ));
                }
                deepest_existing = cur.clone();
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                missing_seen = true;
            }
            Err(e) => return Err(e),
        }
    }

    if canonical_escape(canon_root.as_deref(), &deepest_existing) {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "path escapes synced folder"));
    }
    Ok(cur)
}

/// A second check after the walk above, which already refuses every link along
/// the path. Some virtual drives (RAM disks and the like) can't be canonicalized
/// at all, so a failed canonicalize doesn't stop the sync; only a canonical path
/// that lands outside the synced folder does.
fn canonical_escape(canon_root: Option<&Path>, path: &Path) -> bool {
    match (canon_root, std::fs::canonicalize(path)) {
        (Some(root), Ok(canon)) => !canon.starts_with(root),
        _ => false,
    }
}

/// Ensures every parent directory of `rel_path` exists inside `pc_dir` without
/// traversing or creating through any symlink/junction, and verifies the final
/// path is not a symlink.
fn ensure_parent_dirs_inside_pc_dir(pc_dir: &Path, rel_path: &str) -> std::io::Result<PathBuf> {
    let dest = resolve_inside_pc_dir(pc_dir, rel_path)?;
    let canon_root = std::fs::canonicalize(pc_dir).ok();
    let parts: Vec<_> = Path::new(rel_path)
        .components()
        .filter_map(|c| match c {
            Component::Normal(part) => Some(part),
            _ => None,
        })
        .collect();
    let mut cur = pc_dir.to_path_buf();
    for part in parts.iter().take(parts.len().saturating_sub(1)) {
        cur.push(part);
        match std::fs::symlink_metadata(&cur) {
            Ok(meta) => {
                if meta.file_type().is_symlink() || !meta.is_dir() {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::InvalidInput,
                        "parent inside synced folder is a symlink or non-directory",
                    ));
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                if let Err(create_err) = std::fs::create_dir(&cur)
                    && create_err.kind() != std::io::ErrorKind::AlreadyExists
                {
                    return Err(create_err);
                }
                let meta = std::fs::symlink_metadata(&cur)?;
                if meta.file_type().is_symlink() || !meta.is_dir() {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::InvalidInput,
                        "parent inside synced folder is a symlink or non-directory",
                    ));
                }
            }
            Err(e) => return Err(e),
        }
    }
    if canonical_escape(canon_root.as_deref(), &cur) {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "parent escapes synced folder"));
    }
    if let Ok(meta) = std::fs::symlink_metadata(&dest)
        && meta.file_type().is_symlink()
    {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "refusing to follow symlink inside synced folder",
        ));
    }
    Ok(dest)
}

/// Removes a `.nectarlink.part` file only if its parent directory still stays
/// inside `pc_dir` without symlinks and the part path itself is a regular file.
fn safe_remove_part(pc_dir: &Path, pc_path: &str, part: &Path) {
    let parent_ok = match pc_path.rsplit_once('/') {
        Some((parent_rel, _)) => resolve_inside_pc_dir(pc_dir, parent_rel).is_ok(),
        None => pc_dir.is_dir(),
    };
    if parent_ok && std::fs::symlink_metadata(part).is_ok_and(|m| m.is_file()) {
        let _ = std::fs::remove_file(part);
    }
}

/// Windows' own files stay on the PC, like a dot file: `desktop.ini`,
/// `Thumbs.db`, and the album art a music player keeps beside the songs. So
/// does a drive's `$RECYCLE.BIN`. Windows marks these both hidden and system.
/// Only one of the two isn't enough: a folder with its own icon is marked
/// system, and a file someone hid is still theirs. Leaving those out would
/// make their synced files look removed.
#[cfg(windows)]
fn hidden_by_windows(meta: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const HIDDEN: u32 = 0x2;
    const SYSTEM: u32 = 0x4;
    meta.file_attributes() & (HIDDEN | SYSTEM) == HIDDEN | SYSTEM
}

#[cfg(not(windows))]
fn hidden_by_windows(_meta: &std::fs::Metadata) -> bool {
    false
}

/// `rel_path` inside a rule's `folder`. Sync never gets this far for a folder
/// [`phone_storage_relative`] turns down.
fn join_phone_path(folder: &str, rel_path: &str) -> String {
    let trimmed = phone_storage_relative(folder).unwrap_or_default();
    if trimmed.is_empty() {
        rel_path.to_owned()
    } else if rel_path.is_empty() {
        trimmed
    } else {
        format!("{trimmed}/{rel_path}")
    }
}

/// Whether a phone file can be saved here under the same name. Windows
/// refuses `:`, reserved names such as `CON`, and trailing dots or spaces, and
/// `C:x` would even resolve to a path on drive C outside the sync folder.
fn storable_here(name: &str) -> bool {
    !cfg!(windows) || nectarlink_core::storable_name(name) == name
}

/// A phone folder's files, whether all non-ignored subfolders could be read,
/// and the sync keys skipped by `matcher`.
async fn list_phone_entries(
    node: &Node,
    peer: DeviceId,
    base_folder: &str,
    matcher: &IgnoreMatcher,
) -> nectarlink_core::Result<(Vec<SyncEntry>, bool, IgnoredEntries)> {
    let mut complete = true;
    let mut out = Vec::new();
    let mut ignored = IgnoredEntries::default();
    let mut queue = std::collections::VecDeque::new();
    queue.push_back((String::new(), 0usize));

    while let Some((rel_dir, depth)) = queue.pop_front() {
        let remote_dir = join_phone_path(base_folder, &rel_dir);
        let entries = match node.storage_list(peer, &remote_dir).await {
            Ok(list) => list,
            Err(err) if rel_dir.is_empty() => return Err(err),
            Err(_) => {
                complete = false;
                continue;
            }
        };
        for entry in entries {
            if is_internal_sync_name(&entry.name) || !storable_here(&entry.name) {
                continue;
            }
            let rel_path =
                if rel_dir.is_empty() { entry.name.clone() } else { format!("{rel_dir}/{}", entry.name) };
            if entry.is_dir {
                if matcher.should_descend_dir(&rel_path) {
                    if depth < MAX_SUBFOLDER_DEPTH {
                        queue.push_back((rel_path, depth + 1));
                    }
                } else {
                    ignored.dirs.insert(sync_key(&rel_path));
                }
            } else if matcher.is_ignored(&rel_path, false) {
                ignored.files.insert(sync_key(&rel_path));
            } else {
                out.push(SyncEntry { rel_path, size: entry.size, modified_ms: entry.modified });
            }
        }
    }

    out.sort_by(|a, b| a.rel_path.cmp(&b.rel_path));
    Ok((out, complete, ignored))
}

fn temp_part_path(dest: &Path) -> Option<PathBuf> {
    let file_name = dest.file_name()?.to_string_lossy();
    Some(dest.with_file_name(format!(".{file_name}.nectarlink.part")))
}

/// Streams a chunked reader to a `.nectarlink.part` temporary file, verifies
/// that the byte count and BLAKE3 digest match the written file on disk, and
/// atomically renames the temporary file to `dest`.
#[cfg(test)]
pub async fn write_verified_part_file<R>(
    mut reader: R,
    expected_len: u64,
    dest: &Path,
) -> std::io::Result<blake3::Hash>
where
    R: tokio::io::AsyncRead + Unpin,
{
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let part_path = temp_part_path(dest)
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidInput, "missing file name"))?;
    if let Some(parent) = dest.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }

    let mut file = tokio::fs::File::create(&part_path).await?;
    let mut stream_hasher = blake3::Hasher::new();
    let mut written = 0u64;
    let mut buf = vec![0u8; STREAM_CHUNK_SIZE];

    let write_res: std::io::Result<()> = async {
        loop {
            let n = reader.read(&mut buf).await?;
            if n == 0 {
                break;
            }
            written = written.saturating_add(n as u64);
            if written > expected_len {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "stream exceeded expected length",
                ));
            }
            stream_hasher.update(&buf[..n]);
            file.write_all(&buf[..n]).await?;
        }
        if written != expected_len {
            return Err(std::io::Error::new(
                std::io::ErrorKind::UnexpectedEof,
                "stream ended before expected length",
            ));
        }
        file.flush().await?;
        file.sync_all().await?;
        Ok(())
    }
    .await;

    drop(file);
    if let Err(err) = write_res {
        let _ = tokio::fs::remove_file(&part_path).await;
        return Err(err);
    }

    let streamed_hash = stream_hasher.finalize();
    let part_clone = part_path.clone();
    let verified = tokio::task::spawn_blocking(move || -> std::io::Result<(u64, blake3::Hash)> {
        let mut f = std::fs::File::open(&part_clone)?;
        let len = f.metadata()?.len();
        let mut disk_hasher = blake3::Hasher::new();
        std::io::copy(&mut f, &mut disk_hasher)?;
        Ok((len, disk_hasher.finalize()))
    })
    .await
    .map_err(std::io::Error::other)??;

    if verified.0 != expected_len || verified.1 != streamed_hash {
        let _ = tokio::fs::remove_file(&part_path).await;
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "staged file size or BLAKE3 hash mismatch",
        ));
    }

    if let Err(err) = tokio::fs::rename(&part_path, dest).await {
        let _ = tokio::fs::remove_file(&part_path).await;
        return Err(err);
    }

    Ok(streamed_hash)
}

/// A phone file read into its `.nectarlink.part` file beside `dest`, checked.
struct Fetched {
    part: PathBuf,
    size: u64,
    phone_ms: i64,
    hash: blake3::Hash,
}

fn still_as_listed(path: &Path, listed: Option<(u64, i64)>) -> std::io::Result<bool> {
    match std::fs::symlink_metadata(path) {
        Ok(m) => Ok(m.is_file() && listed == Some((m.len(), mtime_ms(&m)))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(listed.is_none()),
        Err(e) => Err(e),
    }
}

fn place_pull(
    part: &Path,
    dest: &Path,
    listed: Option<(u64, i64)>,
    conflict: impl FnOnce() -> PathBuf,
) -> std::io::Result<bool> {
    let placed = still_as_listed(dest, listed).and_then(|unchanged| {
        if unchanged {
            std::fs::rename(part, dest)?;
        } else if std::fs::symlink_metadata(dest).is_ok_and(|m| m.is_file()) {
            // In phone-to-PC mode even the next pass may replace the edit.
            keep_both(part, dest, &conflict())?;
        } else {
            return Ok(false);
        }
        Ok(true)
    });
    if !matches!(placed, Ok(true)) {
        let _ = std::fs::remove_file(part);
    }
    placed
}

/// Reads a phone file into a `.nectarlink.part` file beside `dest` and checks
/// what landed on disk against what the phone sent. `dest` isn't touched.
async fn fetch_phone_file(
    node: &Node,
    peer: DeviceId,
    remote: String,
    pc_dir: &Path,
    pc_path: &str,
) -> Result<Fetched, String> {
    use tokio::io::AsyncWriteExt;

    let (check_dir, check_path) = (pc_dir.to_path_buf(), pc_path.to_owned());
    tokio::task::spawn_blocking(move || resolve_inside_pc_dir(&check_dir, &check_path))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;
    let (meta, mut recv) =
        node.storage_read_stream(peer, remote, 0, None).await.map_err(|e| e.to_string())?;
    if meta.length != meta.size {
        return Err("the phone sent part of the file".into());
    }
    let pc_dir_owned = pc_dir.to_path_buf();
    let pc_path_owned = pc_path.to_owned();
    // The folder walk and the leftover part file are plain file calls, so they
    // run off the async runtime.
    let part_path = tokio::task::spawn_blocking(move || -> Result<PathBuf, String> {
        let dest =
            ensure_parent_dirs_inside_pc_dir(&pc_dir_owned, &pc_path_owned).map_err(|e| e.to_string())?;
        let part_path = temp_part_path(&dest).ok_or("no file name")?;
        match std::fs::symlink_metadata(&part_path) {
            Ok(m) if m.is_file() => {
                let _ = std::fs::remove_file(&part_path);
            }
            Ok(_) => return Err("refusing to follow symlink or non-file for part file".into()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.to_string()),
        }
        Ok(part_path)
    })
    .await
    .map_err(|e| e.to_string())??;

    let mut file = tokio::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&part_path)
        .await
        .map_err(|e| e.to_string())?;
    let mut stream_hasher = blake3::Hasher::new();
    let mut written = 0u64;

    let ok = async {
        while let Some(chunk) = recv.read_chunk(STREAM_CHUNK_SIZE).await.ok()? {
            if chunk.is_empty() {
                break;
            }
            written = written.saturating_add(chunk.len() as u64);
            if written > meta.length {
                return None;
            }
            stream_hasher.update(&chunk);
            file.write_all(&chunk).await.ok()?;
        }
        if written != meta.length {
            return None;
        }
        file.flush().await.ok()?;
        file.sync_all().await.ok()?;
        Some(())
    }
    .await;

    drop(file);
    if ok.is_none() {
        safe_remove_part(pc_dir, pc_path, &part_path);
        return Err("the copy from the phone didn't finish".into());
    }

    let streamed_hash = stream_hasher.finalize();
    let part_clone = part_path.clone();
    let verified = tokio::task::spawn_blocking(move || -> Option<(u64, blake3::Hash)> {
        let mut f = std::fs::File::open(&part_clone).ok()?;
        let len = f.metadata().ok()?.len();
        let mut disk_hasher = blake3::Hasher::new();
        std::io::copy(&mut f, &mut disk_hasher).ok()?;
        Some((len, disk_hasher.finalize()))
    })
    .await
    .ok()
    .flatten();

    let Some((disk_len, disk_hash)) = verified else {
        safe_remove_part(pc_dir, pc_path, &part_path);
        return Err("can't read the copy back".into());
    };
    if disk_len != meta.length || disk_hash != streamed_hash {
        safe_remove_part(pc_dir, pc_path, &part_path);
        return Err("the copy on disk doesn't match what the phone sent".into());
    }
    Ok(Fetched { part: part_path, size: meta.size, phone_ms: meta.modified, hash: disk_hash })
}

/// The BLAKE3 hash of a file on this PC.
fn hash_file(path: &Path) -> std::io::Result<blake3::Hash> {
    let mut hasher = blake3::Hasher::new();
    std::io::copy(&mut std::fs::File::open(path)?, &mut hasher)?;
    Ok(hasher.finalize())
}

/// `path` with ` (n)` before its extension, the way Windows numbers a copy.
fn numbered(path: &Path, n: u32) -> PathBuf {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let numbered = match name.rfind('.') {
        Some(dot) if dot > 0 => format!("{} ({n}){}", &name[..dot], &name[dot..]),
        _ => format!("{name} ({n})"),
    };
    path.with_file_name(numbered)
}

/// Claims `wanted`, or the first free numbered name beside it, by creating it
/// empty. A conflict copy made earlier the same day keeps its name.
fn claim_free_name(wanted: &Path) -> std::io::Result<PathBuf> {
    for n in 1..=1_000 {
        let path = if n == 1 { wanted.to_path_buf() } else { numbered(wanted, n) };
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(_) => return Ok(path),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    }
    Err(std::io::Error::new(std::io::ErrorKind::AlreadyExists, "no free name for a conflict copy"))
}

/// How [`settle_conflict`] left a file both sides may have changed.
#[derive(Debug, PartialEq, Eq)]
enum Settled {
    /// The two held the same bytes. Nothing moved. The PC's date as it was
    /// while its bytes were read.
    Alike { pc_ms: i64 },
    /// The PC's copy changed while it was read. Nothing moved: the next pass
    /// looks at it again.
    Changed,
    /// The phone's copy is in place, and the PC's went here, if it was there.
    Placed(Option<PathBuf>),
}

/// A PC file's size and date, to tell whether it changed while it was read.
fn file_state(path: &Path) -> Option<(u64, Option<SystemTime>)> {
    std::fs::symlink_metadata(path).ok().filter(|m| m.is_file()).map(|m| (m.len(), m.modified().ok()))
}

/// Puts the phone's copy (`part`, already read and checked) at `dest`. The
/// PC's copy there is kept beside it, named after `conflict_dst`, unless the
/// two hold the same bytes: then the phone's is dropped and nothing moves.
fn settle_conflict(
    part: &Path,
    phone_hash: blake3::Hash,
    dest: &Path,
    conflict_dst: &Path,
) -> std::io::Result<Settled> {
    settle_conflict_hashing(part, phone_hash, dest, conflict_dst, hash_file)
}

/// [`settle_conflict`], reading the PC's bytes with `hash`.
fn settle_conflict_hashing(
    part: &Path,
    phone_hash: blake3::Hash,
    dest: &Path,
    conflict_dst: &Path,
    hash: impl Fn(&Path) -> std::io::Result<blake3::Hash>,
) -> std::io::Result<Settled> {
    match std::fs::symlink_metadata(dest) {
        Ok(before) if !before.is_file() => {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "refusing to replace non-file or symlink in synced folder",
            ));
        }
        Ok(before) if before.len() == std::fs::metadata(part)?.len() => {
            let alike = hash(dest)? == phone_hash;
            // An edit while it was read: neither these bytes nor this date
            // stand for the file now, and it may still be being written.
            if file_state(dest) != Some((before.len(), before.modified().ok())) {
                let _ = std::fs::remove_file(part);
                return Ok(Settled::Changed);
            }
            if alike {
                let _ = std::fs::remove_file(part);
                return Ok(Settled::Alike { pc_ms: mtime_ms(&before) });
            }
        }
        Ok(_) => {}
        // Gone since the pass looked: nothing of the PC's to keep.
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            std::fs::rename(part, dest)?;
            return Ok(Settled::Placed(None));
        }
        Err(error) => return Err(error),
    }
    keep_both(part, dest, conflict_dst)
}

fn keep_both(part: &Path, dest: &Path, conflict_dst: &Path) -> std::io::Result<Settled> {
    if let Some(parent) = conflict_dst.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let kept = claim_free_name(conflict_dst)?;
    // The PC's copy has to be safe before the phone's takes its place.
    if let Err(error) = std::fs::rename(dest, &kept) {
        let _ = std::fs::remove_file(&kept);
        return Err(error);
    }
    if let Err(error) = std::fs::rename(part, dest) {
        let _ = std::fs::rename(&kept, dest);
        return Err(error);
    }
    Ok(Settled::Placed(Some(kept)))
}

/// Gives the copy the phone's date. That's what later passes compare to tell
/// whether the file changed on the PC since it was synced.
fn keep_phone_date(path: &Path, modified_ms: i64) {
    let Ok(ms) = u64::try_from(modified_ms) else { return };
    let date = UNIX_EPOCH + Duration::from_millis(ms);
    let set = std::fs::OpenOptions::new().write(true).open(path).and_then(|f| f.set_modified(date));
    if let Err(error) = set {
        tracing::debug!(%error, "can't keep a synced file's date");
    }
}

/// Whether a sync may use this connection. Only the relay is held back: a USB
/// cable and the local network cost no data.
fn link_allows_sync(link: &LinkState, wifi_only: bool) -> bool {
    // Over Bluetooth no files go (#313).
    !matches!(link, LinkState::Online { path: ConnectionPath::Bluetooth, .. })
        && !(wifi_only && matches!(link, LinkState::Online { path: ConnectionPath::Relay, .. }))
}

/// Whether "Sync on Wi-Fi only" lets `device` sync right now. An offline phone
/// counts as allowed: that fails on its own and is reported as it always was.
pub fn sync_allowed(device: DeviceId) -> bool {
    let wifi_only = settings::sync_wifi_only();
    core_host::host().hub.read(|s| {
        s.devices.iter().find(|d| d.id == device).is_none_or(|d| link_allows_sync(&d.link, wifi_only))
    })
}

/// What one [`sync_now`] pass did.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct SyncReport {
    /// Files copied either way.
    pub copied: usize,
    /// Files moved to the Recycle Bin because they're gone from the phone.
    pub removed: usize,
    /// Files that should have been copied but couldn't be.
    pub failed: usize,
    /// Rules whose phone said no: its "browse this phone's storage" switch
    /// for this PC is off.
    pub refused: usize,
    /// Rules whose phone folder couldn't be read for another reason.
    pub unreadable: usize,
    /// Rules held back or cut short by "Sync on Wi-Fi only".
    pub held_back: usize,
}

/// A file's size and date on the phone and on the PC, where it's there.
type FileStates = (Option<(u64, i64)>, Option<(u64, i64)>);

/// Copies that failed. The minute's pass leaves each alone for a while, longer
/// after each try, rather than trying (and showing its progress) every minute.
/// A change to the file on either side, or Sync now, tries it again at once.
#[derive(Default)]
struct Backoff(HashMap<(String, String), Failed>);

struct Failed {
    states: FileStates,
    retry_at: Instant,
    tries: u32,
}

const RETRY_FIRST: Duration = Duration::from_secs(5 * 60);
const RETRY_MOST: Duration = Duration::from_secs(60 * 60);

impl Backoff {
    /// Whether the file under `key` failed as it is now and its wait isn't over.
    fn waiting(&self, rule: &str, key: &str, states: FileStates, now: Instant) -> bool {
        self.0
            .get(&(rule.to_owned(), key.to_owned()))
            .is_some_and(|failed| failed.states == states && now < failed.retry_at)
    }

    fn failed(&mut self, rule: &str, key: &str, states: FileStates, now: Instant) {
        let entry = self.0.entry((rule.to_owned(), key.to_owned())).or_insert(Failed {
            states,
            retry_at: now,
            tries: 0,
        });
        entry.tries = if entry.states == states { entry.tries.saturating_add(1) } else { 1 };
        entry.states = states;
        let wait = RETRY_FIRST.saturating_mul(1 << (entry.tries - 1).min(4)).min(RETRY_MOST);
        entry.retry_at = now + wait;
    }

    fn succeeded(&mut self, rule: &str, key: &str) {
        self.0.remove(&(rule.to_owned(), key.to_owned()));
    }

    fn forget_rule(&mut self, rule: &str) {
        self.0.retain(|(r, _), _| r != rule);
    }
}

fn backoff() -> std::sync::MutexGuard<'static, Backoff> {
    static BACKOFF: OnceLock<Mutex<Backoff>> = OnceLock::new();
    BACKOFF.get_or_init(Mutex::default).lock().unwrap_or_else(|e| e.into_inner())
}

fn mtime_ms(meta: &std::fs::Metadata) -> i64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .and_then(|d| i64::try_from(d.as_millis()).ok())
        .unwrap_or(0)
}

/// A copy that went across, as both sides have it now.
struct Copied {
    synced: Synced,
    /// A write to a phone from before 0.1.6, whose answer carries the date
    /// asked for rather than the one the file kept: when the write ran.
    unsure: Option<WriteWindow>,
}

/// Carries out one copy. `listed` is the PC file's size and date when the pass looked.
/// `None`: the PC's file changed while it was compared, and nothing was done.
async fn copy(
    node: &Node,
    peer: DeviceId,
    rule: &FolderSyncRule,
    pc_dir: &Path,
    action: SyncAction,
    listed: Option<(u64, i64)>,
) -> Result<Option<Copied>, String> {
    let pc_ms = listed.map(|(_, ms)| ms);
    let pulled = |size: u64, phone_ms: i64, dest: &Path| {
        // The date the PC really kept: FAT drives round it, for one.
        let pc_ms = std::fs::symlink_metadata(dest).map_or(phone_ms, |m| mtime_ms(&m));
        Some(Copied { synced: Synced::new(size, phone_ms, pc_ms), unsure: None })
    };
    match action {
        SyncAction::PullToPc { phone_path, pc_path } => {
            let remote = join_phone_path(&rule.phone_folder, &phone_path);
            let fetched = fetch_phone_file(node, peer, remote, pc_dir, &pc_path).await?;
            let pc_dir = pc_dir.to_path_buf();
            tokio::task::spawn_blocking(move || {
                let dest = match resolve_inside_pc_dir(&pc_dir, &pc_path) {
                    Ok(dest) => dest,
                    Err(e) => {
                        safe_remove_part(&pc_dir, &pc_path, &fetched.part);
                        return Err(e.to_string());
                    }
                };
                let conflict = || {
                    let host = hostname::get()
                        .ok()
                        .and_then(|h| h.into_string().ok())
                        .unwrap_or_else(|| "PC".into());
                    dest.with_file_name(conflict_file_name(
                        pc_path.rsplit('/').next().unwrap_or(&pc_path),
                        &current_date_yyyymmdd(),
                        &host,
                    ))
                };
                if !place_pull(&fetched.part, &dest, listed, conflict).map_err(|e| e.to_string())? {
                    return Ok(None);
                }
                keep_phone_date(&dest, fetched.phone_ms);
                Ok(pulled(fetched.size, fetched.phone_ms, &dest))
            })
            .await
            .map_err(|e| e.to_string())?
        }
        SyncAction::PushToPhone { pc_path, phone_path } => {
            let src = resolve_inside_pc_dir(pc_dir, &pc_path).map_err(|e| e.to_string())?;
            if !std::fs::symlink_metadata(&src).is_ok_and(|m| m.is_file()) {
                return Err("refusing to push non-file or symlink from synced folder".into());
            }
            if let Some((parent_rel, _)) = phone_path.rsplit_once('/') {
                let remote_parent = join_phone_path(&rule.phone_folder, parent_rel);
                let _ = node.storage_mkdir(peer, remote_parent).await;
            }
            let remote = join_phone_path(&rule.phone_folder, &phone_path);
            let from_ms = now_ms();
            let done = node.storage_write(peer, remote, &src).await.map_err(|e| e.to_string())?;
            Ok(Some(pushed(&done, pc_ms, WriteWindow { from_ms, to_ms: now_ms() })))
        }
        SyncAction::ConflictRenamePcAndPull { phone_path, pc_path, conflict_rel_path } => {
            let _ = resolve_inside_pc_dir(pc_dir, &conflict_rel_path).map_err(|e| e.to_string())?;
            let remote = join_phone_path(&rule.phone_folder, &phone_path);
            let fetched = fetch_phone_file(node, peer, remote, pc_dir, &pc_path).await?;
            let pc_dir_owned = pc_dir.to_path_buf();
            let pc_path_for_cleanup = pc_path.clone();
            let settled = tokio::task::spawn_blocking({
                let part = fetched.part.clone();
                move || {
                    let dest = resolve_inside_pc_dir(&pc_dir_owned, &pc_path)?;
                    let conflict_dst = resolve_inside_pc_dir(&pc_dir_owned, &conflict_rel_path)?;
                    let settled = settle_conflict(&part, fetched.hash, &dest, &conflict_dst)?;
                    Ok::<_, std::io::Error>((dest, settled))
                }
            })
            .await
            .map_err(|e| e.to_string())
            .and_then(|settled| settled.map_err(|e| e.to_string()));
            match settled {
                Ok((dest, Settled::Placed(_))) => {
                    keep_phone_date(&dest, fetched.phone_ms);
                    Ok(pulled(fetched.size, fetched.phone_ms, &dest))
                }
                // What was compared, not a fresh look: an edit since is still an edit.
                Ok((_, Settled::Alike { pc_ms })) => Ok(Some(Copied {
                    synced: Synced::new(fetched.size, fetched.phone_ms, pc_ms),
                    unsure: None,
                })),
                Ok((_, Settled::Changed)) => Ok(None),
                Err(error) => {
                    safe_remove_part(pc_dir, &pc_path_for_cleanup, &fetched.part);
                    Err(error)
                }
            }
        }
    }
}

/// Says once per rule, while the app runs, that files sharing a name are left
/// alone (see [`ambiguous_keys`]). Without their names: they're the user's.
fn note_ambiguous(rule: &str, count: usize) {
    static NOTED: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    let first =
        NOTED.get_or_init(Mutex::default).lock().unwrap_or_else(|e| e.into_inner()).insert(rule.to_owned());
    if first {
        tracing::warn!(
            rule,
            count,
            "folder sync leaves alone files whose names differ only in case or how accents are encoded"
        );
    }
}

/// Executes one sync pass for a single [`FolderSyncRule`].
///
/// Both the phone listing (`storage.list`) and the PC scan are filtered by the
/// same compiled [`IgnoreMatcher`]. Files that match an ignore pattern stop
/// syncing and are stripped from the removal baseline so newly-ignored files
/// stay on both sides and are never deleted.
#[allow(clippy::too_many_arguments)]
async fn sync_rule_pass<FAllow, FProgress>(
    node: &Node,
    peer: DeviceId,
    rule: &FolderSyncRule,
    pc_dir: &Path,
    phone_folder: &str,
    last_synced: Baseline,
    pc_hostname: &str,
    retry_failed: bool,
    allow_continue: FAllow,
    mut on_progress: FProgress,
    remove_pc_file: fn(&Path) -> Result<(), String>,
) -> (SyncReport, Option<Baseline>)
where
    FAllow: Fn() -> bool,
    FProgress: FnMut(usize, usize, bool),
{
    let mut report = SyncReport::default();
    let matcher = rule.ignore_matcher();
    let (phone_files, listed_all, mut ignored) =
        match list_phone_entries(node, peer, phone_folder, &matcher).await {
            Ok(listed) => listed,
            Err(nectarlink_core::Error::Denied) => {
                report.refused += 1;
                return (report, None);
            }
            Err(err) => {
                // A warning: it's what the "Couldn't read the folder" message rests on (#1166).
                tracing::warn!(rule = %rule.id, %err, "can't list the phone folder");
                report.unreadable += 1;
                return (report, None);
            }
        };
    let Ok((pc_files, skipped_symlinks, pc_ignored)) = tokio::task::spawn_blocking({
        let pc_dir = pc_dir.to_path_buf();
        let matcher = matcher.clone();
        move || read_pc_entries_with_filter(&pc_dir, &matcher)
    })
    .await
    else {
        report.unreadable += 1;
        return (report, None);
    };
    ignored.extend(pc_ignored);

    let actions = plan_two_way_sync(&phone_files, &pc_files, &last_synced, &rule.mode, pc_hostname);
    // Skipped symlinks and ignored entries aren't deletions on either side and
    // must neither cause removals nor inflate the `too_many_removals` threshold.
    let removal_baseline = filter_ignored_baseline(
        &filter_symlink_baseline(&last_synced, &skipped_symlinks),
        &ignored,
        &matcher,
    );
    // A subfolder that couldn't be read would look like its files were removed.
    let (removals, phone_removals) = if !rule.remove_deleted || !listed_all {
        (Vec::new(), Vec::new())
    } else if rule.mode == MODE_TWO_WAY {
        plan_two_way_removals(&phone_files, &pc_files, &removal_baseline)
    } else if rule.mode == MODE_PHONE_TO_PC {
        let removals = plan_removals(&phone_files, &pc_files, &removal_baseline);
        if too_many_removals(removals.len(), removal_baseline.len()) {
            (Vec::new(), Vec::new())
        } else {
            (removals, Vec::new())
        }
    } else {
        (Vec::new(), Vec::new())
    };
    // What's being removed isn't copied back from the side it's leaving, and
    // entries skipped by symlinks or ignore rules are never copied either.
    let actions = filter_ignored_actions(
        filter_symlink_actions(
            filter_removed_actions(actions, &removals, &phone_removals),
            &skipped_symlinks,
        ),
        &ignored,
        &matcher,
    );
    let mut updated_baseline = filter_ignored_baseline(
        &reconcile_baseline(last_synced, &phone_files, &pc_files),
        &ignored,
        &matcher,
    );

    let ambiguous = ambiguous_keys(&phone_files, &pc_files);
    if !ambiguous.is_empty() {
        note_ambiguous(&rule.id, ambiguous.len());
    }
    let phone_map = by_key(&phone_files, &ambiguous);
    let pc_map = by_key(&pc_files, &ambiguous);
    let now = Instant::now();
    let actions: Vec<(String, FileStates, SyncAction)> = actions
        .into_iter()
        .map(|action| {
            let key = action.key();
            let states = (
                phone_map.get(&key).map(|e| (e.size, e.modified_ms)),
                pc_map.get(&key).map(|e| (e.size, e.modified_ms)),
            );
            (key, states, action)
        })
        .filter(|(key, states, _)| retry_failed || !backoff().waiting(&rule.id, key, *states, now))
        .collect();

    // A quiet notification with a bar while files go across (#491), from
    // the first file that has: a pass whose copies all fail shows nothing.
    let total = actions.len();
    let mut toast_shown = false;
    let mut unsure = Vec::new();
    for (done, (key, states, action)) in actions.into_iter().enumerate() {
        if !allow_continue() {
            report.held_back += 1;
            break;
        }
        match copy(node, peer, rule, pc_dir, action, states.1).await {
            Ok(None) => {
                // Being edited on the PC: the next pass looks again.
                if toast_shown {
                    on_progress(done + 1, total, false);
                }
            }
            Ok(Some(copied)) => {
                backoff().succeeded(&rule.id, &key);
                updated_baseline.insert(key.clone(), copied.synced);
                if let Some(window) = copied.unsure {
                    unsure.push((key, window));
                }
                report.copied += 1;
                on_progress(done + 1, total, !toast_shown);
                toast_shown = true;
            }
            Err(error) => {
                tracing::warn!(rule = %rule.id, %error, "can't copy a synced file");
                backoff().failed(&rule.id, &key, states, Instant::now());
                report.failed += 1;
                if toast_shown {
                    on_progress(done + 1, total, false);
                }
            }
        }
    }

    // What a phone from before 0.1.6 really kept for what went to it.
    if !unsure.is_empty()
        && let Ok((fresh, _, _)) = list_phone_entries(node, peer, phone_folder, &matcher).await
    {
        keep_listed_phone_dates(&mut updated_baseline, &unsure, &fresh);
    }

    for rel_path in removals {
        let Some(entry) = pc_map.get(&sync_key(&rel_path)) else { continue };
        let listed = (entry.size, entry.modified_ms);
        let pc_dir_for_remove = pc_dir.to_path_buf();
        let rel_for_remove = rel_path.clone();
        let recycled = tokio::task::spawn_blocking(move || {
            let path =
                resolve_inside_pc_dir(&pc_dir_for_remove, &rel_for_remove).map_err(|e| e.to_string())?;
            if !still_as_listed(&path, Some(listed)).map_err(|e| e.to_string())? {
                return Ok(false);
            }
            remove_pc_file(&path).map(|()| true)
        })
        .await;
        match recycled {
            Ok(Ok(false)) => continue,
            Ok(Ok(true)) => {
                updated_baseline.remove(&sync_key(&rel_path));
                report.removed += 1;
            }
            Ok(Err(reason)) => tracing::warn!(reason, "can't remove a synced file"),
            Err(error) => tracing::warn!(%error, "can't remove a synced file"),
        }
    }

    for rel_path in phone_removals {
        let remote = join_phone_path(&rule.phone_folder, &rel_path);
        // A photo or video goes to the phone's trash without confirming. Anything
        // else has to be confirmed, which turning on this folder's option did.
        let removed = match node.storage_delete(peer, remote.clone(), false).await {
            Err(nectarlink_core::Error::Denied) => node.storage_delete(peer, remote, true).await,
            other => other,
        };
        match removed {
            Ok(()) => {
                updated_baseline.remove(&sync_key(&rel_path));
                report.removed += 1;
            }
            Err(error) => tracing::warn!(%error, "can't remove a synced file on the phone"),
        }
    }

    (report, Some(updated_baseline))
}

/// Runs all enabled [`FolderSyncRule`]s once against `node`. `retry_failed`:
/// the user asked, so copies that failed lately are tried again too.
pub async fn sync_now(node: &Node, retry_failed: bool) -> SyncReport {
    // One pass at a time. Sync now during the minute's pass waits for it,
    // then finds only what's left, rather than copying the same files twice.
    static PASS: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _pass = PASS.lock().await;

    let mut report = SyncReport::default();
    let rules = settings::folder_sync_rules();
    if rules.is_empty() {
        return report;
    }
    let pc_hostname = hostname::get().ok().and_then(|h| h.into_string().ok()).unwrap_or_else(|| "PC".into());

    for rule in rules.into_iter().filter(|r| r.enabled) {
        let Ok(peer) = rule.phone_id.parse::<DeviceId>() else {
            continue;
        };
        if !sync_allowed(peer) {
            report.held_back += 1;
            continue;
        }
        let pc_dir = PathBuf::from(&rule.pc_folder);
        if tokio::fs::create_dir_all(&pc_dir).await.is_err() {
            continue;
        }
        let Some(phone_folder) = phone_storage_relative(&rule.phone_folder) else {
            tracing::warn!(rule = %rule.id, "the phone folder is the storage root alone");
            report.unreadable += 1;
            continue;
        };
        let Ok(last_synced) = tokio::task::spawn_blocking({
            let id = rule.id.clone();
            move || {
                baselines().lock().unwrap_or_else(|e| e.into_inner()).get(&id).cloned().unwrap_or_default()
            }
        })
        .await
        else {
            report.unreadable += 1;
            continue;
        };

        let phone_name = core_host::host().hub.read(|s| s.name_of(&peer)).unwrap_or_default();
        let (rule_report, updated_baseline) = sync_rule_pass(
            node,
            peer,
            &rule,
            &pc_dir,
            &phone_folder,
            last_synced,
            &pc_hostname,
            retry_failed,
            || sync_allowed(peer),
            |done, total, first| show_progress(&rule, &phone_name, done, total, first),
            crate::platform::shell::recycle_file,
        )
        .await;
        report.copied += rule_report.copied;
        report.removed += rule_report.removed;
        report.failed += rule_report.failed;
        report.refused += rule_report.refused;
        report.unreadable += rule_report.unreadable;
        report.held_back += rule_report.held_back;

        if let Some(updated_baseline) = updated_baseline
            && let Err(error) = tokio::task::spawn_blocking(move || {
                let mut map = baselines().lock().unwrap_or_else(|e| e.into_inner());
                if still_syncing(&rule, &settings::folder_sync_rules()) {
                    map.insert(rule.id, updated_baseline);
                    save_baselines(&map);
                }
            })
            .await
        {
            tracing::warn!(%error, "can't save the folder sync baseline");
        }
    }

    report
}

/// Triggers an immediate folder sync pass on the core runtime.
pub fn trigger_sync_now() {
    core_host::spawn(async {
        if let Some(node) = core_host::node() {
            let report = sync_now(&node, true).await;
            // A refusal comes first: it's the one the user has to act on, on the phone.
            let message = if report.refused > 0 {
                tr!("FolderSync", "The phone hasn't let this PC into its files yet. Allow it on the phone.")
            } else if report.held_back > 0 {
                tr!("FolderSync", "Waiting for Wi-Fi. Sync on Wi-Fi only is on, and the phone is away.")
            } else if report.failed > 0 {
                tr!(
                    "FolderSync",
                    "Couldn't copy %1 of %2 file(s).",
                    report.failed,
                    report.copied + report.failed
                )
            } else if report.copied + report.removed > 0 {
                tr!("FolderSync", "Synced %1 file(s).", report.copied + report.removed)
            } else if report.unreadable > 0 {
                tr!("FolderSync", "Couldn't read the folder on the phone. Check that it's connected.")
            } else {
                tr!("FolderSync", "Folders are up to date.")
            };
            crate::bridge::app::show_message(message);
        }
    });
}

static POLLER_WAKE: tokio::sync::Notify = tokio::sync::Notify::const_new();
/// The poller should run a pass now.
static RUN_NOW: AtomicBool = AtomicBool::new(false);
/// The poller should go back to its fast pace.
static HURRY: AtomicBool = AtomicBool::new(false);
/// The user changed the sync interval setting (#1335).
static INTERVAL_CHANGED: AtomicBool = AtomicBool::new(false);

/// Default interval between background passes while files are changing (#1335).
pub const DEFAULT_INTERVAL_SECS: u32 = 60;
/// Allowed choices for the folder sync interval setting, in seconds (#1335).
pub const INTERVAL_CHOICES_SECS: [u32; 5] = [15, 30, 60, 300, 900];
/// After each pass that finds nothing, the poller waits twice as long, up to
/// at least this (or the chosen interval if longer). Each pass lists the whole
/// of every synced folder on the phone, which would keep a phone with nothing
/// to sync busy all day.
const POLL_SLOWEST: Duration = Duration::from_secs(10 * 60);

/// Normalises a stored or UI-supplied folder sync interval to one of
/// [`INTERVAL_CHOICES_SECS`], falling back to [`DEFAULT_INTERVAL_SECS`].
pub fn sane_interval_secs(secs: u32) -> u32 {
    if INTERVAL_CHOICES_SECS.contains(&secs) { secs } else { DEFAULT_INTERVAL_SECS }
}

fn poll_base() -> Duration {
    Duration::from_secs(u64::from(sane_interval_secs(settings::folder_sync_interval_secs())))
}

/// Wakes the background folder-sync poller to run a pass now (e.g. after rules change).
pub fn wake_poller() {
    RUN_NOW.store(true, Ordering::SeqCst);
    POLLER_WAKE.notify_one();
}

/// Puts the poller back to its chosen interval: something may have changed, so
/// the next pass is at most the configured interval after the last one.
pub fn hurry_poller() {
    HURRY.store(true, Ordering::SeqCst);
    POLLER_WAKE.notify_one();
}

/// Tells the poller that the sync interval setting changed (#1335).
pub fn on_interval_changed() {
    INTERVAL_CHANGED.store(true, Ordering::SeqCst);
    POLLER_WAKE.notify_one();
}

/// How long the poller waits after `quiet` passes in a row that found nothing
/// to do, starting from `base` and doubling up to `POLL_SLOWEST.max(base)`.
fn poll_wait(base: Duration, quiet: u32) -> Duration {
    let slowest = POLL_SLOWEST.max(base);
    // 2^6 = 64 covers even 15 s -> 960 s > 600 s without overflowing u32.
    let factor = 1u32 << quiet.min(6);
    base.saturating_mul(factor).min(slowest)
}

/// How often the poller checks local PC folders while waiting `wait` between
/// phone passes, or `None` when the next pass is already at `base`.
fn local_check_interval(base: Duration, wait: Duration) -> Option<Duration> {
    (wait > base).then_some(base)
}

/// Whether a pass found files to copy or remove (copies that failed included).
fn found_work(report: &SyncReport) -> bool {
    report.copied + report.removed + report.failed > 0
}

/// A fingerprint of what's in every enabled rule's folder on this PC (names,
/// sizes and dates): a file changed here between passes shows in it without
/// asking the phone anything.
fn local_fingerprint() -> u64 {
    fingerprint_of(&settings::folder_sync_rules())
}

fn fingerprint_of(rules: &[FolderSyncRule]) -> u64 {
    let mut h = DefaultHasher::new();
    for rule in rules.iter().filter(|r| r.enabled) {
        rule.id.hash(&mut h);
        let matcher = rule.ignore_matcher();
        for entry in read_pc_entries_filtered(Path::new(&rule.pc_folder), &matcher) {
            (entry.rel_path, entry.size, entry.modified_ms).hash(&mut h);
        }
    }
    h.finish()
}

async fn local_fingerprint_now() -> u64 {
    tokio::task::spawn_blocking(local_fingerprint).await.unwrap_or_default()
}

/// Whether `rule` syncs `path` (a folder that changed) on `device`'s storage.
fn rule_covers(rule: &FolderSyncRule, device: &DeviceId, path: &str) -> bool {
    if !rule.enabled || rule.phone_id.parse::<DeviceId>().ok() != Some(*device) {
        return false;
    }
    let Some(folder) = phone_storage_relative(&rule.phone_folder) else {
        return false;
    };
    let path = path.trim_matches('/');
    folder.is_empty()
        || path == folder
        || path.strip_prefix(folder.as_str()).is_some_and(|rest| rest.starts_with('/'))
}

/// Follows the core: a change in a synced folder on the phone, or a phone
/// connecting anew, brings the next pass forward.
pub fn on_event(event: &NodeEvent) {
    match event {
        NodeEvent::StorageChanged { device, path } => {
            if settings::folder_sync_rules().iter().any(|r| rule_covers(r, device, path)) {
                hurry_poller();
            }
        }
        NodeEvent::LinkChanged { device, link: LinkState::Online { .. } }
            if core_host::link_is_news(device) =>
        {
            let synced = settings::folder_sync_rules()
                .iter()
                .any(|r| r.enabled && r.phone_id.parse::<DeviceId>().ok() == Some(*device));
            if synced {
                hurry_poller();
            }
        }
        _ => {}
    }
}

/// Starts a background task that runs enabled folder sync rules at the chosen
/// interval while passes find something to do, and less often while they don't.
/// A change in a synced folder on either side, a phone connecting, Settings'
/// synced folders being opened or the rules changing bring it back.
pub fn start_poller() {
    core_host::spawn(async {
        let mut quiet: u32 = 0;
        loop {
            let wake = POLLER_WAKE.notified();
            let has_enabled = settings::folder_sync_rules().iter().any(|r| r.enabled);
            if !has_enabled {
                wake.await;
                quiet = 0;
                continue;
            }
            if !core_host::has_online_device() {
                tokio::select! {
                    () = core_host::wait_for_online_device() => {}
                    () = wake => {}
                }
                quiet = 0;
                continue;
            }
            RUN_NOW.store(false, Ordering::SeqCst);
            HURRY.store(false, Ordering::SeqCst);
            INTERVAL_CHANGED.store(false, Ordering::SeqCst);
            if let Some(node) = core_host::node() {
                let report = sync_now(&node, false).await;
                quiet = if found_work(&report) { 0 } else { quiet.saturating_add(1) };
            }
            let ran = tokio::time::Instant::now();
            let mut base = poll_base();
            let mut wait = poll_wait(base, quiet);
            // While slower than the chosen interval, look at this PC's folders
            // on that cadence so a file changed here goes across promptly
            // without polling the phone.
            let mut local = if local_check_interval(base, wait).is_some() {
                Some(local_fingerprint_now().await)
            } else {
                None
            };
            loop {
                let left = (ran + wait).saturating_duration_since(tokio::time::Instant::now());
                if left.is_zero() {
                    break;
                }
                tokio::select! {
                    () = tokio::time::sleep(left.min(base)) => {
                        if let Some(before) = local
                            && tokio::time::Instant::now() < ran + wait
                            && local_fingerprint_now().await != before
                        {
                            quiet = 0;
                            break;
                        }
                    }
                    () = POLLER_WAKE.notified() => {
                        if RUN_NOW.swap(false, Ordering::SeqCst) {
                            quiet = 0;
                            break;
                        }
                        if INTERVAL_CHANGED.swap(false, Ordering::SeqCst) {
                            quiet = 0;
                            base = poll_base();
                            wait = poll_wait(base, quiet);
                            local = None;
                        }
                        if HURRY.swap(false, Ordering::SeqCst) {
                            quiet = 0;
                            base = poll_base();
                            wait = wait.min(base);
                            local = None;
                        }
                    }
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg(windows)]
    fn phone_names_windows_cannot_store_are_skipped() {
        assert!(storable_here("IMG_001.jpg"));
        assert!(storable_here("Trip 2026"));
        assert!(!storable_here("C:evil.txt"));
        assert!(!storable_here("notes.txt:stream"));
        assert!(!storable_here("CON"));
        assert!(!storable_here("aux.txt"));
        assert!(!storable_here("trailing."));
    }

    fn entry(rel_path: &str, size: u64, modified_ms: i64) -> SyncEntry {
        SyncEntry { rel_path: rel_path.into(), size, modified_ms }
    }

    /// Files synced with one date on both sides.
    fn baseline<const N: usize>(files: [(&str, u64, i64); N]) -> Baseline {
        files.into_iter().map(|(path, size, ms)| (sync_key(path), same(size, ms))).collect()
    }

    fn same(size: u64, ms: i64) -> Synced {
        Synced::new(size, ms, ms)
    }

    fn pull(path: &str) -> SyncAction {
        SyncAction::PullToPc { phone_path: path.into(), pc_path: path.into() }
    }

    fn push(path: &str) -> SyncAction {
        SyncAction::PushToPhone { pc_path: path.into(), phone_path: path.into() }
    }

    fn conflict(path: &str, conflict_rel_path: &str) -> SyncAction {
        SyncAction::ConflictRenamePcAndPull {
            phone_path: path.into(),
            pc_path: path.into(),
            conflict_rel_path: conflict_rel_path.into(),
        }
    }

    #[test]
    fn removals_only_touch_what_was_synced_and_left_alone() {
        let phone = vec![entry("kept.jpg", 1, 1_000)];
        let pc = vec![
            entry("kept.jpg", 1, 1_000),
            entry("gone.jpg", 2, 2_000),
            entry("edited.jpg", 9, 9_000),
            entry("only_on_pc.jpg", 3, 3_000),
        ];
        let base = baseline([("kept.jpg", 1, 1_000), ("gone.jpg", 2, 2_000), ("edited.jpg", 4, 4_000)]);
        assert_eq!(plan_removals(&phone, &pc, &base), vec!["gone.jpg".to_owned()]);
    }

    #[test]
    fn a_synced_copy_keeps_the_phones_date() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.jpg");
        std::fs::write(&path, b"x").unwrap();
        keep_phone_date(&path, 1_700_000_000_000);
        let read = read_pc_entries(dir.path());
        assert_eq!(read[0].modified_ms, 1_700_000_000_000);
    }

    #[test]
    fn both_ways_a_deletion_on_either_side_goes_across() {
        let phone = vec![entry("keep.txt", 1, 1_000), entry("gone_from_pc.txt", 2, 2_000)];
        let pc = vec![entry("keep.txt", 1, 1_000), entry("gone_from_phone.txt", 3, 3_000)];
        let base = baseline([
            ("keep.txt", 1, 1_000),
            ("gone_from_pc.txt", 2, 2_000),
            ("gone_from_phone.txt", 3, 3_000),
        ]);
        let (from_pc, from_phone) = plan_two_way_removals(&phone, &pc, &base);
        assert_eq!(from_pc, vec!["gone_from_phone.txt".to_owned()]);
        assert_eq!(from_phone, vec!["gone_from_pc.txt".to_owned()]);
    }

    #[test]
    fn both_ways_a_file_changed_since_or_never_synced_stays() {
        let phone = vec![entry("edited.txt", 9, 9_000), entry("new_on_phone.txt", 4, 4_000)];
        let pc = vec![entry("other.txt", 1, 1_000)];
        let base = baseline([("edited.txt", 2, 2_000)]);
        assert_eq!(plan_two_way_removals(&phone, &pc, &base), (Vec::new(), Vec::new()));
    }

    #[test]
    fn both_ways_an_emptied_side_removes_nothing_from_the_other() {
        let files = vec![entry("a.txt", 1, 1_000), entry("b.txt", 2, 2_000)];
        let base = baseline([("a.txt", 1, 1_000), ("b.txt", 2, 2_000)]);
        assert_eq!(plan_two_way_removals(&[], &files, &base), (Vec::new(), Vec::new()));
        assert_eq!(plan_two_way_removals(&files, &[], &base), (Vec::new(), Vec::new()));
    }

    #[test]
    fn most_of_a_folder_vanishing_at_once_removes_nothing() {
        let names: Vec<String> = (0..30).map(|i| format!("{i}.txt")).collect();
        let base: Baseline = names.iter().map(|n| (n.clone(), same(1, 1_000))).collect();
        let all: Vec<SyncEntry> = names.iter().map(|n| entry(n, 1, 1_000)).collect();
        // 20 of 30 gone from the phone: too many at once.
        assert_eq!(plan_two_way_removals(&all[20..], &all, &base), (Vec::new(), Vec::new()));
        // 5 gone: an ordinary clean-up.
        assert_eq!(plan_two_way_removals(&all[5..], &all, &base).0.len(), 5);
        // A small folder is small enough to empty by hand, down to one file left.
        assert!(!too_many_removals(MANY_REMOVALS, MANY_REMOVALS + 1));
    }

    #[test]
    fn an_empty_phone_folder_removes_nothing() {
        let pc = vec![entry("a.jpg", 1, 1_000)];
        let base = baseline([("a.jpg", 1, 1_000)]);
        assert!(plan_removals(&[], &pc, &base).is_empty());
    }

    #[test]
    fn one_way_pc_to_phone_pushes_new_and_changed_and_never_pulls() {
        let phone = vec![
            entry("same.txt", 5, 5_000),
            entry("on_phone_only.txt", 6, 6_000),
            entry("bigger.txt", 1, 7_000),
            entry("older_edit.txt", 8, 90_000),
        ];
        let pc = vec![
            entry("same.txt", 5, 5_000),
            entry("new.txt", 3, 3_000),
            entry("bigger.txt", 2, 7_000),
            entry("older_edit.txt", 8, 10_000),
        ];
        let base = baseline([("older_edit.txt", 8, 90_000)]);
        let actions = plan_two_way_sync_with_date(&phone, &pc, &base, MODE_PC_TO_PHONE, "MYPC", "20260420");
        assert_eq!(actions, vec![push("new.txt"), push("bigger.txt"), push("older_edit.txt")]);
    }

    #[test]
    fn a_rule_saved_before_the_removal_option_keeps_files() {
        let rule: FolderSyncRule = serde_json::from_str(
            r#"{"id":"r","phoneId":"p","phoneFolder":"Download","pcFolder":"d","mode":"two_way","enabled":true}"#,
        )
        .unwrap();
        assert!(!rule.remove_deleted);
    }

    #[test]
    fn a_completed_pass_cannot_restore_removed_or_retargeted_folders() {
        let rule: FolderSyncRule = serde_json::from_str(
            r#"{"id":"r","phoneId":"p","phoneFolder":"Download","pcFolder":"d","mode":"two_way","enabled":true}"#,
        ).unwrap();
        assert!(still_syncing(&rule, std::slice::from_ref(&rule)));
        assert!(!still_syncing(&rule, &[]));
        let mut changed = rule.clone();
        changed.pc_folder = "new".into();
        assert!(!still_syncing(&rule, &[changed]));
    }

    #[test]
    fn wifi_only_holds_back_the_relay_and_nothing_else() {
        let on = |path| LinkState::Online { path, rtt_ms: 5 };
        assert!(!link_allows_sync(&on(ConnectionPath::Relay), true));
        assert!(link_allows_sync(&on(ConnectionPath::Lan), true));
        assert!(link_allows_sync(&on(ConnectionPath::Usb), true));
        assert!(link_allows_sync(&LinkState::Connecting, true));
        assert!(link_allows_sync(&on(ConnectionPath::Relay), false));
        assert!(!link_allows_sync(&on(ConnectionPath::Bluetooth), false));
    }

    #[test]
    fn conflict_file_name_inserts_suffix_before_extension() {
        assert_eq!(
            conflict_file_name("notes/todo.txt", "20260420", "DESKTOP-1"),
            "notes/todo (conflict-20260420-DESKTOP-1).txt"
        );
        assert_eq!(conflict_file_name("README", "20260420", "MYPC"), "README (conflict-20260420-MYPC)");
    }

    #[test]
    fn one_way_phone_to_pc_pulls_new_and_updated_files() {
        let phone = vec![
            SyncEntry { rel_path: "IMG_001.jpg".into(), size: 1200, modified_ms: 10_000 },
            SyncEntry { rel_path: "IMG_002.jpg".into(), size: 2500, modified_ms: 20_000 },
        ];
        let pc = vec![
            SyncEntry { rel_path: "IMG_001.jpg".into(), size: 1200, modified_ms: 10_000 },
            SyncEntry { rel_path: "PC_ONLY.png".into(), size: 900, modified_ms: 30_000 },
        ];
        let actions = plan_two_way_sync_with_date(
            &phone,
            &pc,
            &HashMap::new(),
            "one_way_phone_to_pc",
            "MYPC",
            "20260420",
        );
        assert_eq!(actions, vec![pull("IMG_002.jpg")]);
    }

    #[test]
    fn two_way_sync_pushes_pc_only_and_pulls_phone_only() {
        let phone = vec![SyncEntry { rel_path: "from_phone.txt".into(), size: 100, modified_ms: 5_000 }];
        let pc = vec![SyncEntry { rel_path: "from_pc.txt".into(), size: 200, modified_ms: 6_000 }];
        let actions =
            plan_two_way_sync_with_date(&phone, &pc, &HashMap::new(), "two_way", "MYPC", "20260420");
        assert_eq!(actions, vec![pull("from_phone.txt"), push("from_pc.txt")]);
    }

    #[test]
    fn two_way_sync_resolves_simultaneous_edits_with_conflict_copy() {
        let baseline = baseline([("shared.txt", 100, 1_000)]);

        let phone = vec![SyncEntry { rel_path: "shared.txt".into(), size: 150, modified_ms: 8_000 }];
        let pc = vec![SyncEntry { rel_path: "shared.txt".into(), size: 180, modified_ms: 9_000 }];

        let actions = plan_two_way_sync_with_date(&phone, &pc, &baseline, "two_way", "OFFICEPC", "20260420");
        assert_eq!(actions, vec![conflict("shared.txt", "shared (conflict-20260420-OFFICEPC).txt")]);
    }

    #[test]
    fn quiet_passes_slow_the_poller_down_to_ten_minutes() {
        let base = Duration::from_secs(u64::from(DEFAULT_INTERVAL_SECS));
        assert_eq!(poll_wait(base, 0), Duration::from_secs(60));
        assert_eq!(poll_wait(base, 1), Duration::from_secs(120));
        assert_eq!(poll_wait(base, 2), Duration::from_secs(240));
        assert_eq!(poll_wait(base, 3), Duration::from_secs(480));
        assert_eq!(poll_wait(base, 4), POLL_SLOWEST);
        assert_eq!(poll_wait(base, u32::MAX), POLL_SLOWEST);

        assert!(!found_work(&SyncReport::default()));
        assert!(!found_work(&SyncReport { held_back: 1, unreadable: 1, refused: 1, ..Default::default() }));
        assert!(found_work(&SyncReport { copied: 1, ..Default::default() }));
        assert!(found_work(&SyncReport { removed: 1, ..Default::default() }));
        assert!(found_work(&SyncReport { failed: 1, ..Default::default() }), "it tries again soon");
    }

    #[test]
    fn sync_interval_choices_backoff_and_local_cadence() {
        for valid in INTERVAL_CHOICES_SECS {
            assert_eq!(sane_interval_secs(valid), valid);
        }
        for invalid in [0, 1, 10, 45, 120, 600, 3600, u32::MAX] {
            assert_eq!(sane_interval_secs(invalid), DEFAULT_INTERVAL_SECS, "invalid {invalid}");
        }

        // 15 s doubles through 30, 60, 120, 240, 480 and caps at 10 min.
        let fast = Duration::from_secs(15);
        assert_eq!(poll_wait(fast, 0), Duration::from_secs(15));
        assert_eq!(poll_wait(fast, 1), Duration::from_secs(30));
        assert_eq!(poll_wait(fast, 2), Duration::from_secs(60));
        assert_eq!(poll_wait(fast, 3), Duration::from_secs(120));
        assert_eq!(poll_wait(fast, 4), Duration::from_secs(240));
        assert_eq!(poll_wait(fast, 5), Duration::from_secs(480));
        assert_eq!(poll_wait(fast, 6), POLL_SLOWEST);
        assert_eq!(poll_wait(fast, u32::MAX), POLL_SLOWEST);
        assert_eq!(local_check_interval(fast, poll_wait(fast, 0)), None);
        assert_eq!(local_check_interval(fast, poll_wait(fast, 1)), Some(fast));

        // 30 s doubles through 60, 120, 240, 480 and caps at 10 min.
        let half = Duration::from_secs(30);
        assert_eq!(poll_wait(half, 0), Duration::from_secs(30));
        assert_eq!(poll_wait(half, 1), Duration::from_secs(60));
        assert_eq!(poll_wait(half, 4), Duration::from_secs(480));
        assert_eq!(poll_wait(half, 5), POLL_SLOWEST);

        // 5 min doubles once to 10 min.
        let five = Duration::from_secs(300);
        assert_eq!(poll_wait(five, 0), Duration::from_secs(300));
        assert_eq!(poll_wait(five, 1), POLL_SLOWEST);
        assert_eq!(local_check_interval(five, poll_wait(five, 1)), Some(five));

        // 15 min is longer than 10 min and must not be clamped shorter.
        let fifteen = Duration::from_secs(900);
        assert_eq!(poll_wait(fifteen, 0), Duration::from_secs(900));
        assert_eq!(poll_wait(fifteen, 1), Duration::from_secs(900));
        assert_eq!(poll_wait(fifteen, u32::MAX), Duration::from_secs(900));
        assert_eq!(local_check_interval(fifteen, poll_wait(fifteen, 1)), None);
    }

    #[test]
    fn a_change_on_the_phone_counts_only_inside_a_synced_folder() {
        let phone = DeviceId([6; 32]);
        let rule = FolderSyncRule {
            id: "r".into(),
            phone_id: phone.to_string(),
            phone_folder: "DCIM/Camera".into(),
            pc_folder: "C:\\Phone".into(),
            mode: MODE_PHONE_TO_PC.into(),
            enabled: true,
            remove_deleted: false,
            ignore_patterns: Vec::new(),
            include_dotfiles: false,
        };
        assert!(rule_covers(&rule, &phone, "DCIM/Camera"));
        assert!(rule_covers(&rule, &phone, "/DCIM/Camera/2026/"));
        assert!(!rule_covers(&rule, &phone, "DCIM/Camera2"), "another folder with a longer name");
        assert!(!rule_covers(&rule, &phone, "DCIM"));
        assert!(!rule_covers(&rule, &phone, "Download"));
        assert!(!rule_covers(&rule, &DeviceId([7; 32]), "DCIM/Camera"), "another phone");
        assert!(!rule_covers(&FolderSyncRule { enabled: false, ..rule.clone() }, &phone, "DCIM/Camera"));
        let everything = FolderSyncRule { phone_folder: "/".into(), ..rule };
        assert!(rule_covers(&everything, &phone, "Download"));
    }

    #[test]
    fn a_file_changed_on_this_pc_changes_the_fingerprint() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("sub")).unwrap();
        std::fs::write(dir.path().join("sub").join("a.txt"), b"one").unwrap();
        let rule = FolderSyncRule {
            id: "r".into(),
            phone_id: DeviceId([6; 32]).to_string(),
            phone_folder: "Documents".into(),
            pc_folder: dir.path().to_string_lossy().into_owned(),
            mode: MODE_TWO_WAY.into(),
            enabled: true,
            remove_deleted: false,
            ignore_patterns: Vec::new(),
            include_dotfiles: false,
        };
        let rules = [rule.clone()];
        let before = fingerprint_of(&rules);
        assert_eq!(fingerprint_of(&rules), before, "nothing changed");
        std::fs::write(dir.path().join("sub").join("a.txt"), b"three").unwrap();
        let edited = fingerprint_of(&rules);
        assert_ne!(edited, before, "a file edited");
        std::fs::write(dir.path().join("b.txt"), b"new").unwrap();
        assert_ne!(fingerprint_of(&rules), edited, "a file added");
        let off = [FolderSyncRule { enabled: false, ..rule }];
        assert_eq!(fingerprint_of(&off), fingerprint_of(&[]), "a rule that's off isn't looked at");
    }

    #[test]
    fn read_pc_entries_scans_subfolders_and_skips_part_files() {
        let dir = tempfile::tempdir().unwrap();
        let sub = dir.path().join("albums").join("2026");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(dir.path().join("root.txt"), b"root").unwrap();
        std::fs::write(sub.join("photo.jpg"), b"123456").unwrap();
        std::fs::write(sub.join(".photo.jpg.nectarlink.part"), b"partial").unwrap();

        let entries = read_pc_entries(dir.path());
        let paths: Vec<&str> = entries.iter().map(|e| e.rel_path.as_str()).collect();
        assert_eq!(paths, vec!["albums/2026/photo.jpg", "root.txt"]);
    }

    #[tokio::test]
    async fn streaming_part_file_verifies_size_and_blake3_and_cleans_up_on_truncation() {
        let dir = tempfile::tempdir().unwrap();
        let payload = vec![0x5Au8; 150_000];
        let expected_hash = blake3::hash(&payload);
        let dest = dir.path().join("nested").join("video.mp4");

        let hash = write_verified_part_file(&payload[..], payload.len() as u64, &dest).await.unwrap();
        assert_eq!(hash, expected_hash);
        assert_eq!(std::fs::read(&dest).unwrap(), payload);
        assert!(!temp_part_path(&dest).unwrap().exists());

        // Truncated stream must fail and remove the `.nectarlink.part` file.
        let bad_dest = dir.path().join("nested").join("truncated.mp4");
        let res = write_verified_part_file(&payload[..1024], payload.len() as u64, &bad_dest).await;
        assert!(res.is_err());
        assert!(!bad_dest.exists());
        assert!(!temp_part_path(&bad_dest).unwrap().exists());
    }

    #[test]
    fn phone_folders_are_tidied_and_kept_inside_storage() {
        assert_eq!(phone_folder_path("DCIM/Camera").as_deref(), Some("DCIM/Camera"));
        assert_eq!(phone_folder_path(" /Download/ ").as_deref(), Some("Download"));
        assert_eq!(phone_folder_path(r"Documents\Notes\.").as_deref(), Some("Documents/Notes"));
        assert_eq!(
            phone_folder_path("WhatsApp/Media/ WhatsApp Images ").as_deref(),
            Some("WhatsApp/Media/WhatsApp Images")
        );
        assert_eq!(phone_folder_path(""), None);
        assert_eq!(phone_folder_path(" / "), None);
        assert_eq!(phone_folder_path("Download/../../data"), None);
    }

    /// The folder from #1166: spaces, Chinese characters, and typed from the
    /// root of the phone's storage as Android file managers show it.
    const ACE_FOLDER: &str = "一加 Ace 5 Pro玩机文件";

    #[test]
    fn a_folder_typed_from_the_storage_root_is_kept_relative_to_it() {
        for typed in [
            format!("/storage/emulated/0/{ACE_FOLDER}"),
            format!("storage/emulated/0/{ACE_FOLDER}/"),
            format!(" /storage/emulated/0/{ACE_FOLDER} "),
            format!(r"\storage\emulated\0\{ACE_FOLDER}"),
            format!("/Storage/Emulated/0/{ACE_FOLDER}"),
            format!("/storage/self/primary/{ACE_FOLDER}"),
            format!("/sdcard/{ACE_FOLDER}"),
            format!("/mnt/sdcard/{ACE_FOLDER}"),
            ACE_FOLDER.to_owned(),
        ] {
            assert_eq!(phone_folder_path(&typed).as_deref(), Some(ACE_FOLDER), "{typed}");
        }
        // Another user's storage, and the folders inside.
        assert_eq!(
            phone_folder_path(&format!("/storage/emulated/10/Download/{ACE_FOLDER}")).as_deref(),
            Some(format!("Download/{ACE_FOLDER}").as_str())
        );
        // The root alone is the whole storage, which can't be typed, as "/" can't.
        assert_eq!(phone_folder_path("/storage/emulated/0"), None);
        assert_eq!(phone_folder_path("/sdcard/"), None);
        // Still kept inside the storage.
        assert_eq!(phone_folder_path("/storage/emulated/0/../../data"), None);
        // Only a storage root is taken off: folders that merely share a name stay.
        for kept in
            ["storage/Download", "storage/emulated/Download", "storage/emulated/x/Download", "Music/sdcard"]
        {
            assert_eq!(phone_folder_path(kept).as_deref(), Some(kept), "{kept}");
        }
    }

    #[test]
    fn a_rule_saved_as_the_storage_root_alone_syncs_nothing() {
        // Saved before #1166 from a typed `/sdcard`: a folder the phone couldn't
        // find then, which mustn't turn into all of its storage now.
        let phone = DeviceId([6; 32]);
        for saved in ["storage/emulated/0", "sdcard", "/storage/emulated/10/", "SDCard", "mnt/sdcard"] {
            assert_eq!(phone_storage_relative(saved), None, "{saved}");
            let rule = FolderSyncRule {
                id: "r".into(),
                phone_id: phone.to_string(),
                phone_folder: saved.into(),
                pc_folder: "C:\\Phone".into(),
                mode: MODE_TWO_WAY.into(),
                enabled: true,
                remove_deleted: true,
                ignore_patterns: Vec::new(),
                include_dotfiles: false,
            };
            assert!(!rule_covers(&rule, &phone, "Download"), "{saved}");
            assert!(!rule_covers(&rule, &phone, ""), "{saved}");
        }
        // A folder inside it is still that folder.
        assert_eq!(phone_storage_relative("sdcard/Download").as_deref(), Some("Download"));
        assert_eq!(phone_storage_relative("DCIM").as_deref(), Some("DCIM"));
    }

    #[test]
    fn a_rule_saved_with_the_storage_root_reads_the_folder_inside_it() {
        // Saved before #1166: the leading "/" went, the root stayed.
        let saved = format!("storage/emulated/0/{ACE_FOLDER}");
        assert_eq!(phone_storage_relative(&saved).as_deref(), Some(ACE_FOLDER));
        // What's listed and copied on the phone.
        assert_eq!(join_phone_path(&saved, ""), ACE_FOLDER);
        assert_eq!(join_phone_path(&saved, "截图/2026 12.png"), format!("{ACE_FOLDER}/截图/2026 12.png"));
        // Rules saved as intended are untouched.
        assert_eq!(join_phone_path(ACE_FOLDER, "a b.txt"), format!("{ACE_FOLDER}/a b.txt"));
        assert_eq!(join_phone_path("/DCIM/Camera/", "x.jpg"), "DCIM/Camera/x.jpg");
        assert_eq!(join_phone_path("/", "Download"), "Download");
        assert_eq!(join_phone_path("", ""), "");

        let phone = DeviceId([6; 32]);
        let rule = FolderSyncRule {
            id: "r".into(),
            phone_id: phone.to_string(),
            phone_folder: saved,
            pc_folder: format!("D:\\文档\\1重要文件\\{ACE_FOLDER}"),
            mode: MODE_PHONE_TO_PC.into(),
            enabled: true,
            remove_deleted: false,
            ignore_patterns: Vec::new(),
            include_dotfiles: false,
        };
        // A change the phone reports in the folder brings the next pass forward.
        assert!(rule_covers(&rule, &phone, ACE_FOLDER));
        assert!(rule_covers(&rule, &phone, &format!("{ACE_FOLDER}/截图")));
        assert!(!rule_covers(&rule, &phone, "Download"));
    }

    #[test]
    fn suggested_folders_follow_the_kind_of_folder() {
        let Some(pictures) = dirs::picture_dir() else { return };
        assert_eq!(suggested_pc_folder("DCIM/Camera"), Some(pictures.join("Phone Camera")));
        // "Keep each folder's name": the phone folder's own name inside the chosen one.
        let base = std::env::temp_dir();
        let base_text = base.to_string_lossy().into_owned();
        assert_eq!(
            pc_folder_keeping_name(&base_text, "DCIM/Camera"),
            Some(base.join("Camera").to_string_lossy().into_owned())
        );
        assert_eq!(
            pc_folder_keeping_name(&base.join("Camera").to_string_lossy(), "DCIM/Camera"),
            Some(base.join("Camera").to_string_lossy().into_owned()),
            "already that folder"
        );
        assert_eq!(pc_folder_keeping_name(&base_text, ".."), None);
        assert_eq!(pc_folder_keeping_name("  ", "Download"), None);
        assert_eq!(suggested_pc_folder("Pictures/Screenshots"), Some(pictures.join("Phone Screenshots")));
        if let Some(documents) = dirs::document_dir() {
            assert_eq!(suggested_pc_folder("Download"), Some(documents.join("Phone Download")));
        }
        assert_eq!(suggested_pc_folder(".."), None);
    }

    #[test]
    fn reconcile_baseline_prunes_vanished_and_records_matching_entries() {
        let base = baseline([
            ("vanished.txt", 10, 1_000),
            ("pc_only.txt", 20, 2_000),
            ("diverged.txt", 30, 3_000),
            ("synced.txt", 40, 4_000),
        ]);
        let phone = vec![
            entry("diverged.txt", 31, 9_000),
            entry("synced.txt", 40, 5_000),
            entry("newly_matched.txt", 50, 6_000),
        ];
        let pc = vec![
            entry("pc_only.txt", 20, 2_000),
            entry("diverged.txt", 32, 9_500),
            entry("synced.txt", 40, 6_500),
            entry("newly_matched.txt", 50, 7_500),
        ];

        let updated = reconcile_baseline(base, &phone, &pc);
        assert!(!updated.contains_key("vanished.txt"));
        assert_eq!(updated.get("pc_only.txt"), Some(&same(20, 2_000)));
        assert_eq!(updated.get("diverged.txt"), Some(&same(30, 3_000)));
        assert_eq!(updated.get("synced.txt"), Some(&Synced::new(40, 5_000, 6_500)));
        assert_eq!(updated.get("newly_matched.txt"), Some(&Synced::new(50, 6_000, 7_500)));
        assert_eq!(updated.len(), 4);
    }

    #[test]
    fn filter_removed_actions_drops_only_scheduled_removals() {
        let actions = vec![
            pull("del_phone.txt"),
            pull("keep_pull.txt"),
            push("del_pc.txt"),
            push("keep_push.txt"),
            conflict("del_pc.txt", "del_pc (conflict).txt"),
        ];
        let filtered =
            filter_removed_actions(actions, &["del_pc.txt".to_owned()], &["del_phone.txt".to_owned()]);
        assert_eq!(
            filtered,
            vec![
                pull("keep_pull.txt"),
                push("keep_push.txt"),
                conflict("del_pc.txt", "del_pc (conflict).txt"),
            ]
        );
    }

    #[test]
    fn large_scale_removal_and_baseline_reconciliation_matches_expected_sets() {
        let total = 5_000usize;
        let mut phone = Vec::with_capacity(total);
        let mut pc = Vec::with_capacity(total);
        let mut base = Baseline::with_capacity(total + 200);

        for i in 0..total {
            let name = format!("dir_{}/file_{i:04}.jpg", i % 20);
            let e = entry(&name, 1_000 + i as u64, 1_700_000_000_000 + i as i64);
            if i < 50 {
                // Deleted from phone, unchanged on PC -> remove from PC.
                pc.push(e.clone());
                base.insert(name, same(e.size, e.modified_ms));
            } else if i < 100 {
                // Deleted from PC, unchanged on phone -> remove from phone.
                phone.push(e.clone());
                base.insert(name, same(e.size, e.modified_ms));
            } else if i < 200 {
                // Newly matching on both sides, not yet in baseline.
                phone.push(e.clone());
                pc.push(e);
            } else {
                // Unchanged and present on both sides.
                phone.push(e.clone());
                pc.push(e.clone());
                base.insert(name, same(e.size, e.modified_ms));
            }
        }
        // Vanished from both sides -> should be pruned from baseline.
        for i in 0..200 {
            base.insert(format!("vanished/old_{i:04}.jpg"), same(500, 1_000));
        }

        let one_way = plan_removals(&phone, &pc, &base);
        assert_eq!(one_way.len(), 50);
        assert_eq!(one_way[0], "dir_0/file_0000.jpg");
        assert_eq!(one_way[49], "dir_9/file_0049.jpg");

        let (from_pc, from_phone) = plan_two_way_removals(&phone, &pc, &base);
        assert_eq!(from_pc.len(), 50);
        assert_eq!(from_phone.len(), 50);
        assert_eq!(from_phone[0], "dir_10/file_0050.jpg");
        assert_eq!(from_phone[49], "dir_19/file_0099.jpg");

        let reconciled = reconcile_baseline(base, &phone, &pc);
        assert_eq!(reconciled.len(), total);
        assert!(!reconciled.contains_key("vanished/old_0000.jpg"));
        assert!(reconciled.contains_key("dir_10/file_0150.jpg"));
    }

    /// Everything a pass would do: copies, and removals with the option on.
    fn pass_over(phone: &[SyncEntry], pc: &[SyncEntry], base: &Baseline, mode: &str) -> Vec<String> {
        let mut todo: Vec<String> = plan_two_way_sync_with_date(phone, pc, base, mode, "PC", "20261130")
            .iter()
            .map(|a| format!("{a:?}"))
            .collect();
        let (from_pc, from_phone) = plan_two_way_removals(phone, pc, base);
        todo.extend(from_pc.into_iter().map(|p| format!("remove {p} from the PC")));
        todo.extend(from_phone.into_iter().map(|p| format!("remove {p} from the phone")));
        todo
    }

    #[test]
    fn a_phone_that_cant_keep_dates_gets_nothing_again() {
        // Two songs went to the phone. It couldn't set their dates, so it
        // lists the time they were written, hours after the PC's.
        let pc =
            vec![entry("a.mp3", 4_000_000, 1_700_000_000_000), entry("b.mp3", 5_000_000, 1_700_000_100_000)];
        let phone =
            vec![entry("a.mp3", 4_000_000, 1_764_500_000_000), entry("b.mp3", 5_000_000, 1_764_500_003_000)];
        // What the pass recorded, with the phone's dates read back after the copy.
        let base = reconcile_baseline(
            HashMap::from([
                (sync_key("a.mp3"), Synced::new(4_000_000, 1_764_500_000_000, 1_700_000_000_000)),
                (sync_key("b.mp3"), Synced::new(5_000_000, 1_764_500_003_000, 1_700_000_100_000)),
            ]),
            &phone,
            &pc,
        );
        assert_eq!(base.len(), 2, "kept although the dates differ");
        for mode in [MODE_TWO_WAY, MODE_PHONE_TO_PC, MODE_PC_TO_PHONE] {
            assert_eq!(pass_over(&phone, &pc, &base, mode), Vec::<String>::new(), "{mode}");
        }

        // An edit on either side still goes across.
        let edited_pc = vec![entry("a.mp3", 4_100_000, 1_764_600_000_000), pc[1].clone()];
        assert_eq!(
            plan_two_way_sync_with_date(&phone, &edited_pc, &base, MODE_TWO_WAY, "PC", "20261130"),
            vec![push("a.mp3")]
        );
        let edited_phone = vec![phone[0].clone(), entry("b.mp3", 5_000_000, 1_764_600_000_000)];
        assert_eq!(
            plan_two_way_sync_with_date(&edited_phone, &pc, &base, MODE_TWO_WAY, "PC", "20261130"),
            vec![pull("b.mp3")]
        );
    }

    /// Puts `file` on a side, over the file it matches by [`sync_key`].
    fn put(side: &mut Vec<SyncEntry>, file: SyncEntry) {
        side.retain(|e| sync_key(&e.rel_path) != sync_key(&file.rel_path));
        side.push(file);
        side.sort_by(|a, b| a.rel_path.cmp(&b.rel_path));
    }

    /// A phone that can't set a file's date: what it receives lists the time
    /// it was written. `answers_actual`: it answers a write with that time, as
    /// from 0.1.6. Before, it answered with the date it was asked for.
    #[derive(Clone, Copy)]
    struct Phone {
        answers_actual: bool,
        /// How far its clock is ahead of the PC's.
        ahead_ms: i64,
    }

    const PHONE: Phone = Phone { answers_actual: true, ahead_ms: 0 };
    const OLD_PHONE: Phone = Phone { answers_actual: false, ahead_ms: 0 };

    /// The copies of one two-way pass as [`sync_now`] makes them, at `now_ms`
    /// by the PC's clock. Returns how many there were and the writes whose
    /// dates are checked against the phone's listing afterwards.
    fn copy_pass(
        phone: &mut Vec<SyncEntry>,
        pc: &mut Vec<SyncEntry>,
        base: &mut Baseline,
        now_ms: i64,
        peer: Phone,
    ) -> (usize, Vec<(String, WriteWindow)>) {
        let actions = plan_two_way_sync_with_date(phone, pc, base, MODE_TWO_WAY, "PC", "20261130");
        let (from_pc, from_phone) = plan_two_way_removals(phone, pc, base);
        assert!(from_pc.is_empty() && from_phone.is_empty());
        *base = reconcile_baseline(std::mem::take(base), phone, pc);
        let mut unsure = Vec::new();
        for action in &actions {
            match action {
                SyncAction::PushToPhone { pc_path, phone_path } => {
                    let src = pc.iter().find(|e| &e.rel_path == pc_path).unwrap().clone();
                    let written = now_ms + peer.ahead_ms;
                    put(phone, entry(phone_path, src.size, written));
                    let done = nectarlink_core::StorageWriteDone {
                        size: src.size,
                        modified: if peer.answers_actual { written } else { src.modified_ms },
                        actual: peer.answers_actual,
                    };
                    let window = WriteWindow { from_ms: now_ms - 300, to_ms: now_ms };
                    let copied = pushed(&done, Some(src.modified_ms), window);
                    base.insert(sync_key(pc_path), copied.synced);
                    unsure.extend(copied.unsure.map(|w| (sync_key(pc_path), w)));
                }
                SyncAction::PullToPc { phone_path, pc_path } => {
                    let src = phone.iter().find(|e| &e.rel_path == phone_path).unwrap().clone();
                    put(pc, entry(pc_path, src.size, src.modified_ms));
                    base.insert(sync_key(phone_path), same(src.size, src.modified_ms));
                }
                SyncAction::ConflictRenamePcAndPull { .. } => panic!("no conflict here: {action:?}"),
            }
        }
        (actions.len(), unsure)
    }

    /// One whole two-way pass: the copies, then the phone's listing read back.
    fn two_way_pass(
        phone: &mut Vec<SyncEntry>,
        pc: &mut Vec<SyncEntry>,
        base: &mut Baseline,
        now_ms: i64,
        peer: Phone,
    ) -> usize {
        let (copies, unsure) = copy_pass(phone, pc, base, now_ms, peer);
        keep_listed_phone_dates(base, &unsure, phone);
        copies
    }

    #[test]
    fn a_finished_sync_with_a_phone_that_cant_keep_dates_finds_nothing_to_do() {
        for peer in [PHONE, OLD_PHONE] {
            // Music ⇄ D:\Música, both ways. Two songs on the PC go to the phone.
            let mut pc = vec![
                entry("Bad Bunny/Canci\u{f3}n.mp3", 4_000_000, 1_700_000_000_000),
                entry("Rosalía.mp3", 5_000_000, 1_700_000_100_000),
            ];
            let mut phone = vec![entry("Podcast.mp3", 1_000, 1_700_000_200_000)];
            let mut base = Baseline::new();
            let mut now = 1_764_500_000_000;
            assert_eq!(two_way_pass(&mut phone, &mut pc, &mut base, now, peer), 3, "the first pass copies");
            assert_eq!(phone[0].modified_ms, now, "the phone kept the time it wrote the song");

            // Every pass after that, a minute apart, finds nothing to do.
            for _ in 0..5 {
                now += 60_000;
                assert_eq!(two_way_pass(&mut phone, &mut pc, &mut base, now, peer), 0);
            }

            // With one date for both sides, as before, the next pass saw both songs
            // as changed on the phone: "2 of 2 files".
            let one_date: Baseline = base.iter().map(|(k, s)| (k.clone(), same(s.size, s.pc_ms))).collect();
            let before = plan_two_way_sync_with_date(&phone, &pc, &one_date, MODE_TWO_WAY, "PC", "20261130");
            assert_eq!(before.len(), 2);
        }
    }

    #[test]
    fn an_old_phone_with_its_clock_off_gets_one_copy_back_and_then_nothing() {
        // Its listing can't be told from an edit, so the song comes back once.
        let peer = Phone { answers_actual: false, ahead_ms: 90_000 };
        let mut pc = vec![entry("song.mp3", 4_000, 1_700_000_000_000)];
        let mut phone = vec![entry("other.mp3", 1, 1)];
        let mut base = Baseline::new();
        let mut now = 1_764_500_000_000;
        assert_eq!(two_way_pass(&mut phone, &mut pc, &mut base, now, peer), 2);
        now += 60_000;
        assert_eq!(two_way_pass(&mut phone, &mut pc, &mut base, now, peer), 1);
        for _ in 0..3 {
            now += 60_000;
            assert_eq!(two_way_pass(&mut phone, &mut pc, &mut base, now, peer), 0);
        }
    }

    #[test]
    fn an_edit_on_the_phone_while_a_pass_finishes_is_not_lost() {
        for peer in [PHONE, OLD_PHONE] {
            let mut pc = vec![entry("notes.txt", 100, 1_700_000_000_000)];
            let mut phone = vec![entry("other.txt", 1, 1)];
            let mut base = Baseline::new();
            let now = 1_764_500_000_000;

            // The pass sends notes.txt. Before it reads the phone's folder back,
            // someone edits the phone's copy and keeps its length.
            let (copies, unsure) = copy_pass(&mut phone, &mut pc, &mut base, now, peer);
            assert_eq!(copies, 2);
            put(&mut phone, entry("notes.txt", 100, now + 20_000));
            keep_listed_phone_dates(&mut base, &unsure, &phone);

            // The next pass brings the edit to the PC.
            let next = plan_two_way_sync_with_date(&phone, &pc, &base, MODE_TWO_WAY, "PC", "20261130");
            assert_eq!(next, vec![pull("notes.txt")]);

            // Edited on the PC too by then: both are kept.
            let edited_pc = vec![entry("notes.txt", 140, now + 40_000), entry("other.txt", 1, 1)];
            let next = plan_two_way_sync_with_date(&phone, &edited_pc, &base, MODE_TWO_WAY, "PC", "20261130");
            assert_eq!(next, vec![conflict("notes.txt", "notes (conflict-20261130-PC).txt")]);
        }
    }

    #[test]
    fn files_sharing_a_name_on_one_side_are_left_alone() {
        // The PC folder has both encodings of the accent, or both cases on a
        // folder set to tell case apart: two files with the same size and date
        // and different contents. Only one ever went to the phone, which has
        // just one file under that name, and it's been deleted there.
        for (a, b) in [("Canci\u{f3}n.mp3", "Cancio\u{301}n.mp3"), ("Song.mp3", "song.mp3")] {
            let mut pc = vec![
                entry(a, 3_000, 1_700_000_000_000),
                entry(b, 3_000, 1_700_000_000_000),
                entry("other.mp3", 1, 1),
            ];
            pc.sort_by(|x, y| x.rel_path.cmp(&y.rel_path));
            let phone = vec![entry("other.mp3", 1, 1)];
            let base = baseline([(a, 3_000, 1_700_000_000_000), ("other.mp3", 1, 1)]);
            assert_eq!(ambiguous_keys(&phone, &pc), HashSet::from([sync_key(a)]));
            for mode in [MODE_TWO_WAY, MODE_PHONE_TO_PC, MODE_PC_TO_PHONE] {
                assert_eq!(pass_over(&phone, &pc, &base, mode), Vec::<String>::new(), "{a} {mode}");
            }
            assert!(plan_removals(&phone, &pc, &base).is_empty());
            // The record stays, marked: once one is left, it may be the other one.
            let kept = reconcile_baseline(base.clone(), &phone, &pc);
            assert_eq!(kept[&sync_key(a)], Synced { unverified: true, ..base[&sync_key(a)] });
            assert_eq!(kept[&sync_key("other.mp3")], base[&sync_key("other.mp3")]);

            // With the phone's copy still there, nothing is copied over either.
            let phone = vec![entry(a, 2_000, 1_764_000_000_000), entry("other.mp3", 1, 1)];
            for mode in [MODE_TWO_WAY, MODE_PHONE_TO_PC, MODE_PC_TO_PHONE] {
                assert_eq!(pass_over(&phone, &pc, &base, mode), Vec::<String>::new(), "{a} {mode}");
            }

            // Two on the phone and one on the PC: the same.
            let (phone, pc) = (pc, phone);
            for mode in [MODE_TWO_WAY, MODE_PHONE_TO_PC, MODE_PC_TO_PHONE] {
                assert_eq!(pass_over(&phone, &pc, &base, mode), Vec::<String>::new(), "{a} {mode}");
            }
            let other_pc = vec![entry("other.mp3", 1, 1)];
            let (_, from_phone) = plan_two_way_removals(&phone, &other_pc, &base);
            assert!(from_phone.is_empty());
        }
    }

    #[test]
    fn an_ambiguous_file_is_compared_byte_for_byte_once_its_twin_is_gone() {
        let pc = vec![entry("Song.mp3", 3_000, 1_000), entry("song.mp3", 3_000, 1_000)];
        let phone = vec![entry("Song.mp3", 3_000, 1_000)];
        let key = sync_key("song.mp3");
        let base = reconcile_baseline(baseline([("Song.mp3", 3_000, 1_000)]), &phone, &pc);
        assert_eq!(base.get(&key), Some(&Synced { unverified: true, ..same(3_000, 1_000) }));
        // One is removed on the PC. The other looks like the phone's, but its
        // size and date can't tell which one is left.
        let mut base = reconcile_baseline(base, &phone, &pc[..1]);
        assert!(base[&key].unverified, "alike dates don't clear it");
        for mode in [MODE_TWO_WAY, MODE_PHONE_TO_PC] {
            assert_eq!(
                plan_two_way_sync_with_date(&phone, &pc[..1], &base, mode, "PC", "20261201"),
                vec![conflict("Song.mp3", "Song (conflict-20261201-PC).mp3")],
                "{mode}"
            );
        }
        // One way to the phone, the PC's copy goes across: a same-size edit
        // dated within two seconds of the phone's copy isn't missed.
        assert_eq!(
            plan_two_way_sync_with_date(&phone, &pc[..1], &base, MODE_PC_TO_PHONE, "PC", "20261201"),
            vec![push("Song.mp3")]
        );
        let edited = vec![entry("Song.mp3", 3_000, 2_500)];
        assert_eq!(
            plan_two_way_sync_with_date(&phone, &edited, &base, MODE_PC_TO_PHONE, "PC", "20261201"),
            vec![push("Song.mp3")]
        );

        // The copy finds the same bytes and records them: nothing is left to do.
        base.insert(key, same(3_000, 1_000));
        for mode in [MODE_TWO_WAY, MODE_PHONE_TO_PC, MODE_PC_TO_PHONE] {
            assert_eq!(pass_over(&phone, &pc[..1], &base, mode), Vec::<String>::new(), "{mode}");
        }
    }

    #[test]
    fn a_record_kept_while_a_name_was_shared_never_removes_the_other_file() {
        // Song.mp3 is synced both ways, beside other.mp3.
        let t0 = 1_700_000_000_000;
        let synced = entry("Song.mp3", 3_000, t0);
        let other = entry("other.mp3", 1, 1);
        let both = [synced.clone(), other.clone()];
        let mut base = reconcile_baseline(Baseline::new(), &both, &both);

        // The PC folder is set to tell case apart, and song.mp3 shows up in it:
        // other bytes with the same size and date. The phone's Song.mp3 is
        // deleted. other.mp3 keeps the phone folder from looking emptied.
        let twin = entry("song.mp3", 3_000, t0);
        let phone = vec![other.clone()];
        let pc = vec![synced.clone(), other.clone(), twin.clone()];
        assert_eq!(pass_over(&phone, &pc, &base, MODE_TWO_WAY), Vec::<String>::new());
        assert!(plan_removals(&phone, &pc, &base).is_empty());
        base = reconcile_baseline(base, &phone, &pc);

        // Then the PC's Song.mp3 is removed. Only the twin is left, and it
        // never went to the phone. On the record's word it would be recycled.
        let pc = vec![other.clone(), twin.clone()];
        let taken_at_its_word: Baseline =
            base.iter().map(|(k, s)| (k.clone(), Synced { unverified: false, ..*s })).collect();
        assert_eq!(plan_removals(&phone, &pc, &taken_at_its_word), vec!["song.mp3".to_owned()]);

        // It stays, both ways and one way, and goes to the phone instead.
        assert!(plan_removals(&phone, &pc, &base).is_empty());
        assert_eq!(plan_two_way_removals(&phone, &pc, &base), (Vec::new(), Vec::new()));
        assert_eq!(
            plan_two_way_sync_with_date(&phone, &pc, &base, MODE_TWO_WAY, "PC", "20261201"),
            vec![push("song.mp3")]
        );
        assert!(
            plan_two_way_sync_with_date(&phone, &pc, &base, MODE_PHONE_TO_PC, "PC", "20261201").is_empty()
        );

        // Had the phone kept its Song.mp3, the twin edited since wouldn't
        // replace it either: both are kept unless they hold the same bytes.
        let phone = vec![synced.clone(), other.clone()];
        let pc = vec![other.clone(), entry("song.mp3", 3_000, t0 + 60_000)];
        assert_eq!(
            plan_two_way_sync_with_date(&phone, &pc, &taken_at_its_word, MODE_TWO_WAY, "PC", "20261201"),
            vec![SyncAction::PushToPhone { pc_path: "song.mp3".into(), phone_path: "Song.mp3".into() }]
        );
        let kept_both = SyncAction::ConflictRenamePcAndPull {
            phone_path: "Song.mp3".into(),
            pc_path: "song.mp3".into(),
            conflict_rel_path: "song (conflict-20261201-PC).mp3".into(),
        };
        for mode in [MODE_TWO_WAY, MODE_PHONE_TO_PC] {
            assert_eq!(
                plan_two_way_sync_with_date(&phone, &pc, &base, mode, "PC", "20261201"),
                vec![kept_both.clone()],
                "{mode}"
            );
        }
        // Gone from the PC too, the phone's copy isn't removed on the record's word.
        let (_, from_phone) = plan_two_way_removals(&phone, std::slice::from_ref(&other), &base);
        assert!(from_phone.is_empty());
    }

    #[test]
    fn an_edit_on_the_pc_while_its_bytes_are_compared_is_not_recorded_as_synced() {
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("notes.txt");
        let part = temp_part_path(&dest).unwrap();
        let conflict_dst = dir.path().join("notes (conflict-20261201-PC).txt");
        let then = UNIX_EPOCH + Duration::from_millis(1_700_000_000_000);
        let set_date = |at: SystemTime| {
            std::fs::OpenOptions::new().write(true).open(&dest).unwrap().set_modified(at).unwrap();
        };
        let both_hold = |bytes: &[u8]| {
            std::fs::write(&dest, bytes).unwrap();
            set_date(then);
            std::fs::write(&part, bytes).unwrap();
        };

        // Read as it was, then edited before the comparison ends: once with a
        // new date and the same length, once with a new length and the old date.
        for (edit, date) in [(&b"edit"[..], then + Duration::from_secs(30)), (b"edited", then)] {
            both_hold(b"same");
            let settled =
                settle_conflict_hashing(&part, blake3::hash(b"same"), &dest, &conflict_dst, |path| {
                    let read = hash_file(path);
                    std::fs::write(path, edit).unwrap();
                    set_date(date);
                    read
                });
            assert_eq!(settled.unwrap(), Settled::Changed);
            assert_eq!(std::fs::read(&dest).unwrap(), edit, "the edit stays");
            assert!(!part.exists());
            assert!(!conflict_dst.exists());
        }

        // Left alone, it's alike, with the date it had while it was read.
        both_hold(b"same");
        let settled = settle_conflict(&part, blake3::hash(b"same"), &dest, &conflict_dst).unwrap();
        assert_eq!(settled, Settled::Alike { pc_ms: 1_700_000_000_000 });
        assert!(!part.exists());
    }

    #[test]
    fn edits_on_both_sides_while_a_twin_was_there_become_a_conflict_copy() {
        // Música/song.mp3 is synced both ways.
        let song = "M\u{fa}sica/song.mp3";
        let t0 = 1_700_000_000_000;
        let phone = vec![entry(song, 4_000, t0)];
        let pc = vec![entry(song, 4_000, t0)];
        let mut base = reconcile_baseline(Baseline::new(), &phone, &pc);
        let record = base[&sync_key(song)];

        // A twin spelled with the accent as two characters shows up on the PC.
        // While it's there, both copies are edited and keep their length.
        let twin = entry("Mu\u{301}sica/song.mp3", 9_000, t0 + 60_000);
        let phone = vec![entry(song, 4_000, t0 + 120_000)];
        let mut pc = vec![entry(song, 4_000, t0 + 180_000), twin];
        pc.sort_by(|a, b| a.rel_path.cmp(&b.rel_path));
        for _ in 0..3 {
            assert!(
                plan_two_way_sync_with_date(&phone, &pc, &base, MODE_TWO_WAY, "PC", "20261201").is_empty()
            );
            assert_eq!(plan_two_way_removals(&phone, &pc, &base), (Vec::new(), Vec::new()));
            base = reconcile_baseline(base, &phone, &pc);
            assert_eq!(
                base[&sync_key(song)],
                Synced { unverified: true, ..record },
                "kept, marked, while the name is shared"
            );
        }

        // The twin is removed. Neither edit replaces the other.
        pc.retain(|e| e.rel_path == song);
        assert_eq!(
            plan_two_way_sync_with_date(&phone, &pc, &base, MODE_TWO_WAY, "PC", "20261201"),
            vec![conflict(song, "M\u{fa}sica/song (conflict-20261201-PC).mp3")]
        );
    }

    #[test]
    fn a_first_pass_over_folders_already_alike_makes_no_conflict_copies() {
        // Paired for the first time. One song has the same date on both sides,
        // the other a different one, as a copy made without its date has.
        let phone = vec![entry("a.mp3", 4, 1_700_000_000_000), entry("b.mp3", 3, 1_700_000_000_000)];
        let pc = vec![entry("a.mp3", 4, 1_700_000_000_000), entry("b.mp3", 3, 1_764_000_000_000)];
        let actions =
            plan_two_way_sync_with_date(&phone, &pc, &Baseline::new(), MODE_TWO_WAY, "PC", "20261201");
        // The newer date isn't taken as the copy to keep.
        assert_eq!(actions, vec![conflict("b.mp3", "b (conflict-20261201-PC).mp3")]);

        // The copy finds the same bytes on both sides: nothing moves.
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("b.mp3");
        let part = temp_part_path(&dest).unwrap();
        std::fs::write(&dest, b"abc").unwrap();
        std::fs::write(&part, b"abc").unwrap();
        let settled = settle_conflict(
            &part,
            blake3::hash(b"abc"),
            &dest,
            &dir.path().join("b (conflict-20261201-PC).mp3"),
        );
        assert!(matches!(settled.unwrap(), Settled::Alike { .. }));
        assert_eq!(std::fs::read(&dest).unwrap(), b"abc");
        let left: Vec<_> = std::fs::read_dir(dir.path()).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(left, vec![std::ffi::OsString::from("b.mp3")]);
    }

    #[test]
    fn a_pc_edit_during_a_pull_gets_a_conflict_copy() {
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("notes");
        let part = temp_part_path(&dest).unwrap();
        std::fs::write(&dest, b"old").unwrap();
        let listed = Some((3, mtime_ms(&std::fs::metadata(&dest).unwrap())));
        assert!(still_as_listed(&dest, listed).unwrap());
        for snapshot in [listed, None] {
            std::fs::write(&dest, b"edited").unwrap();
            std::fs::write(&part, b"phone").unwrap();
            let conflict = dir.path().join(if snapshot.is_some() { "changed" } else { "new" });
            assert!(!still_as_listed(&dest, snapshot).unwrap());
            assert!(place_pull(&part, &dest, snapshot, || conflict.clone()).unwrap());
            assert!(!part.exists());
            assert_eq!(std::fs::read(&dest).unwrap(), b"phone");
            assert_eq!(std::fs::read(&conflict).unwrap(), b"edited");
        }
    }

    #[test]
    fn two_conflicts_the_same_day_keep_both_copies() {
        let dir = tempfile::tempdir().unwrap();
        let notes = dir.path().join("notes");
        std::fs::create_dir(&notes).unwrap();
        let dest = notes.join("todo.txt");
        let part = temp_part_path(&dest).unwrap();
        let conflict_dst = dir.path().join(conflict_file_name("notes/todo.txt", "20261201", "PC"));

        let mut kept = Vec::new();
        for (pc_edit, phone_edit) in [(&b"pc one"[..], &b"phone one"[..]), (b"pc two", b"phone two")] {
            std::fs::write(&dest, pc_edit).unwrap();
            std::fs::write(&part, phone_edit).unwrap();
            let Settled::Placed(Some(path)) =
                settle_conflict(&part, blake3::hash(phone_edit), &dest, &conflict_dst).unwrap()
            else {
                panic!("the PC's copy should be kept");
            };
            assert_eq!(std::fs::read(&dest).unwrap(), phone_edit);
            assert!(!part.exists());
            kept.push(path);
        }
        assert_eq!(
            kept,
            vec![
                notes.join("todo (conflict-20261201-PC).txt"),
                notes.join("todo (conflict-20261201-PC) (2).txt")
            ]
        );
        assert_eq!(std::fs::read(&kept[0]).unwrap(), b"pc one");
        assert_eq!(std::fs::read(&kept[1]).unwrap(), b"pc two");
        // Neither is listed as a file to sync.
        assert_eq!(read_pc_entries(dir.path()).len(), 1);
    }

    #[test]
    fn case_and_accent_spelling_dont_split_a_file_in_two() {
        // The phone has an album folder in lower case and the song name with
        // its accent as two characters, the way a Mac writes it. The PC has
        // the folder capitalised and the accent as one character. Both file
        // systems call these one file, so copying either way lands on the other
        // and the pair used to swap the file twice every minute.
        let phone = vec![entry("bad bunny/Cancio\u{301}n.mp3", 3_000_000, 1_700_000_000_000)];
        let pc = vec![entry("Bad Bunny/Canci\u{f3}n.mp3", 3_000_000, 1_700_000_000_000)];
        for mode in [MODE_TWO_WAY, MODE_PHONE_TO_PC, MODE_PC_TO_PHONE] {
            assert_eq!(pass_over(&phone, &pc, &Baseline::new(), mode), Vec::<String>::new(), "{mode}");
        }
        let base = reconcile_baseline(Baseline::new(), &phone, &pc);
        assert_eq!(base.len(), 1);
        assert_eq!(pass_over(&phone, &pc, &base, MODE_TWO_WAY), Vec::<String>::new());

        // A change copies over the other side's own spelling of the file.
        let edited = vec![entry("Bad Bunny/Canci\u{f3}n.mp3", 3_100_000, 1_764_600_000_000)];
        assert_eq!(
            plan_two_way_sync_with_date(&phone, &edited, &base, MODE_TWO_WAY, "PC", "20261130"),
            vec![SyncAction::PushToPhone {
                pc_path: "Bad Bunny/Canci\u{f3}n.mp3".into(),
                phone_path: "bad bunny/Cancio\u{301}n.mp3".into(),
            }]
        );
    }

    #[test]
    fn what_was_synced_before_carries_over() {
        // Kept by path, with one date for both sides, before 0.1.6.
        let saved: RuleBaselineMap =
            serde_json::from_str(r#"{"rule":{"Rock/Song.mp3":[5,1000]}}"#).map(keyed).unwrap();
        assert_eq!(saved["rule"].get("rock/song.mp3"), Some(&same(5, 1_000)));
        // Two files kept apart then share a key now: neither record stands for both.
        let saved: RuleBaselineMap =
            serde_json::from_str(r#"{"rule":{"Song.mp3":[5,1000],"song.mp3":[6,2000],"a.mp3":[1,1]}}"#)
                .map(keyed)
                .unwrap();
        assert_eq!(saved["rule"].keys().collect::<Vec<_>>(), vec!["a.mp3"]);

        let now = Synced::new(5, 2_000, 1_000);
        let text = serde_json::to_string(&HashMap::from([("rock/song.mp3", now)])).unwrap();
        assert_eq!(text, r#"{"rock/song.mp3":[5,2000,1000]}"#);
        let back: Baseline = serde_json::from_str(&text).unwrap();
        assert_eq!(back.get("rock/song.mp3"), Some(&now));

        // A record kept while its name was shared stays marked across restarts.
        let marked = Synced { unverified: true, ..now };
        let text = serde_json::to_string(&HashMap::from([("rock/song.mp3", marked)])).unwrap();
        assert_eq!(text, r#"{"rock/song.mp3":[5,2000,1000,true]}"#);
        let back: Baseline = serde_json::from_str(&text).unwrap();
        assert_eq!(back.get("rock/song.mp3"), Some(&marked));
    }

    #[test]
    fn a_copy_that_keeps_failing_waits_longer_each_time() {
        let mut backoff = Backoff::default();
        let start = Instant::now();
        let states = (Some((1, 1_000)), None);
        assert!(!backoff.waiting("r", "a.mp3", states, start));

        backoff.failed("r", "a.mp3", states, start);
        assert!(backoff.waiting("r", "a.mp3", states, start + Duration::from_secs(60)));
        assert!(!backoff.waiting("r", "a.mp3", states, start + RETRY_FIRST));
        assert!(!backoff.waiting("other", "a.mp3", states, start), "per rule");
        assert!(!backoff.waiting("r", "a.mp3", (Some((2, 5_000)), None), start), "changed since");

        backoff.failed("r", "a.mp3", states, start + RETRY_FIRST);
        assert!(backoff.waiting("r", "a.mp3", states, start + RETRY_FIRST * 2));
        for _ in 0..10 {
            backoff.failed("r", "a.mp3", states, start);
        }
        assert!(!backoff.waiting("r", "a.mp3", states, start + RETRY_MOST), "an hour at most");

        backoff.succeeded("r", "a.mp3");
        assert!(!backoff.waiting("r", "a.mp3", states, start));
        backoff.failed("r", "b.mp3", states, start);
        backoff.forget_rule("r");
        assert!(!backoff.waiting("r", "b.mp3", states, start));
    }

    #[test]
    #[cfg(windows)]
    fn windows_hidden_and_system_files_stay_on_the_pc() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("song.mp3"), b"x").unwrap();
        std::fs::write(dir.path().join("desktop.ini"), b"[.ShellClassInfo]").unwrap();
        std::fs::write(dir.path().join("AlbumArtSmall.jpg"), b"x").unwrap();
        std::fs::write(dir.path().join("hid by me.mp3"), b"x").unwrap();
        let rock = dir.path().join("Rock");
        std::fs::create_dir(&rock).unwrap();
        std::fs::write(rock.join("song.mp3"), b"x").unwrap();
        let attrib = |flags: &[&str], path: &Path| {
            let status = std::process::Command::new("attrib").args(flags).arg(path).status().unwrap();
            assert!(status.success());
        };
        attrib(&["+h", "+s"], &dir.path().join("desktop.ini"));
        attrib(&["+h", "+s"], &dir.path().join("AlbumArtSmall.jpg"));
        attrib(&["+h"], &dir.path().join("hid by me.mp3"));
        // A folder with its own icon is marked system, and its songs still sync.
        attrib(&["+s"], &rock);
        let paths: Vec<String> = read_pc_entries(dir.path()).into_iter().map(|e| e.rel_path).collect();
        assert_eq!(
            paths,
            vec!["Rock/song.mp3".to_owned(), "hid by me.mp3".to_owned(), "song.mp3".to_owned()]
        );
    }

    fn make_dir_link(link: &Path, target: &Path) -> bool {
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(target, link).is_ok()
        }
        #[cfg(windows)]
        {
            // Always test NTFS junctions on Windows (no Developer Mode or admin needed).
            std::process::Command::new("cmd")
                .args(["/C", "mklink", "/J"])
                .arg(link)
                .arg(target)
                .status()
                .is_ok_and(|s| s.success())
        }
    }

    fn make_file_link(link: &Path, target: &Path) -> bool {
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(target, link).is_ok()
        }
        #[cfg(windows)]
        {
            std::os::windows::fs::symlink_file(target, link).is_ok()
        }
    }

    #[test]
    fn resolve_inside_pc_dir_rejects_traversal_and_symlinks() {
        let root = tempfile::tempdir().unwrap();
        let pc_dir = root.path().join("synced");
        let outside = root.path().join("outside");
        std::fs::create_dir_all(&pc_dir).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        let victim = outside.join("victim.txt");
        std::fs::write(&victim, b"keep").unwrap();

        assert!(resolve_inside_pc_dir(&pc_dir, "nested/new.txt").is_ok());
        assert!(ensure_parent_dirs_inside_pc_dir(&pc_dir, "nested/new.txt").is_ok());
        assert!(pc_dir.join("nested").is_dir());
        assert!(resolve_inside_pc_dir(&pc_dir, "../outside/victim.txt").is_err());
        assert!(resolve_inside_pc_dir(&pc_dir, "").is_err());

        let link = pc_dir.join("sub");
        assert!(make_dir_link(&link, &outside), "creating test directory symlink/junction failed");
        assert!(resolve_inside_pc_dir(&pc_dir, "sub/victim.txt").is_err());
        assert!(resolve_inside_pc_dir(&pc_dir, "sub/new.txt").is_err());
        assert!(ensure_parent_dirs_inside_pc_dir(&pc_dir, "sub/deeper/new.txt").is_err());
        assert!(!outside.join("deeper").exists());
        assert_eq!(std::fs::read(&victim).unwrap(), b"keep");

        // Error-path cleanup must never delete files outside `pc_dir` through a dir symlink.
        let outside_part = outside.join(".victim.txt.nectarlink.part");
        std::fs::write(&outside_part, b"outside").unwrap();
        safe_remove_part(&pc_dir, "sub/victim.txt", &link.join(".victim.txt.nectarlink.part"));
        assert!(outside_part.exists());

        // File symlinks (live and dangling) are also rejected by resolve & settle_conflict_hashing.
        let file_link = pc_dir.join("linked.txt");
        let dangling_link = pc_dir.join("dangling.txt");
        if make_file_link(&file_link, &victim) {
            assert!(resolve_inside_pc_dir(&pc_dir, "linked.txt").is_err());
            let part = pc_dir.join(".linked.txt.nectarlink.part");
            std::fs::write(&part, b"phone").unwrap();
            let conflict_dst = pc_dir.join("linked (conflict-20260101-PC).txt");
            assert!(
                settle_conflict_hashing(&part, blake3::hash(b"phone"), &file_link, &conflict_dst, hash_file)
                    .is_err()
            );
            assert_eq!(std::fs::read(&victim).unwrap(), b"keep");
            if make_file_link(&dangling_link, &outside.join("missing.txt")) {
                assert!(resolve_inside_pc_dir(&pc_dir, "dangling.txt").is_err());
            }
        }
    }

    #[test]
    fn skipped_symlinks_block_pulls_and_two_way_phone_deletions_without_tripping_threshold() {
        let root = tempfile::tempdir().unwrap();
        let pc_dir = root.path().join("synced");
        let outside = root.path().join("outside");
        std::fs::create_dir_all(&pc_dir).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(pc_dir.join("keep.txt"), b"ok").unwrap();
        let link = pc_dir.join("Docs");
        assert!(make_dir_link(&link, &outside), "creating test directory symlink/junction failed");

        let (pc_files, skipped_symlinks) = read_pc_entries_with_symlinks(&pc_dir);
        assert_eq!(pc_files.len(), 1);
        assert!(under_skipped_symlink("Docs/report.txt", &skipped_symlinks));
        assert!(under_skipped_symlink("docs/report.txt", &skipped_symlinks));
        assert!(!under_skipped_symlink("Docs2/report.txt", &skipped_symlinks));

        // More than MANY_REMOVALS (10) files under the skipped symlink must not trip
        // `too_many_removals` and cancel the genuine deletion of `gone.txt`.
        let mut phone_files = vec![entry("keep.txt", 2, 1000), entry("gone.txt", 5, 1000)];
        let mut last_synced = baseline([("keep.txt", 2, 1000), ("gone.txt", 5, 1000)]);
        for i in 0..12 {
            let rel = format!("Docs/file_{i}.txt");
            phone_files.push(entry(&rel, 10, 1000));
            last_synced.insert(sync_key(&rel), same(10, 1000));
        }

        let removal_baseline = filter_symlink_baseline(&last_synced, &skipped_symlinks);
        let (_pc_removals, phone_removals) =
            plan_two_way_removals(&phone_files, &pc_files, &removal_baseline);
        assert_eq!(phone_removals, vec!["gone.txt".to_owned()]);

        let actions = filter_symlink_actions(
            vec![
                pull("Docs/report.txt"),
                pull("other.txt"),
                conflict("Docs/report.txt", "Docs/report (conflict-20260101-PC).txt"),
            ],
            &skipped_symlinks,
        );
        assert_eq!(actions, vec![pull("other.txt")]);
    }

    fn pats(lines: &[&str]) -> Vec<String> {
        lines.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn ignore_matcher_handles_globs_directories_root_anchors_and_negation() {
        let matcher = IgnoreMatcher::with_case_insensitive(
            &pats(&[
                "# Rime & general rules",
                "*.tmp",
                "!keep.tmp",
                "node_modules/",
                "/build",
                "out/**",
                "!out/keep.me",
                "*.userdb",
                "*.userdb.old*",
            ]),
            false,
            false,
        );

        // Globs and negation.
        assert!(matcher.is_ignored("scratch.tmp", false));
        assert!(matcher.is_ignored("sub/scratch.tmp", false));
        assert!(!matcher.is_ignored("keep.tmp", false));
        assert!(!matcher.is_ignored("sub/keep.tmp", false));

        // Directory-only rule matches directory and children, not a plain file with the same name.
        assert!(matcher.is_ignored("node_modules", true));
        assert!(!matcher.should_descend_dir("node_modules"));
        assert!(matcher.is_ignored("node_modules/pkg/index.js", false));
        assert!(matcher.is_ignored("sub/node_modules", true));
        assert!(!matcher.is_ignored("node_modules", false));

        // Root-anchored `/build` ignores root `build` (file or dir), not `sub/build`.
        assert!(matcher.is_ignored("build", true));
        assert!(!matcher.should_descend_dir("build"));
        assert!(matcher.is_ignored("build/default.yaml", false));
        assert!(!matcher.is_ignored("sub/build", true));
        assert!(matcher.should_descend_dir("sub/build"));
        assert!(!matcher.is_ignored("sub/build/default.yaml", false));

        // `out/**` lets `out` be entered so `!out/keep.me` can re-include a file inside it.
        assert!(matcher.should_descend_dir("out"));
        assert!(matcher.is_ignored("out/artifact.o", false));
        assert!(!matcher.is_ignored("out/keep.me", false));

        // Rime userdb example from #1489: live db ignored, exported `.userdb.txt` synced.
        assert!(matcher.is_ignored("luna_pinyin.userdb", true));
        assert!(matcher.is_ignored("luna_pinyin.userdb/LOCK", false));
        assert!(matcher.is_ignored("luna_pinyin.userdb.old.1", true));
        assert!(!matcher.is_ignored("luna_pinyin.userdb.txt", false));
        assert!(!matcher.is_ignored("default.custom.yaml", false));
    }

    #[test]
    fn ignore_matcher_handles_dotfiles_default_explicit_opt_in_and_switch() {
        // Default: dotfiles and dot-directories are ignored.
        let default_matcher = IgnoreMatcher::with_case_insensitive(&[], false, false);
        assert!(default_matcher.is_ignored(".env", false));
        assert!(default_matcher.is_ignored("sub/.env", false));
        assert!(default_matcher.is_ignored(".git", true));
        assert!(!default_matcher.should_descend_dir(".git"));
        assert!(default_matcher.is_ignored(".git/config", false));
        assert!(!default_matcher.is_ignored("notes.txt", false));

        // Default off, with explicit `!` opt-in for specific dotfiles and nested paths.
        let opt_in = IgnoreMatcher::with_case_insensitive(
            &pats(&["!.env", "!/.editorconfig", "!.config/settings.json", "!.rime/", ".rime/*.tmp"]),
            false,
            false,
        );
        assert!(!opt_in.is_ignored(".env", false));
        assert!(!opt_in.is_ignored("sub/.env", false));
        assert!(opt_in.is_ignored(".secret", false));
        assert!(!opt_in.is_ignored(".editorconfig", false));
        assert!(opt_in.is_ignored("sub/.editorconfig", false));

        // `.config` is entered only because `!.config/settings.json` targets inside it;
        // `.git` is still pruned and `.config/other.txt` stays ignored.
        assert!(!opt_in.should_descend_dir(".git"));
        assert!(opt_in.should_descend_dir(".config"));
        assert!(!opt_in.is_ignored(".config/settings.json", false));
        assert!(opt_in.is_ignored(".config/other.txt", false));
        assert!(opt_in.is_ignored(".config/.hidden", false));

        // `!.rime/` opts in the whole dot-directory, while still honoring later excludes
        // and still skipping nested dotfiles inside it.
        assert!(opt_in.should_descend_dir(".rime"));
        assert!(!opt_in.is_ignored(".rime/default.yaml", false));
        assert!(opt_in.is_ignored(".rime/cache.tmp", false));
        assert!(opt_in.is_ignored(".rime/.local", false));

        // Switch ON: all dotfiles sync unless excluded by a pattern.
        let all_dots = IgnoreMatcher::with_case_insensitive(&pats(&[".git/", "*.tmp"]), true, false);
        assert!(!all_dots.is_ignored(".env", false));
        assert!(!all_dots.is_ignored(".config/settings.json", false));
        assert!(all_dots.should_descend_dir(".config"));
        assert!(all_dots.is_ignored(".git", true));
        assert!(!all_dots.should_descend_dir(".git"));
        assert!(all_dots.is_ignored(".git/HEAD", false));
        assert!(all_dots.is_ignored(".scratch.tmp", false));
    }

    #[test]
    fn ignore_matcher_respects_case_sensitivity_and_windows_default() {
        let sensitive =
            IgnoreMatcher::with_case_insensitive(&pats(&["*.tmp", "build/", "!.env"]), false, false);
        assert!(sensitive.is_ignored("a.tmp", false));
        assert!(!sensitive.is_ignored("A.TMP", false));
        assert!(!sensitive.is_ignored("Build/out.o", false));
        assert!(sensitive.is_ignored(".ENV", false));

        let insensitive = IgnoreMatcher::with_case_insensitive(
            &pats(&["*.tmp", "build/", "!.env", "!.Config/App.ini"]),
            false,
            true,
        );
        assert!(insensitive.is_ignored("A.TMP", false));
        assert!(insensitive.is_ignored("BUILD", true));
        assert!(insensitive.is_ignored("Build/out.o", false));
        assert!(!insensitive.is_ignored(".ENV", false));
        assert!(insensitive.should_descend_dir(".config"));
        assert!(!insensitive.is_ignored(".config/app.ini", false));

        let platform = IgnoreMatcher::new(&pats(&["*.tmp", "build/"]), false);
        assert_eq!(platform.is_ignored("FILE.TMP", false), cfg!(windows));
        assert_eq!(platform.is_ignored("BUILD/a.bin", false), cfg!(windows));
    }

    #[test]
    fn rule_json_backward_compatibility_and_pattern_parsing_validation() {
        // Older saved rules without ignorePatterns / includeDotfiles keep today's defaults.
        let legacy: FolderSyncRule = serde_json::from_str(
            r#"{"id":"r","phoneId":"p","phoneFolder":"Download","pcFolder":"d","mode":"two_way","enabled":true}"#,
        )
        .unwrap();
        assert!(legacy.ignore_patterns.is_empty());
        assert!(!legacy.include_dotfiles);
        let serialized = serde_json::to_string(&legacy).unwrap();
        assert!(!serialized.contains("ignorePatterns"));
        assert!(!serialized.contains("includeDotfiles"));

        let parsed = parse_ignore_patterns("build/\r\n\n  \n*.tmp\n!keep.tmp\n# comment\n");
        assert_eq!(parsed, pats(&["build/", "*.tmp", "!keep.tmp", "# comment"]));
        assert!(validate_ignore_patterns("build/\n*.tmp\n!keep.tmp\n# ok").is_none());
        let err = validate_ignore_patterns("build/\n[unclosed\n*.tmp");
        assert_eq!(err.map(|(line, _)| line), Some(2));
    }

    #[test]
    fn pc_scan_and_fingerprint_apply_ignore_patterns_and_always_skip_internal_files() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("build")).unwrap();
        std::fs::create_dir_all(dir.path().join(".config")).unwrap();
        std::fs::create_dir_all(dir.path().join(".git")).unwrap();
        std::fs::write(dir.path().join("keep.txt"), b"ok").unwrap();
        std::fs::write(dir.path().join("scratch.tmp"), b"tmp").unwrap();
        std::fs::write(dir.path().join("build/gen.bin"), b"gen").unwrap();
        std::fs::write(dir.path().join(".env"), b"env").unwrap();
        std::fs::write(dir.path().join(".config/settings.json"), b"{}").unwrap();
        std::fs::write(dir.path().join(".config/other.txt"), b"x").unwrap();
        std::fs::write(dir.path().join(".git/HEAD"), b"ref").unwrap();
        std::fs::write(dir.path().join(".keep.txt.nectarlink.part"), b"part").unwrap();
        std::fs::write(dir.path().join("keep (conflict-20261216-PC).txt"), b"c").unwrap();

        let matcher =
            IgnoreMatcher::new(&pats(&["build/", "*.tmp", "!.env", "!.config/settings.json"]), false);
        let paths: Vec<String> =
            read_pc_entries_filtered(dir.path(), &matcher).into_iter().map(|e| e.rel_path).collect();
        assert_eq!(paths, vec![".config/settings.json", ".env", "keep.txt"]);

        // Even with include_dotfiles = true, NectarLink temp and conflict files stay skipped.
        let all_dots = IgnoreMatcher::new(&pats(&[".git/"]), true);
        let paths: Vec<String> =
            read_pc_entries_filtered(dir.path(), &all_dots).into_iter().map(|e| e.rel_path).collect();
        assert_eq!(
            paths,
            vec![
                ".config/other.txt",
                ".config/settings.json",
                ".env",
                "build/gen.bin",
                "keep.txt",
                "scratch.tmp"
            ]
        );

        // Changing an ignored file does not change the poller fingerprint; changing an included dotfile does.
        let rule = FolderSyncRule {
            id: "r".into(),
            phone_id: DeviceId([6; 32]).to_string(),
            phone_folder: "Rime".into(),
            pc_folder: dir.path().to_string_lossy().into_owned(),
            mode: MODE_TWO_WAY.into(),
            enabled: true,
            remove_deleted: false,
            ignore_patterns: pats(&["build/", "*.tmp", "!.env"]),
            include_dotfiles: false,
        };
        let before = fingerprint_of(std::slice::from_ref(&rule));
        std::fs::write(dir.path().join("scratch.tmp"), b"changed ignored file").unwrap();
        std::fs::write(dir.path().join("build/gen.bin"), b"changed build output").unwrap();
        assert_eq!(fingerprint_of(std::slice::from_ref(&rule)), before, "ignored edits stay invisible");
        std::fs::write(dir.path().join(".env"), b"updated env").unwrap();
        assert_ne!(fingerprint_of(std::slice::from_ref(&rule)), before, "included dotfile edit wakes poller");
    }

    #[derive(Debug)]
    struct TestStoragePlatform {
        storage: Option<nectarlink_core::FolderStorage>,
    }

    impl nectarlink_core::Platform for TestStoragePlatform {
        fn storage_list(
            &self,
            path: &str,
        ) -> Result<Vec<nectarlink_core::StorageEntry>, nectarlink_core::StorageError> {
            self.storage.as_ref().ok_or(nectarlink_core::StorageError::Unsupported)?.list(path)
        }
        fn storage_open_read(
            &self,
            path: &str,
        ) -> Result<nectarlink_core::StorageReadFile, nectarlink_core::StorageError> {
            self.storage.as_ref().ok_or(nectarlink_core::StorageError::Unsupported)?.open_read(path)
        }
        fn storage_write(
            &self,
            path: &str,
            staged: &Path,
            modified: Option<i64>,
        ) -> Result<nectarlink_core::StorageWriteDone, nectarlink_core::StorageError> {
            self.storage
                .as_ref()
                .ok_or(nectarlink_core::StorageError::Unsupported)?
                .write(path, staged, modified)
        }
        fn storage_mkdir(&self, path: &str) -> Result<(), nectarlink_core::StorageError> {
            self.storage.as_ref().ok_or(nectarlink_core::StorageError::Unsupported)?.mkdir(path)
        }
        fn storage_rename(
            &self,
            from: &str,
            to: &str,
            replace: bool,
        ) -> Result<(), nectarlink_core::StorageError> {
            self.storage.as_ref().ok_or(nectarlink_core::StorageError::Unsupported)?.rename(from, to, replace)
        }
        fn storage_delete(&self, path: &str, confirmed: bool) -> Result<(), nectarlink_core::StorageError> {
            self.storage.as_ref().ok_or(nectarlink_core::StorageError::Unsupported)?.delete(path, confirmed)
        }
    }

    async fn wait_online_peer(events: &mut tokio::sync::broadcast::Receiver<NodeEvent>, peer: DeviceId) {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
        loop {
            let left = deadline.saturating_duration_since(tokio::time::Instant::now());
            assert!(!left.is_zero(), "timed out waiting for peer to come online");
            if let Ok(Ok(NodeEvent::LinkChanged { device, link: LinkState::Online { .. } })) =
                tokio::time::timeout(left, events.recv()).await
                && device == peer
            {
                return;
            }
        }
    }

    /// End-to-end two-device sync over real QUIC storage streams: verifies
    /// protocol compatibility with standard `storage.read`/`storage.write` peers,
    /// ignored files are never sent either way, explicit dotfile opt-in works,
    /// and a previously-synced file that becomes ignored is never deleted on
    /// either side even when `remove_deleted` is enabled.
    #[tokio::test(flavor = "multi_thread")]
    async fn two_device_folder_sync_skips_ignored_files_and_never_deletes_newly_ignored_files() {
        use nectarlink_core::{
            DeviceInfo, DeviceKind, FolderStorage, NodeConfig, PlainKeyProtector, STORAGE_READ, STORAGE_WRITE,
        };
        use std::sync::Arc;

        let pc_state = tempfile::tempdir().unwrap();
        let phone_state = tempfile::tempdir().unwrap();
        let pc_sync = tempfile::tempdir().unwrap();
        let phone_root = tempfile::tempdir().unwrap();
        let phone_rime = phone_root.path().join("Rime");
        std::fs::create_dir_all(&phone_rime).unwrap();

        let make_info = |name: &str, kind: DeviceKind| DeviceInfo {
            name: name.into(),
            kind,
            os: if kind == DeviceKind::Phone { "android" } else { "windows" }.into(),
            os_ver: "test".into(),
            model: None,
            accent: None,
            screen: None,
            install_id: None,
        };

        let mut pc_cfg = NodeConfig::new(pc_state.path(), make_info("PC", DeviceKind::Desktop), "0.1.8-test");
        pc_cfg.lan_discovery = false;
        pc_cfg.away_mode = false;
        pc_cfg.key_protector = Some(Arc::new(PlainKeyProtector));
        let pc = Node::start(pc_cfg, Arc::new(TestStoragePlatform { storage: None })).await.unwrap();

        // Phone advertises only the existing storage capabilities (compatible with older peers).
        let mut phone_cfg =
            NodeConfig::new(phone_state.path(), make_info("Phone", DeviceKind::Phone), "0.1.7-older");
        phone_cfg.lan_discovery = false;
        phone_cfg.away_mode = false;
        phone_cfg.key_protector = Some(Arc::new(PlainKeyProtector));
        phone_cfg.capabilities = vec![STORAGE_READ.into(), STORAGE_WRITE.into()];
        let phone = Node::start(
            phone_cfg,
            Arc::new(TestStoragePlatform { storage: Some(FolderStorage::new(phone_root.path())) }),
        )
        .await
        .unwrap();

        let mut pc_events = pc.events();
        let mut phone_events = phone.events();
        let uri = pc.pairing_start_qr().await.unwrap();
        tokio::time::timeout(Duration::from_secs(20), phone.pairing_join(&uri.to_uri()))
            .await
            .unwrap()
            .unwrap();
        let (pc_id, phone_id) = (pc.device_id(), phone.device_id());
        wait_online_peer(&mut phone_events, pc_id).await;
        wait_online_peer(&mut pc_events, phone_id).await;
        phone.set_device_toggle(pc_id, "storage", true).unwrap();
        pc.set_device_toggle(phone_id, "storage", true).unwrap();

        // Initial files on both sides (Rime scenario from #1489 + later-ignored temp file).
        std::fs::create_dir_all(pc_sync.path().join("build")).unwrap();
        std::fs::create_dir_all(pc_sync.path().join("luna.userdb")).unwrap();
        std::fs::write(pc_sync.path().join("default.custom.yaml"), b"pc scheme").unwrap();
        std::fs::write(pc_sync.path().join("luna.userdb.txt"), b"snapshot").unwrap();
        std::fs::write(pc_sync.path().join("build/compiled.bin"), b"pc build").unwrap();
        std::fs::write(pc_sync.path().join("luna.userdb/LOCK"), b"pc lock").unwrap();
        std::fs::write(pc_sync.path().join(".rime.yaml"), b"opted-in dotfile").unwrap();
        std::fs::write(pc_sync.path().join(".secret"), b"pc secret").unwrap();
        std::fs::write(pc_sync.path().join("will_ignore_untouched.tmp"), b"synced first").unwrap();
        std::fs::write(pc_sync.path().join("will_ignore_edited.tmp"), b"before edit").unwrap();

        std::fs::create_dir_all(phone_rime.join("build")).unwrap();
        std::fs::write(phone_rime.join("phone_phrases.txt"), b"phone phrases").unwrap();
        std::fs::write(phone_rime.join("build/phone.bin"), b"phone build").unwrap();
        std::fs::write(phone_rime.join("phone.userdb.old.1"), b"old db").unwrap();
        std::fs::write(phone_rime.join(".phone_hidden"), b"phone dot").unwrap();

        let remove_file = |p: &Path| std::fs::remove_file(p).map_err(|e| e.to_string());
        let mut rule = FolderSyncRule {
            id: "rime".into(),
            phone_id: phone_id.to_string(),
            phone_folder: "Rime".into(),
            pc_folder: pc_sync.path().to_string_lossy().into_owned(),
            mode: MODE_TWO_WAY.into(),
            enabled: true,
            remove_deleted: true,
            ignore_patterns: pats(&["/build", "*.userdb", "*.userdb.old*", "!.rime.yaml"]),
            include_dotfiles: false,
        };

        // Pass 1: syncs eligible files and explicit dotfile, skips ignored and other dotfiles.
        let (report, baseline) = sync_rule_pass(
            &pc,
            phone_id,
            &rule,
            pc_sync.path(),
            "Rime",
            Baseline::new(),
            "TESTPC",
            true,
            || true,
            |_, _, _| {},
            remove_file,
        )
        .await;
        let baseline = baseline.expect("pass 1 completes");
        assert_eq!(report.failed, 0);
        assert_eq!(report.copied, 6, "4 pc->phone + .rime.yaml + 1 phone->pc");

        // Regular files and explicit dotfile synced both ways.
        assert_eq!(std::fs::read(phone_rime.join("default.custom.yaml")).unwrap(), b"pc scheme");
        assert_eq!(std::fs::read(phone_rime.join("luna.userdb.txt")).unwrap(), b"snapshot");
        assert_eq!(std::fs::read(phone_rime.join(".rime.yaml")).unwrap(), b"opted-in dotfile");
        assert_eq!(std::fs::read(phone_rime.join("will_ignore_untouched.tmp")).unwrap(), b"synced first");
        assert_eq!(std::fs::read(phone_rime.join("will_ignore_edited.tmp")).unwrap(), b"before edit");
        assert_eq!(std::fs::read(pc_sync.path().join("phone_phrases.txt")).unwrap(), b"phone phrases");

        // Ignored files and non-opted-in dotfiles were never sent either way.
        assert!(!phone_rime.join("build/compiled.bin").exists());
        assert!(!phone_rime.join("luna.userdb/LOCK").exists());
        assert!(!phone_rime.join(".secret").exists());
        assert!(!pc_sync.path().join("build/phone.bin").exists());
        assert!(!pc_sync.path().join("phone.userdb.old.1").exists());
        assert!(!pc_sync.path().join(".phone_hidden").exists());

        // Pass 2: `*.tmp` is added to ignore_patterns while `remove_deleted` is true.
        // - `will_ignore_untouched.tmp` is deleted on the PC and left unchanged on the phone:
        //   it must NOT be deleted on the phone (stays untouched, stops syncing).
        // - `will_ignore_edited.tmp` is edited on the phone:
        //   its edit must NOT be pulled to the PC.
        rule.ignore_patterns.push("*.tmp".into());
        std::fs::remove_file(pc_sync.path().join("will_ignore_untouched.tmp")).unwrap();
        std::fs::write(phone_rime.join("will_ignore_edited.tmp"), b"edited on phone after ignore").unwrap();

        let (report2, baseline2) = sync_rule_pass(
            &pc,
            phone_id,
            &rule,
            pc_sync.path(),
            "Rime",
            baseline,
            "TESTPC",
            true,
            || true,
            |_, _, _| {},
            remove_file,
        )
        .await;
        let baseline2 = baseline2.expect("pass 2 completes");
        assert_eq!(report2.copied, 0);
        assert_eq!(report2.removed, 0);
        assert_eq!(report2.failed, 0);
        assert_eq!(
            std::fs::read(phone_rime.join("will_ignore_untouched.tmp")).unwrap(),
            b"synced first",
            "newly-ignored file is never deleted on the other device"
        );
        assert!(!pc_sync.path().join("will_ignore_untouched.tmp").exists());
        assert_eq!(
            std::fs::read(pc_sync.path().join("will_ignore_edited.tmp")).unwrap(),
            b"before edit",
            "newly-ignored file stops syncing edits"
        );
        assert!(!baseline2.contains_key("will_ignore_untouched.tmp"), "dropped from baseline once ignored");
        assert!(!baseline2.contains_key("will_ignore_edited.tmp"), "dropped from baseline once ignored");

        // Pass 3: turning `include_dotfiles` on syncs remaining dotfiles both ways.
        rule.include_dotfiles = true;
        let (report3, _) = sync_rule_pass(
            &pc,
            phone_id,
            &rule,
            pc_sync.path(),
            "Rime",
            baseline2,
            "TESTPC",
            true,
            || true,
            |_, _, _| {},
            remove_file,
        )
        .await;
        assert_eq!(report3.failed, 0);
        assert_eq!(std::fs::read(phone_rime.join(".secret")).unwrap(), b"pc secret");
        assert_eq!(std::fs::read(pc_sync.path().join(".phone_hidden")).unwrap(), b"phone dot");

        pc.shutdown().await;
        phone.shutdown().await;
    }
}
