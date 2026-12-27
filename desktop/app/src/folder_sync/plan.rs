// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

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

pub fn current_date_yyyymmdd() -> String {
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

pub(super) fn matches_state(entry: &SyncEntry, state: (u64, i64)) -> bool {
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
pub(super) fn by_key<'a>(
    files: &'a [SyncEntry],
    ambiguous: &HashSet<String>,
) -> HashMap<String, &'a SyncEntry> {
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
pub(super) const MANY_REMOVALS: usize = 10;

pub(super) fn too_many_removals(removals: usize, synced: usize) -> bool {
    removals > MANY_REMOVALS && removals * 2 > synced
}

/// Both ways: what should leave the phone because it's gone from the PC. A file
/// changed on the phone since is copied back instead. See [`plan_removals`] for
/// why an empty side removes nothing.
pub fn plan_phone_removals(
    phone_files: &[SyncEntry],
    pc_files: &[SyncEntry],
    last_synced: &Baseline,
) -> Vec<String> {
    removals_from(phone_files, pc_files, last_synced, Synced::phone_unchanged)
}

/// Drops copy actions for files already scheduled for removal in this pass so
/// a removed file isn't copied back from the side it's leaving.
pub(super) fn filter_removed_actions(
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
            SyncAction::ConflictRenamePcAndPull { .. } | SyncAction::ConflictRenamePhoneAndPush { .. } => {
                true
            }
        })
        .collect()
}

pub(super) fn filter_ignored_actions(
    actions: Vec<SyncAction>,
    ignored: &IgnoredEntries,
    matcher: &IgnoreMatcher,
) -> Vec<SyncAction> {
    actions.into_iter().filter(|action| !ignored.covers_key(&action.key(), matcher)).collect()
}

pub(super) fn filter_ignored_baseline(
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
pub(super) fn reconcile_baseline(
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

/// Drops the record of each file that's missing on one side and isn't taken for
/// deleted there. With its record, it could be later on: this pass copies it
/// back, and if the copy doesn't land (the phone goes away, the disk is full, the
/// app quits), the file would look deleted by the user to the next pass, once
/// enough others are back, and would leave the other side as well. Without a
/// record it's a new file, which is only ever copied.
///
/// When a side is empty, or many files went missing at once, that's every missing
/// file, also those this rule doesn't copy back. When nothing vouches for the
/// records (`doubtful`, see [`RuleRecords::vouched_for`]), only those of files
/// that are on both sides stay. Whether any record went.
pub(super) fn forget_missing(
    records: &mut Baseline,
    rule: &FolderSyncRule,
    actions: &[SyncAction],
    removals: &Removals,
    (phone, pc): (&Listing, &Listing),
    doubtful: bool,
) -> bool {
    let coming_back: HashSet<String> = actions
        .iter()
        .filter(|action| match action {
            SyncAction::PullToPc { .. } => !pc.listed.contains(&action.key()),
            SyncAction::PushToPhone { .. } => !phone.listed.contains(&action.key()),
            SyncAction::ConflictRenamePcAndPull { .. } | SyncAction::ConflictRenamePhoneAndPush { .. } => {
                false
            }
        })
        .map(SyncAction::key)
        .collect();
    let vanished = removals.too_many > 0 || phone.files.is_empty() || pc.files.is_empty();
    let never_deletes = !rule.remove_deleted || rule.mode == MODE_PC_TO_PHONE;
    let missing = |side: &Listing, key: &str| !side.listed.contains(key) && !side.hides(key);
    let before = records.len();
    records.retain(|key, record| {
        // Nothing is removed on the word of an unverified record, and it says
        // that alike dates prove nothing about this file.
        if record.unverified {
            return true;
        }
        if doubtful && !(phone.listed.contains(key) && pc.listed.contains(key)) {
            return false;
        }
        if vanished && (missing(phone, key) || missing(pc, key)) {
            return false;
        }
        // Its folder on the other side can't be read, so it comes back later.
        let waits_to_come_back = never_deletes
            && ((rule.mode != MODE_PC_TO_PHONE && missing(pc, key) && phone.hides(key))
                || (rule.mode != MODE_PHONE_TO_PC && missing(phone, key) && pc.hides(key)));
        !coming_back.contains(key) && !waits_to_come_back
    });
    records.len() != before
}

/// When a write to the phone ran, by this PC's clock, in Unix milliseconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct WriteWindow {
    pub(super) from_ms: i64,
    pub(super) to_ms: i64,
}

/// How far the phone's clock and this PC's may disagree about when a write ran.
const CLOCK_SLACK_MS: i64 = 5_000;

/// What a write to the phone leaves on both sides. A phone from 0.1.6 on
/// answers with the date the file really has, and that's the one recorded.
/// One before answers with the date asked for, whatever the file kept, so
/// `window` is kept to check its listing against (see [`keep_listed_phone_dates`]).
pub(super) fn pushed(
    done: &nectarlink_core::StorageWriteDone,
    pc_ms: Option<i64>,
    window: WriteWindow,
) -> Copied {
    // The PC's date from before the copy: an edit made while it went across
    // is still an edit.
    let pc_ms = pc_ms.unwrap_or(done.modified);
    Copied {
        synced: Synced::new(done.size, done.modified, pc_ms),
        unsure: (!done.actual).then_some(window),
        kept_both: false,
    }
}

/// Records the date the phone lists for each file just copied to a phone from
/// before 0.1.6 (by [`sync_key`]). A phone that can't set a file's date lists
/// the time it was written. A listed date outside the write's window isn't
/// taken: it can be an edit made on the phone since, and recording it would
/// hide that edit. Such a file is copied back once on the next pass instead.
pub(super) fn keep_listed_phone_dates(
    baseline: &mut Baseline,
    pushed: &[(String, WriteWindow)],
    listed: &[SyncEntry],
) {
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

pub(super) fn now_ms() -> i64 {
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
    let phones = phone_files.iter().map(|e| (sync_key(&e.rel_path), e)).filter(unique);
    let pcs = pc_files.iter().map(|e| (sync_key(&e.rel_path), e)).filter(unique);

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
    let conflict_on_phone = |ph: &SyncEntry, pc: &SyncEntry| SyncAction::ConflictRenamePhoneAndPush {
        pc_path: pc.rel_path.clone(),
        phone_path: ph.rel_path.clone(),
        conflict_rel_path: conflict_file_name(&ph.rel_path, date_yyyymmdd, pc_hostname),
    };

    let mut actions = Vec::new();

    if mode == MODE_PC_TO_PHONE {
        for (key, pc) in pcs {
            match phone_map.get(&key).copied() {
                None => actions.push(push(pc, None)),
                Some(ph) => match changed_since(last_synced, &key, ph, pc) {
                    Changed::OnPc => actions.push(push(pc, Some(ph))),
                    // The phone's own version isn't written over.
                    Changed::OnBoth => actions.push(conflict_on_phone(ph, pc)),
                    Changed::OnPhone | Changed::Nowhere => {}
                },
            }
        }
        return actions;
    }

    let two_way = mode != MODE_PHONE_TO_PC;
    for (key, ph) in phones {
        match pc_map.get(&key).copied() {
            None => actions.push(pull(ph, None)),
            Some(pc) => match changed_since(last_synced, &key, ph, pc) {
                Changed::OnPhone => actions.push(pull(ph, Some(pc))),
                Changed::OnBoth => actions.push(conflict(ph, pc)),
                Changed::OnPc if two_way => actions.push(push(pc, Some(ph))),
                // Phone to PC: an edit made on the PC stays there. With a new
                // version on the phone as well, both are kept.
                Changed::OnPc | Changed::Nowhere => {}
            },
        }
    }
    if two_way {
        for (key, pc) in pcs {
            if !phone_map.contains_key(&key) {
                actions.push(push(pc, None));
            }
        }
    }

    actions
}

/// Where a file changed since its two copies last matched.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Changed {
    Nowhere,
    OnPhone,
    OnPc,
    /// On both, or nobody can tell: it was never synced, or its record went
    /// with an older version or a [shared name](Synced::unverified). The dates
    /// can't say which copy to keep, so both are, unless they hold the same
    /// bytes. That's checked before a conflict copy is made, so a first pass
    /// over two folders already alike makes none.
    OnBoth,
}

fn changed_since(last_synced: &Baseline, key: &str, phone: &SyncEntry, pc: &SyncEntry) -> Changed {
    // Alike dates don't prove the same bytes where the record may be another file's.
    if look_alike(phone, pc) && !unverified(last_synced, key) {
        return Changed::Nowhere;
    }
    let Some(base) = trusted(last_synced, key) else { return Changed::OnBoth };
    match (base.phone_unchanged(phone), base.pc_unchanged(pc)) {
        // Whatever their dates say.
        (true, true) => Changed::Nowhere,
        (false, true) => Changed::OnPhone,
        (true, false) => Changed::OnPc,
        (false, false) => Changed::OnBoth,
    }
}
