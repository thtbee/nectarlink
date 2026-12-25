// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

/// Whether any folder around `key`, `key` itself or the root (`""`) is in `set`.
fn holds(set: &HashSet<String>, key: &str) -> bool {
    if set.is_empty() {
        return false;
    }
    let mut end = key.len();
    loop {
        if set.contains(&key[..end]) {
            return true;
        }
        match key[..end].rfind('/') {
            Some(slash) => end = slash,
            None => return end > 0 && set.contains(""),
        }
    }
}

/// What one side of a synced folder holds, and where it couldn't look. Both
/// sides are listed into this, so a pass treats what it can't see the same
/// way on either: a file that isn't listed is gone only if it would have been
/// listed (see [`Listing::hides`]).
#[derive(Debug, Default, Clone)]
pub(super) struct Listing {
    pub(super) files: Vec<SyncEntry>,
    /// Entries skipped by the rule's ignore patterns.
    pub(super) ignored: IgnoredEntries,
    /// Folders ([`sync_key`], `""` for the whole one) that couldn't be read, or
    /// not to the end, and files whose size and date couldn't be.
    pub(super) unreadable: HashSet<String>,
    /// Folders past [`MAX_SUBFOLDER_DEPTH`].
    pub(super) too_deep: HashSet<String>,
    /// Files and folders that stay where they are: links, and what Windows
    /// hides as its own.
    pub(super) kept_out: HashSet<String>,
    /// Conflict copies, which don't sync.
    pub(super) conflicts: usize,
    /// Files this PC can't store under their name.
    pub(super) unstorable: usize,
    pub(super) listed: HashSet<String>,
    /// Files last synced whose folder seems to have moved out of reach.
    pub(super) moved: HashSet<String>,
}

impl Listing {
    /// To call once everything is listed.
    pub(super) fn finish(&mut self) {
        self.files.sort_by(|a, b| a.rel_path.cmp(&b.rel_path));
        self.listed = self.files.iter().map(|e| sync_key(&e.rel_path)).collect();
    }

    /// Whether the file under `key` may be there although it isn't listed.
    /// Nothing is copied over it, nothing is removed for its absence, and what
    /// was recorded about it stays.
    pub(super) fn hides(&self, key: &str) -> bool {
        !self.listed.contains(key)
            && (holds(&self.unreadable, key)
                || holds(&self.too_deep, key)
                || holds(&self.kept_out, key)
                || self.moved.contains(key))
    }

    /// Notes files of `last_synced` that went missing with their whole folder
    /// while a folder of that name sits too deep to be read: it was moved
    /// there, not deleted.
    pub(super) fn note_moved_too_deep(&mut self, last_synced: &Baseline) {
        if self.too_deep.is_empty() {
            return;
        }
        let deep: HashSet<&str> =
            self.too_deep.iter().map(|dir| dir.rsplit('/').next().unwrap_or(dir)).collect();
        let folders: HashSet<&str> =
            self.listed.iter().filter_map(|key| key.rsplit_once('/').map(|(dir, _)| dir)).collect();
        self.moved = last_synced
            .keys()
            .filter(|key| {
                key.rsplit_once('/').is_some_and(|(dir, _)| {
                    !folders.contains(dir) && dir.split('/').any(|part| deep.contains(part))
                })
            })
            .cloned()
            .collect();
    }
}

/// Drops copies of files either side hides.
pub(super) fn filter_hidden_actions(
    actions: Vec<SyncAction>,
    phone: &Listing,
    pc: &Listing,
) -> Vec<SyncAction> {
    actions
        .into_iter()
        .filter(|action| {
            let key = action.key();
            !phone.hides(&key) && !pc.hides(&key)
        })
        .collect()
}

/// The records of `last_synced` that a pass may act on (`hidden == false`), or
/// those it has to leave as they are.
pub(super) fn hidden_records(
    last_synced: &Baseline,
    phone: &Listing,
    pc: &Listing,
    hidden: bool,
) -> Baseline {
    last_synced
        .iter()
        .filter(|(key, _)| (phone.hides(key) || pc.hides(key)) == hidden)
        .map(|(key, synced)| (key.clone(), *synced))
        .collect()
}

/// What a pass removes from each side, and what it only leaves alone.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Removals {
    pub(super) from_pc: Vec<String>,
    pub(super) from_phone: Vec<String>,
    /// Files that look removed from the phone, or from the PC, while a folder
    /// there couldn't be read: they may have been moved into it. They're
    /// neither removed from the other side nor copied back.
    pub(super) waiting_on_pc: Vec<String>,
    pub(super) waiting_on_phone: Vec<String>,
    /// More went missing at once than anyone deletes by hand: nothing is
    /// removed (see [`too_many_removals`]).
    pub(super) too_many: usize,
}

/// Plans what `rule` removes, given what each side holds and the records a
/// pass may act on.
pub(super) fn plan_rule_removals(
    rule: &FolderSyncRule,
    phone: &Listing,
    pc: &Listing,
    records: &Baseline,
) -> Removals {
    let mut plan = Removals::default();
    if !rule.remove_deleted || rule.mode == MODE_PC_TO_PHONE {
        return plan;
    }
    let mut from_pc = plan_removals(&phone.files, &pc.files, records);
    let mut from_phone = if rule.mode == MODE_TWO_WAY {
        plan_phone_removals(&phone.files, &pc.files, records)
    } else {
        Vec::new()
    };
    let count = from_pc.len() + from_phone.len();
    if too_many_removals(count, records.len()) {
        plan.too_many = count;
        return plan;
    }
    if !phone.unreadable.is_empty() {
        plan.waiting_on_pc = std::mem::take(&mut from_pc);
    }
    if !pc.unreadable.is_empty() {
        plan.waiting_on_phone = std::mem::take(&mut from_phone);
    }
    plan.from_pc = from_pc;
    plan.from_phone = from_phone;
    plan
}
