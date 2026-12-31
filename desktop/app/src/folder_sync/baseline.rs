// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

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
/// beside it) unless the two hold the same bytes. Where files only go to the
/// phone it's the other way round: the phone's copy is renamed there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SyncAction {
    PullToPc { phone_path: String, pc_path: String },
    PushToPhone { pc_path: String, phone_path: String },
    ConflictRenamePcAndPull { phone_path: String, pc_path: String, conflict_rel_path: String },
    ConflictRenamePhoneAndPush { pc_path: String, phone_path: String, conflict_rel_path: String },
}

impl SyncAction {
    pub(super) fn key(&self) -> String {
        match self {
            Self::PullToPc { phone_path, .. } | Self::ConflictRenamePcAndPull { phone_path, .. } => {
                sync_key(phone_path)
            }
            Self::PushToPhone { pc_path, .. } | Self::ConflictRenamePhoneAndPush { pc_path, .. } => {
                sync_key(pc_path)
            }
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

    pub(super) fn phone_unchanged(&self, phone: &SyncEntry) -> bool {
        matches_state(phone, (self.size, self.phone_ms))
    }

    pub(super) fn pc_unchanged(&self, pc: &SyncEntry) -> bool {
        matches_state(pc, (self.size, self.pc_ms))
    }
}

/// What a rule last synced, by [`sync_key`].
pub type Baseline = HashMap<String, Synced>;

/// The record for `key` that can be acted on: none while it's
/// [unverified](Synced::unverified).
pub(super) fn trusted<'a>(last_synced: &'a Baseline, key: &str) -> Option<&'a Synced> {
    last_synced.get(key).filter(|s| !s.unverified)
}

pub(super) fn unverified(last_synced: &Baseline, key: &str) -> bool {
    last_synced.get(key).is_some_and(|s| s.unverified)
}

pub(super) type RuleBaselineMap = HashMap<String, RuleRecords>;

/// What a rule last synced, and what vouches for it. Nothing is deleted on the
/// word of records that nothing vouches for ([`Self::vouched_for`]).
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "SavedRule", into = "SavedRule")]
pub(super) struct RuleRecords {
    /// The version that wrote them. `None`: one from before 0.1.8, which kept the
    /// record of a file it was still bringing back when a pass was cut short.
    pub(super) by: Option<String>,
    /// The phone they're about.
    pub(super) phone: String,
    /// When the folder on this PC was made ([`folder_made`]).
    pub(super) folder_made: Option<i64>,
    pub(super) files: Baseline,
}

/// How [`RuleRecords`] are kept on disk. Before 0.1.8 a rule had its files alone.
/// Those versions can't read the new form and begin without records, which
/// deletes nothing either.
#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum SavedRule {
    Marked {
        by: String,
        phone: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        folder_made: Option<i64>,
        files: Baseline,
    },
    Old(Baseline),
}

impl From<SavedRule> for RuleRecords {
    fn from(saved: SavedRule) -> Self {
        match saved {
            SavedRule::Marked { by, phone, folder_made, files } => {
                Self { by: Some(by), phone, folder_made, files }
            }
            SavedRule::Old(files) => Self { files, ..Self::default() },
        }
    }
}

impl From<RuleRecords> for SavedRule {
    fn from(records: RuleRecords) -> Self {
        match records.by {
            Some(by) => Self::Marked {
                by,
                phone: records.phone,
                folder_made: records.folder_made,
                files: records.files,
            },
            None => Self::Old(records.files),
        }
    }
}

impl RuleRecords {
    /// Written now, about `phone` and a folder here made at `folder_made`.
    pub(super) fn new(files: Baseline, phone: &str, folder_made: Option<i64>) -> Self {
        Self { by: Some(env!("CARGO_PKG_VERSION").into()), phone: phone.into(), folder_made, files }
    }

    /// Whether a file they name that's missing now can count as deleted by the
    /// user. Not with records from before 0.1.8, and not when the folder here,
    /// made at `folder_made`, is another one than they're about: on a new disk,
    /// or made again under the same name. A `phone` paired anew may have been
    /// wiped, too.
    pub(super) fn vouched_for(&self, phone: &str, folder_made: Option<i64>) -> bool {
        self.by.is_some()
            && self.phone == phone
            && match (self.folder_made, folder_made) {
                (Some(then), Some(now)) => then == now,
                // Not every file system says.
                _ => true,
            }
    }
}

/// When the folder at `dir` was made, in Unix milliseconds: what tells it from
/// another one put in its place.
pub(super) fn folder_made(dir: &Path) -> Option<i64> {
    let made = std::fs::metadata(dir).ok()?.created().ok()?;
    i64::try_from(made.duration_since(UNIX_EPOCH).ok()?.as_millis()).ok()
}

static LAST_SYNCED: OnceLock<Mutex<RuleBaselineMap>> = OnceLock::new();

/// Publish the new folders and forget the old baseline together, before another pass can commit.
pub fn replace_rules(rules: Vec<FolderSyncRule>, forgotten: &str) {
    let mut map = baselines().lock().unwrap_or_else(|e| e.into_inner());
    settings::set_folder_sync_rules(rules);
    map.remove(forgotten);
    backoff().forget_rule(forgotten);
    forget_notes(forgotten);
    save_baselines(&map);
}

/// Makes the rule `id` sync with `phone`. What was synced with another phone
/// says nothing about this one's files: they're compared like on a first pass.
pub fn set_phone(id: &str, phone: DeviceId) {
    let mut rules = settings::folder_sync_rules();
    let Some(rule) = rules.iter_mut().find(|r| r.id == id) else { return };
    if rule.phone_id == phone.to_string() {
        return;
    }
    rule.phone_id = phone.to_string();
    replace_rules(rules, id);
}

/// Rules of the phone `old` go on with `new`, the same phone paired again.
/// Their records stay: the files on it are the same ones. A rule the user
/// already made again for `new` takes the old one's place. Whether any moved.
pub fn move_rules(rules: &mut Vec<FolderSyncRule>, old: &str, new: &str) -> bool {
    let made_again: Vec<(String, String)> = rules
        .iter()
        .filter(|r| r.phone_id == new)
        .map(|r| (r.phone_folder.clone(), r.pc_folder.clone()))
        .collect();
    let before = rules.len();
    rules.retain(|r| {
        r.phone_id != old || !made_again.contains(&(r.phone_folder.clone(), r.pc_folder.clone()))
    });
    let mut moved = rules.len() != before;
    for rule in rules.iter_mut().filter(|r| r.phone_id == old) {
        new.clone_into(&mut rule.phone_id);
        moved = true;
    }
    moved
}

pub(super) fn still_syncing(rule: &FolderSyncRule, rules: &[FolderSyncRule]) -> bool {
    rules.iter().any(|r| {
        r.id == rule.id
            && r.phone_id == rule.phone_id
            && r.phone_folder == rule.phone_folder
            && r.pc_folder == rule.pc_folder
    })
}

pub(super) fn baselines() -> &'static Mutex<RuleBaselineMap> {
    LAST_SYNCED.get_or_init(|| {
        // Without it, every file is compared again: slow, but nothing is lost.
        Mutex::new(keyed(state_file::read(&baselines_path()).or_default()))
    })
}

/// Files kept by path before 0.1.6 are looked up by [`sync_key`] now. Two
/// paths that share a key were two files, and neither one's record can stand
/// for the other, so both are dropped.
pub(super) fn keyed(saved: RuleBaselineMap) -> RuleBaselineMap {
    saved
        .into_iter()
        .map(|(rule, records)| {
            let mut out = Baseline::with_capacity(records.files.len());
            let mut shared = HashSet::new();
            for (path, synced) in records.files {
                let key = sync_key(&path);
                if out.insert(key.clone(), synced).is_some() {
                    shared.insert(key);
                }
            }
            out.retain(|key, _| !shared.contains(key));
            (rule, RuleRecords { files: out, ..records })
        })
        .collect()
}

fn baselines_path() -> PathBuf {
    core_host::host().data_dir.join("folder-sync-state.json")
}

/// Kept across restarts, so a file removed while the app was closed is still
/// recognised as removed rather than as one that was never synced.
/// Whether they're on the disk.
pub(super) fn save_baselines(map: &std::sync::MutexGuard<'_, RuleBaselineMap>) -> bool {
    // Keep the map locked from snapshot through rename so saves cannot overtake one another.
    match state_file::write_json(&baselines_path(), &**map) {
        Ok(()) => true,
        Err(error) => {
            tracing::warn!(%error, "can't save what folder sync last synced");
            false
        }
    }
}

/// Puts `records` in place of what `rule` last synced, on the disk too, before
/// its pass copies anything. `false`: the pass may not go on. The rule was
/// changed meanwhile, or the disk still has the old records, and then they're
/// kept here as well, so the next pass tries this again.
pub(super) fn save_before_copying(rule: &FolderSyncRule, records: RuleRecords) -> bool {
    let mut map = baselines().lock().unwrap_or_else(|e| e.into_inner());
    if !still_syncing(rule, &settings::folder_sync_rules()) {
        return false;
    }
    let old = map.insert(rule.id.clone(), records);
    if save_baselines(&map) {
        return true;
    }
    match old {
        Some(old) => map.insert(rule.id.clone(), old),
        None => map.remove(&rule.id),
    };
    false
}
