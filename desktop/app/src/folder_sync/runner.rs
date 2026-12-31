// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

/// Whether a sync may use this connection. Only the relay is held back: a USB
/// cable and the local network cost no data.
pub(super) fn link_allows_sync(link: &LinkState, wifi_only: bool) -> bool {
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
    /// Files changed on both sides, or on the side they'd have been written
    /// over: that version was kept beside the other.
    pub kept_both: usize,
    /// Files gone from the phone that stay on this PC, as the Recycle Bin
    /// can't take them.
    pub no_bin: usize,
    /// Files that should have been copied but couldn't be.
    pub failed: usize,
    /// Files on the phone that this PC's drive has no room for: not copied.
    pub no_room: usize,
    /// Rules whose phone said no: its "browse this phone's storage" switch
    /// for this PC is off.
    pub refused: usize,
    /// Rules whose phone folder couldn't be read for another reason.
    pub unreadable: usize,
    /// Rules whose folder on this PC couldn't be made or read.
    pub pc_unreadable: usize,
    /// Rules that are on but can't run (see [`paused_rules`]).
    pub stopped: usize,
    /// Rules held back or cut short by "Sync on Wi-Fi only".
    pub held_back: usize,
    /// How long the phones took to list the synced folders: what a pass costs
    /// them even when it finds nothing.
    pub listing: Duration,
}

/// How long a pass copies before it shows its progress.
const SHOWN_AFTER: Duration = Duration::from_secs(5);

/// Whether a pass that has copied for this long, with `left` files to go, shows its progress.
/// A folder that's being worked in, such as notes, is synced again and again, a small file at
/// a time: nobody wants a notification for each.
pub(super) fn worth_showing(copying_for: Duration, left: usize) -> bool {
    left > 0 && copying_for >= SHOWN_AFTER
}

/// A file's size and date on the phone and on the PC, where it's there.
pub(super) type FileStates = (Option<(u64, i64)>, Option<(u64, i64)>);

/// Copies that failed. The minute's pass leaves each alone for a while, longer
/// after each try, rather than trying (and showing its progress) every minute.
/// A change to the file on either side, or Sync now, tries it again at once.
#[derive(Default)]
pub(super) struct Backoff(HashMap<(String, String), Failed>);

pub(super) struct Failed {
    pub(super) states: FileStates,
    retry_at: Instant,
    pub(super) tries: u32,
    /// The drive here had no room for it.
    no_room: bool,
}

pub(super) const RETRY_FIRST: Duration = Duration::from_secs(5 * 60);
pub(super) const RETRY_MOST: Duration = Duration::from_secs(60 * 60);

impl Backoff {
    /// Whether the file under `key` failed as it is now and its wait isn't over.
    pub(super) fn waiting(&self, rule: &str, key: &str, states: FileStates, now: Instant) -> bool {
        self.0
            .get(&(rule.to_owned(), key.to_owned()))
            .is_some_and(|failed| failed.states == states && now < failed.retry_at)
    }

    pub(super) fn failed(&mut self, rule: &str, key: &str, states: FileStates, now: Instant) {
        let entry = self.0.entry((rule.to_owned(), key.to_owned())).or_insert(Failed {
            states,
            retry_at: now,
            tries: 0,
            no_room: false,
        });
        entry.no_room = false;
        entry.tries = if entry.states == states { entry.tries.saturating_add(1) } else { 1 };
        entry.states = states;
        let wait = RETRY_FIRST.saturating_mul(1 << (entry.tries - 1).min(4)).min(RETRY_MOST);
        entry.retry_at = now + wait;
    }

    /// The drive here has no room for the file under `key`. It's tried as soon as
    /// there is, or after the wait it already has.
    pub(super) fn no_room(&mut self, rule: &str, key: &str, states: FileStates, now: Instant) {
        let entry = self.0.entry((rule.to_owned(), key.to_owned())).or_insert(Failed {
            states,
            retry_at: now,
            tries: 0,
            no_room: true,
        });
        entry.states = states;
        entry.no_room = true;
    }

    /// Whether the drive had no room for the file under `key` as it is now.
    pub(super) fn had_no_room(&self, rule: &str, key: &str, states: FileStates) -> bool {
        self.0
            .get(&(rule.to_owned(), key.to_owned()))
            .is_some_and(|failed| failed.no_room && failed.states == states)
    }

    pub(super) fn succeeded(&mut self, rule: &str, key: &str) {
        self.0.remove(&(rule.to_owned(), key.to_owned()));
    }

    pub(super) fn forget_rule(&mut self, rule: &str) {
        self.0.retain(|(r, _), _| r != rule);
    }
}

pub(super) fn backoff() -> std::sync::MutexGuard<'static, Backoff> {
    static BACKOFF: OnceLock<Mutex<Backoff>> = OnceLock::new();
    BACKOFF.get_or_init(Mutex::default).lock().unwrap_or_else(|e| e.into_inner())
}

pub(super) fn mtime_ms(meta: &std::fs::Metadata) -> i64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .and_then(|d| i64::try_from(d.as_millis()).ok())
        .unwrap_or(0)
}

/// A copy that went across, as both sides have it now.
pub(super) struct Copied {
    pub(super) synced: Synced,
    /// A write to a phone from before 0.1.6, whose answer carries the date
    /// asked for rather than the one the file kept: when the write ran.
    pub(super) unsure: Option<WriteWindow>,
    /// The other side's own version was kept beside it.
    pub(super) kept_both: bool,
}

/// Why a copy didn't go across.
enum NotCopied {
    /// What the synced folder is on isn't in the phone any more, such as an SD card: whatever's
    /// sent there is taken whole and then refused.
    StorageGone,
    Failed(String),
}

impl From<String> for NotCopied {
    fn from(reason: String) -> Self {
        Self::Failed(reason)
    }
}

/// Carries out one copy. `phone_listed` and `listed` are the file's size and
/// date on the phone and on the PC when the pass looked. `None`: the file
/// changed since, and nothing was done. `may_go_on`: whether a copy that was cut off may go
/// on over the connection there is by then.
async fn copy(
    pass: &Pass<'_>,
    phone_now: &mut PhoneNow<'_>,
    action: SyncAction,
    (phone_listed, listed): FileStates,
    may_go_on: impl Fn() -> bool,
) -> Result<Option<Copied>, NotCopied> {
    let Pass { node, peer, rule, pc_dir, .. } = *pass;
    let pc_ms = listed.map(|(_, ms)| ms);
    let pulled = |size: u64, phone_ms: i64, dest: &Path, kept_both: bool| {
        // The date the PC really kept: FAT drives round it, for one.
        let pc_ms = std::fs::symlink_metadata(dest).map_or(phone_ms, |m| mtime_ms(&m));
        Some(Copied { synced: Synced::new(size, phone_ms, pc_ms), unsure: None, kept_both })
    };
    match action {
        SyncAction::PullToPc { phone_path, pc_path } => {
            let remote = join_phone_path(&rule.phone_folder, &phone_path);
            let fetched = fetch_phone_file(node, peer, remote, pc_dir, &pc_path, may_go_on).await?;
            let pc_dir = pc_dir.to_path_buf();
            let put = tokio::task::spawn_blocking(move || {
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
                let placed = place_pull(&fetched.part, &dest, listed, conflict).map_err(|e| e.to_string())?;
                if placed == Pulled::Refused {
                    return Ok(None);
                }
                keep_phone_date(&dest, fetched.phone_ms);
                Ok::<_, String>(pulled(fetched.size, fetched.phone_ms, &dest, placed == Pulled::KeptBoth))
            });
            Ok(put.await.map_err(|e| e.to_string())??)
        }
        SyncAction::PushToPhone { pc_path, phone_path } => {
            let src = pushable(pc_dir, &pc_path)?;
            if !phone_now.is_still(&phone_path, phone_listed).await? {
                return Ok(None);
            }
            let there = match phone_listed {
                Some((size, ms)) => {
                    let remote = join_phone_path(&rule.phone_folder, &phone_path);
                    match version_there(node, peer, remote).await? {
                        // The listing can be some seconds old, and an edit can keep the size.
                        Some(there) if there.size == size && (there.modified - ms.max(0)).abs() <= 2_000 => {
                            Some(there)
                        }
                        _ => return Ok(None),
                    }
                }
                None => None,
            };
            let parent_rel = phone_path.rsplit_once('/').map_or("", |(parent, _)| parent);
            if !phone_now.has_folder(parent_rel).await {
                return Err(NotCopied::StorageGone);
            }
            let remote = join_phone_path(&rule.phone_folder, &phone_path);
            Ok(push_file(node, peer, remote, &src, pc_ms, there).await?)
        }
        SyncAction::ConflictRenamePhoneAndPush { pc_path, phone_path, conflict_rel_path } => {
            let src = pushable(pc_dir, &pc_path)?;
            let remote = join_phone_path(&rule.phone_folder, &phone_path);
            // A file of another size can't hold the same bytes. Otherwise the
            // phone can't hash one, so it's read across, which costs what
            // writing it would.
            if let (Some((phone_size, _)), Some((pc_size, pc_ms))) = (phone_listed, listed)
                && phone_size == pc_size
            {
                let (_, phone_ms, phone_hash) = hash_phone_file(node, peer, remote.clone()).await?;
                let path = src.clone();
                let (pc_hash, unchanged) = tokio::task::spawn_blocking(move || {
                    let hash = hash_file(&path)?;
                    Ok::<_, std::io::Error>((hash, still_as_listed(&path, listed)?))
                })
                .await
                .map_err(|e| e.to_string())?
                .map_err(|e| e.to_string())?;
                if !unchanged {
                    return Ok(None);
                }
                if pc_hash == phone_hash {
                    return Ok(Some(Copied {
                        synced: Synced::new(pc_size, phone_ms, pc_ms),
                        unsure: None,
                        kept_both: false,
                    }));
                }
            }
            if !phone_now.is_still(&phone_path, phone_listed).await? {
                return Ok(None);
            }
            // The phone's copy has to be safe before the PC's takes its place.
            let kept = join_phone_path(&rule.phone_folder, &phone_now.free_name(&conflict_rel_path).await?);
            node.storage_rename(peer, remote.clone(), kept.clone(), false)
                .await
                .map_err(|e| e.to_string())?;
            match push_file(node, peer, remote.clone(), &src, pc_ms, None).await {
                Ok(copied) => Ok(copied.map(|copied| Copied { kept_both: true, ..copied })),
                Err(error) => {
                    // Refused if the PC's copy did land: then both are there.
                    let _ = node.storage_rename(peer, kept, remote, false).await;
                    Err(error.into())
                }
            }
        }
        SyncAction::ConflictRenamePcAndPull { phone_path, pc_path, conflict_rel_path } => {
            let _ = resolve_inside_pc_dir(pc_dir, &conflict_rel_path).map_err(|e| e.to_string())?;
            let remote = join_phone_path(&rule.phone_folder, &phone_path);
            let fetched = fetch_phone_file(node, peer, remote, pc_dir, &pc_path, may_go_on).await?;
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
                Ok((dest, Settled::Placed(kept))) => {
                    keep_phone_date(&dest, fetched.phone_ms);
                    Ok(pulled(fetched.size, fetched.phone_ms, &dest, kept.is_some()))
                }
                // What was compared, not a fresh look: an edit since is still an edit.
                Ok((_, Settled::Alike { pc_ms })) => Ok(Some(Copied {
                    synced: Synced::new(fetched.size, fetched.phone_ms, pc_ms),
                    unsure: None,
                    kept_both: false,
                })),
                Ok((_, Settled::Changed)) => Ok(None),
                Err(error) => {
                    safe_remove_part(pc_dir, &pc_path_for_cleanup, &fetched.part);
                    Err(error.into())
                }
            }
        }
    }
}

/// The PC's file at `pc_path`, if it's one that may go to the phone.
fn pushable(pc_dir: &Path, pc_path: &str) -> Result<PathBuf, String> {
    let src = resolve_inside_pc_dir(pc_dir, pc_path).map_err(|e| e.to_string())?;
    if !std::fs::symlink_metadata(&src).is_ok_and(|m| m.is_file()) {
        return Err("refusing to push non-file or symlink from synced folder".into());
    }
    Ok(src)
}

/// The version of the file at `remote` as the phone would compare it, if there is one.
async fn version_there(
    node: &Node,
    peer: DeviceId,
    remote: String,
) -> Result<Option<StorageVersion>, String> {
    match node.storage_read_stream(peer, remote, 0, Some(0)).await {
        Ok((meta, _)) => Ok(Some(StorageVersion { size: meta.size, modified: meta.modified.max(0) })),
        Err(nectarlink_core::Error::NotFound) => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

/// Puts `src` at `remote`, over the version `there`, or where nothing is. `None`: the phone
/// has another one by now, saved while this one was on its way.
async fn push_file(
    node: &Node,
    peer: DeviceId,
    remote: String,
    src: &Path,
    pc_ms: Option<i64>,
    there: Option<StorageVersion>,
) -> Result<Option<Copied>, String> {
    let from_ms = now_ms();
    match node.storage_write_over(peer, remote, src, Vec::from_iter(there)).await {
        Ok(done) => Ok(Some(pushed(&done, pc_ms, WriteWindow { from_ms, to_ms: now_ms() }))),
        Err(e) if e.is_another_version() => Ok(None),
        Err(e) => Err(e.to_string()),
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

/// Whether nothing is at `rel_path` in the PC's folder, and that's certain.
fn gone_from_pc(pc_dir: &Path, rel_path: &str) -> bool {
    pc_dir.is_dir()
        && resolve_inside_pc_dir(pc_dir, rel_path).is_ok_and(|path| {
            std::fs::symlink_metadata(path).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
        })
}

/// What a pass does with files on this PC, so tests can stand in for it.
#[derive(Clone, Copy)]
pub(super) struct PcFiles {
    pub(super) read_dir: fn(&Path) -> DirEntries,
    pub(super) remove: fn(&Path) -> Result<(), NotRecycled>,
    /// Free bytes on the drive a folder is on, if it says.
    pub(super) free_space: fn(&Path) -> Option<u64>,
}

impl PcFiles {
    async fn free(self, dir: &Path) -> Option<u64> {
        let dir = dir.to_path_buf();
        tokio::task::spawn_blocking(move || (self.free_space)(&dir)).await.ok().flatten()
    }

    /// Whether the drive `dir` is on takes `size` more bytes and keeps some free.
    async fn has_room(self, dir: &Path, size: u64) -> bool {
        crate::phone_files::has_room(self.free(dir).await, size)
    }
}

/// Why a file didn't go to the Recycle Bin (or the Trash). It's still where it was.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotRecycled {
    /// The bin can't take it: its drive has none, or the file is too large.
    /// Linux has a Trash wherever the user has a home folder.
    #[cfg_attr(target_os = "linux", allow(dead_code))]
    NoBin,
    Failed(String),
}

impl From<String> for NotRecycled {
    fn from(reason: String) -> Self {
        Self::Failed(reason)
    }
}

/// What a pass is about to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Step {
    Copy,
    Remove,
}

/// Whether a pass may take its next [`Step`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum GoOn {
    Yes,
    /// "Sync on Wi-Fi only" is on, and the phone went away.
    WaitForWifi,
    /// The rule was changed, turned off or removed since the pass began.
    Stop,
}

/// Whether the pass that began with `rule` may still take `step`, going by the
/// rules as they are `now`. A first pass can take hours.
pub(super) fn rule_goes_on(rule: &FolderSyncRule, now: &[FolderSyncRule], step: Step) -> bool {
    now.iter().any(|r| {
        FolderSyncRule { remove_deleted: rule.remove_deleted, ..r.clone() } == *rule
            && (step == Step::Copy || r.remove_deleted)
    })
}

/// One pass over one rule's folders.
pub(super) struct Pass<'a> {
    pub(super) node: &'a Node,
    pub(super) peer: DeviceId,
    pub(super) rule: &'a FolderSyncRule,
    pub(super) pc_dir: &'a Path,
    pub(super) phone_folder: &'a str,
    pub(super) pc_hostname: &'a str,
    /// The user asked: copies that failed lately are tried again too.
    pub(super) retry_failed: bool,
    /// True until the rule has completed at least one pass (no saved entry in
    /// `folder-sync-state.json`, distinct from an empty saved baseline).
    pub(super) first_pass: bool,
    /// Nothing vouches for what was last synced: nothing is deleted on its word
    /// (see [`RuleRecords::vouched_for`]).
    pub(super) doubtful: bool,
    /// The phone is reached over the internet, maybe on its mobile data.
    pub(super) phone_away: bool,
    pub(super) pc_files: PcFiles,
}

/// Whether listing the phone's folder failed as the phone went away, which isn't a problem with
/// the folder. One that's still `connected` just took too long to read it.
pub(super) fn went_away(error: &nectarlink_core::Error, connected: bool) -> bool {
    match error {
        nectarlink_core::Error::Offline => true,
        nectarlink_core::Error::Timeout => !connected,
        _ => false,
    }
}

/// Executes one sync pass for a single [`FolderSyncRule`].
///
/// Both the phone listing (`storage.list`) and the PC scan are filtered by the
/// same compiled [`IgnoreMatcher`]. Files that match an ignore pattern stop
/// syncing and are stripped from the removal baseline so newly-ignored files
/// stay on both sides and are never deleted. A file in a folder that couldn't
/// be read on either side is left alone, with its record (see [`Listing::hides`]).
///
/// Files that are missing on one side and come back from the other lose their
/// record first (see [`forget_missing`]). `save_first` puts that on the disk and
/// says whether it's there: if it isn't, nothing is copied or removed.
///
/// Returns what it did, what to record, and what the rule's row should say
/// (`None`: what it says already).
pub(super) async fn sync_rule_pass<FSave, FSaved, FGoOn, FProgress>(
    pass: &Pass<'_>,
    last_synced: Baseline,
    save_first: FSave,
    go_on: FGoOn,
    mut on_progress: FProgress,
) -> (SyncReport, Option<Baseline>, Option<RuleNotes>)
where
    FSave: FnOnce(Baseline) -> FSaved,
    FSaved: Future<Output = bool>,
    FGoOn: Fn(Step) -> GoOn,
    FProgress: FnMut(usize, usize, bool),
{
    let Pass {
        node,
        peer,
        rule,
        pc_dir,
        phone_folder,
        pc_hostname,
        retry_failed,
        first_pass,
        doubtful,
        phone_away,
        pc_files: io,
    } = *pass;
    let _under_way = SYNC.begin();
    let mut report = SyncReport::default();
    let matcher = rule.ignore_matcher();
    let started = Instant::now();
    // On the first pass of a PC-to-phone rule, create a missing target folder
    // on the phone just as `sync_now` creates a missing PC folder (#1717).
    let list_result = match list_phone_entries(node, peer, phone_folder, &matcher).await {
        Err(nectarlink_core::Error::NotFound) if rule.mode == MODE_PC_TO_PHONE && first_pass => {
            match node.storage_mkdir(peer, phone_folder.to_owned()).await {
                Ok(()) => list_phone_entries(node, peer, phone_folder, &matcher).await,
                Err(err) => Err(err),
            }
        }
        other => other,
    };
    let mut phone = match list_result {
        Ok(listed) => {
            report.listing = started.elapsed();
            listed
        }
        Err(nectarlink_core::Error::Denied) => {
            report.refused += 1;
            return (report, None, Some(RuleNotes::stopped(refused_text())));
        }
        Err(err) => {
            // A warning: it's what the "Couldn't read the folder" message rests on (#1166).
            tracing::warn!(rule = %rule.id, %err, "can't list the phone folder");
            report.unreadable += 1;
            let away = went_away(&err, node.session_epoch(&peer).is_some());
            return (report, None, (!away).then(|| RuleNotes::stopped(phone_unreadable_text())));
        }
    };
    let listed = tokio::task::spawn_blocking({
        let pc_dir = pc_dir.to_path_buf();
        let matcher = matcher.clone();
        move || list_pc_entries(&pc_dir, &matcher, io.read_dir)
    })
    .await
    .unwrap_or_else(|error| Err(std::io::Error::other(error)));
    let mut pc = match listed {
        Ok(listed) => listed,
        Err(error) => {
            tracing::warn!(rule = %rule.id, %error, "can't read the synced folder on this PC");
            report.pc_unreadable += 1;
            return (report, None, Some(RuleNotes::stopped(pc_unreadable_text())));
        }
    };
    phone.note_moved_too_deep(&last_synced);
    pc.note_moved_too_deep(&last_synced);
    let mut ignored = std::mem::take(&mut phone.ignored);
    ignored.extend(std::mem::take(&mut pc.ignored));

    let actions = plan_two_way_sync(&phone.files, &pc.files, &last_synced, &rule.mode, pc_hostname);
    // What a side couldn't show and ignored entries aren't deletions, and must
    // neither cause removals nor inflate the `too_many_removals` threshold.
    let records =
        filter_ignored_baseline(&hidden_records(&last_synced, &phone, &pc, false), &ignored, &matcher);
    let removals =
        if doubtful { Removals::default() } else { plan_rule_removals(rule, &phone, &pc, &records) };
    let leaving_pc: Vec<String> = [&removals.from_pc[..], &removals.waiting_on_pc].concat();
    let leaving_phone: Vec<String> = [&removals.from_phone[..], &removals.waiting_on_phone].concat();
    // What's being removed isn't copied back from the side it's leaving, and
    // entries a side hides or the rule ignores are never copied either.
    let actions = filter_ignored_actions(
        filter_hidden_actions(filter_removed_actions(actions, &leaving_pc, &leaving_phone), &phone, &pc),
        &ignored,
        &matcher,
    );
    let hidden = hidden_records(&last_synced, &phone, &pc, true);
    let mut updated_baseline = reconcile_baseline(last_synced, &phone.files, &pc.files);
    for (key, record) in hidden {
        let shared_name = unverified(&updated_baseline, &key);
        updated_baseline.insert(key, Synced { unverified: record.unverified || shared_name, ..record });
    }
    let mut updated_baseline = filter_ignored_baseline(&updated_baseline, &ignored, &matcher);
    // Before the copies that failed lately are left out: theirs can wait for hours.
    let forgot = forget_missing(&mut updated_baseline, rule, &actions, &removals, (&phone, &pc), doubtful);
    let mut notes = RuleNotes {
        unreadable: phone.unreadable.len() + pc.unreadable.len(),
        too_many: removals.too_many,
        conflicts: phone.conflicts + pc.conflicts,
        too_deep: phone.too_deep.union(&pc.too_deep).count(),
        unstorable: if rule.mode == MODE_PC_TO_PHONE { 0 } else { phone.unstorable },
        ..RuleNotes::default()
    };
    let (phone_files, pc_files) = (phone.files, pc.files);

    let ambiguous = ambiguous_keys(&phone_files, &pc_files);
    if !ambiguous.is_empty() {
        note_ambiguous(&rule.id, ambiguous.len());
    }
    let phone_map = by_key(&phone_files, &ambiguous);
    let pc_map = by_key(&pc_files, &ambiguous);
    let now = Instant::now();
    // What didn't fit and isn't tried this time.
    let mut left_out = Vec::new();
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
        .filter(|(key, states, _)| {
            let backoff = backoff();
            let didnt_fit = backoff.had_no_room(&rule.id, key, *states);
            // What didn't fit isn't brought over the phone's mobile data once more.
            let wait =
                !retry_failed && (backoff.waiting(&rule.id, key, *states, now) || (phone_away && didnt_fit));
            if wait && didnt_fit {
                left_out.extend(states.0.map(|(size, _)| size));
            }
            !wait
        })
        .collect();
    if !left_out.is_empty() {
        let free = io.free(pc_dir).await;
        report.no_room = left_out.iter().filter(|size| !crate::phone_files::has_room(free, **size)).count();
    }

    // A quiet notification with a bar while files go across (#491), for a pass
    // that takes a while: one whose copies all fail shows nothing either.
    let total = actions.len();
    if forgot && !save_first(updated_baseline.clone()).await {
        // With the old records still on the disk, a copy that lands makes the
        // files still missing look deleted after the next start.
        if go_on(Step::Copy) != GoOn::Stop {
            report.failed = total;
        }
        return (report, None, Some(notes));
    }
    let mut toast_shown = false;
    let copying_since = Instant::now();
    let mut unsure = Vec::new();
    let mut phone_now = PhoneNow::new(node, peer, &rule.phone_folder);
    for (done, (key, states, action)) in actions.into_iter().enumerate() {
        match go_on(Step::Copy) {
            GoOn::Yes => {}
            GoOn::WaitForWifi => {
                report.held_back = 1;
                break;
            }
            GoOn::Stop => break,
        }
        // Looked at for each file: smaller ones may still fit.
        let arriving = match action {
            SyncAction::PullToPc { .. } | SyncAction::ConflictRenamePcAndPull { .. } => {
                states.0.map(|(size, _)| size)
            }
            SyncAction::PushToPhone { .. } | SyncAction::ConflictRenamePhoneAndPush { .. } => None,
        };
        if let Some(size) = arriving
            && !io.has_room(pc_dir, size).await
        {
            backoff().no_room(&rule.id, &key, states, Instant::now());
            report.no_room += 1;
            if toast_shown {
                on_progress(done + 1, total, false);
            }
            continue;
        }
        let may_go_on = || go_on(Step::Copy) == GoOn::Yes;
        match copy(pass, &mut phone_now, action, states, may_go_on).await {
            Ok(None) => {
                // Being edited on either side: the next pass looks again.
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
                report.kept_both += usize::from(copied.kept_both);
                if toast_shown || worth_showing(copying_since.elapsed(), total - done - 1) {
                    on_progress(done + 1, total, !toast_shown);
                    toast_shown = true;
                }
            }
            Err(NotCopied::StorageGone) => {
                tracing::warn!(rule = %rule.id, "the phone doesn't have the synced folder's storage any more");
                report.unreadable += 1;
                if toast_shown {
                    on_progress(total, total, false);
                }
                // Nothing is deleted either: what's missing there now says nothing.
                return (report, Some(updated_baseline), Some(RuleNotes::stopped(phone_unreadable_text())));
            }
            Err(NotCopied::Failed(error)) => {
                tracing::warn!(rule = %rule.id, %error, "can't copy a synced file");
                backoff().failed(&rule.id, &key, states, Instant::now());
                // Something else took the room while it came.
                if let Some(size) = arriving
                    && !io.has_room(pc_dir, size).await
                {
                    backoff().no_room(&rule.id, &key, states, Instant::now());
                    report.no_room += 1;
                } else {
                    report.failed += 1;
                }
                if toast_shown {
                    on_progress(done + 1, total, false);
                }
            }
        }
    }

    // What a phone from before 0.1.6 really kept for what went to it.
    if !unsure.is_empty()
        && let Ok(fresh) = list_phone_entries(node, peer, phone_folder, &matcher).await
    {
        keep_listed_phone_dates(&mut updated_baseline, &unsure, &fresh.files);
    }

    // Whether to stop before the next removal.
    let stop_removing = |report: &mut SyncReport| match go_on(Step::Remove) {
        GoOn::Yes => false,
        GoOn::WaitForWifi => {
            report.held_back = 1;
            true
        }
        GoOn::Stop => true,
    };

    for rel_path in removals.from_pc {
        let Some(entry) = pc_map.get(&sync_key(&rel_path)) else { continue };
        if stop_removing(&mut report) {
            break;
        }
        // Back on the phone, or it was only missed in a long listing.
        if !phone_now.is_still(&rel_path, None).await.unwrap_or(false) {
            continue;
        }
        let listed = (entry.size, entry.modified_ms);
        let pc_dir_for_remove = pc_dir.to_path_buf();
        let rel_for_remove = rel_path.clone();
        let recycled = tokio::task::spawn_blocking(move || {
            let failed = |e: std::io::Error| NotRecycled::Failed(e.to_string());
            let path = resolve_inside_pc_dir(&pc_dir_for_remove, &rel_for_remove).map_err(failed)?;
            if !still_as_listed(&path, Some(listed)).map_err(failed)? {
                return Ok(false);
            }
            (io.remove)(&path).map(|()| true)
        })
        .await;
        match recycled {
            Ok(Ok(false)) => continue,
            Ok(Ok(true)) => {
                updated_baseline.remove(&sync_key(&rel_path));
                report.removed += 1;
            }
            // Never deleted for good instead. The rule's row says it's still here.
            Ok(Err(NotRecycled::NoBin)) => report.no_bin += 1,
            Ok(Err(NotRecycled::Failed(reason))) => tracing::warn!(reason, "can't remove a synced file"),
            Err(error) => tracing::warn!(%error, "can't remove a synced file"),
        }
    }

    for rel_path in removals.from_phone {
        let Some(entry) = phone_map.get(&sync_key(&rel_path)) else { continue };
        if stop_removing(&mut report) {
            break;
        }
        // Edited on the phone since, or back on the PC: a program that saves
        // by writing a new file takes the old one away for a moment.
        let listed = Some((entry.size, entry.modified_ms));
        if !phone_now.is_still(&rel_path, listed).await.unwrap_or(false) || !gone_from_pc(pc_dir, &rel_path) {
            continue;
        }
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

    notes.no_bin = report.no_bin;
    notes.no_room = report.no_room;
    notes.conflicts += report.kept_both;
    (report, Some(updated_baseline), Some(notes))
}

fn refused_text() -> String {
    tr!("FolderSync", "The phone hasn't let this PC into its files yet. Allow it on the phone.")
}

fn phone_unreadable_text() -> String {
    tr!("FolderSync", "Couldn't read the folder on the phone. Check that it's connected.")
}

fn pc_unreadable_text() -> String {
    tr!("FolderSync", "Couldn't open the synced folder on this PC. Check that its drive is connected.")
}

/// The rules that can run, and how many that are on can't: their phone isn't
/// paired any more, or they share a folder (see [`paused_rules`]). Their rows
/// say so, whether a phone is connected or not.
async fn runnable_rules(node: &Node) -> (Vec<FolderSyncRule>, usize) {
    let (rules, off): (Vec<_>, Vec<_>) = settings::folder_sync_rules().into_iter().partition(|r| r.enabled);
    for rule in off {
        forget_notes(&rule.id);
    }
    // Without the list, every phone counts as paired: a pass finds out.
    let paired: Option<HashSet<DeviceId>> =
        node.paired_devices().ok().map(|devices| devices.iter().map(|d| d.id).collect());
    let on = rules.len();
    let (rules, gone): (Vec<_>, Vec<_>) = rules.into_iter().partition(|rule| {
        rule.phone_id
            .parse::<DeviceId>()
            .is_ok_and(|phone| paired.as_ref().is_none_or(|p| p.contains(&phone)))
    });
    for rule in gone {
        let text = tr!("FolderSync", "Its phone isn't paired any more. Edit it to choose another phone.");
        note(&rule.id, RuleNotes::stopped(text));
    }
    // Following links and mapped drives can wait on a disk or a network.
    let Ok((rules, paused)) = tokio::task::spawn_blocking(move || {
        let paused = paused_rules(&rules);
        (rules, paused)
    })
    .await
    else {
        return (Vec::new(), on);
    };
    let mut runnable = Vec::with_capacity(rules.len());
    for rule in rules {
        match paused.get(&rule.id) {
            Some((shared, other)) => note(&rule.id, RuleNotes::stopped(paused_text(*shared, other))),
            None => {
                clear_stopped(&rule.id);
                runnable.push(rule);
            }
        }
    }
    let stopped = on - runnable.len();
    (runnable, stopped)
}

/// Runs all enabled [`FolderSyncRule`]s once against `node`. `retry_failed`:
/// the user asked, so copies that failed lately are tried again too.
pub async fn sync_now(node: &Node, retry_failed: bool) -> SyncReport {
    // One pass at a time. Sync now during the minute's pass waits for it,
    // then finds only what's left, rather than copying the same files twice.
    static PASS: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _pass = PASS.lock().await;

    let (rules, stopped) = runnable_rules(node).await;
    let mut report = SyncReport { stopped, ..SyncReport::default() };
    let pc_hostname = hostname::get().ok().and_then(|h| h.into_string().ok()).unwrap_or_else(|| "PC".into());

    for rule in rules {
        let Ok(peer) = rule.phone_id.parse::<DeviceId>() else {
            continue;
        };
        if !sync_allowed(peer) {
            report.held_back += 1;
            continue;
        }
        let pc_dir = PathBuf::from(&rule.pc_folder);
        if let Err(error) = tokio::fs::create_dir_all(&pc_dir).await {
            tracing::warn!(rule = %rule.id, %error, "can't make the synced folder on this PC");
            report.pc_unreadable += 1;
            note(&rule.id, RuleNotes::stopped(pc_unreadable_text()));
            continue;
        }
        let Some(phone_folder) = phone_storage_relative(&rule.phone_folder) else {
            tracing::warn!(rule = %rule.id, "the phone folder is the storage root alone");
            report.unreadable += 1;
            continue;
        };
        let Ok((saved_records, made)) = tokio::task::spawn_blocking({
            let (id, dir) = (rule.id.clone(), pc_dir.clone());
            move || {
                let records = baselines().lock().unwrap_or_else(|e| e.into_inner()).get(&id).cloned();
                (records, folder_made(&dir))
            }
        })
        .await
        else {
            report.unreadable += 1;
            continue;
        };
        let first_pass = saved_records.is_none();
        let doubtful = saved_records.as_ref().is_some_and(|r| !r.vouched_for(&rule.phone_id, made));
        if doubtful {
            tracing::info!(rule = %rule.id, "folder sync deletes nothing this time: its records are from an older version, or about another folder or phone");
        }
        let last_synced = saved_records.unwrap_or_default().files;

        let (phone_name, phone_away) = core_host::host().hub.read(|s| {
            let away = s.devices.iter().any(|d| {
                d.id == peer && matches!(d.link, LinkState::Online { path: ConnectionPath::Relay, .. })
            });
            (s.name_of(&peer).unwrap_or_default(), away)
        });
        let pass = Pass {
            node,
            peer,
            rule: &rule,
            pc_dir: &pc_dir,
            phone_folder: &phone_folder,
            pc_hostname: &pc_hostname,
            retry_failed,
            first_pass,
            doubtful,
            phone_away,
            pc_files: PcFiles {
                read_dir,
                remove: crate::platform::shell::recycle_file,
                free_space: crate::platform::free_space,
            },
        };
        let (rule_report, updated_baseline, notes) = sync_rule_pass(
            &pass,
            last_synced,
            |records| {
                let rule = rule.clone();
                async move {
                    let records = RuleRecords::new(records, &rule.phone_id, made);
                    tokio::task::spawn_blocking(move || save_before_copying(&rule, records))
                        .await
                        .unwrap_or(false)
                }
            },
            |step| {
                if !rule_goes_on(&rule, &settings::folder_sync_rules(), step) {
                    GoOn::Stop
                } else if sync_allowed(peer) {
                    GoOn::Yes
                } else {
                    GoOn::WaitForWifi
                }
            },
            |done, total, first| show_progress(&rule, &phone_name, done, total, first),
        )
        .await;
        report.copied += rule_report.copied;
        report.removed += rule_report.removed;
        report.kept_both += rule_report.kept_both;
        report.no_bin += rule_report.no_bin;
        report.failed += rule_report.failed;
        report.no_room += rule_report.no_room;
        report.refused += rule_report.refused;
        report.unreadable += rule_report.unreadable;
        report.pc_unreadable += rule_report.pc_unreadable;
        report.held_back += rule_report.held_back;
        report.listing += rule_report.listing;
        if let Some(notes) = notes {
            note(&rule.id, notes);
        }

        if let Some(updated_baseline) = updated_baseline
            && let Err(error) = tokio::task::spawn_blocking(move || {
                let records = RuleRecords::new(updated_baseline, &rule.phone_id, made);
                let mut map = baselines().lock().unwrap_or_else(|e| e.into_inner());
                if still_syncing(&rule, &settings::folder_sync_rules()) && map.get(&rule.id) != Some(&records)
                {
                    map.insert(rule.id, records);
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

/// What **Sync now** says about its pass.
pub(super) fn report_text(report: &SyncReport) -> String {
    let done = report.copied + report.removed;
    let not_synced = report.unreadable + report.pc_unreadable + report.stopped;
    // A refusal comes first: it's the one the user has to act on, on the phone.
    if report.refused > 0 {
        refused_text()
    } else if report.held_back > 0 {
        tr!("FolderSync", "Waiting for Wi-Fi, because Sync on Wi-Fi only is on.")
    } else if report.failed > 0 {
        tr!(
            "FolderSync",
            "Files that couldn't be copied: %1 of %2.",
            report.failed,
            report.copied + report.failed
        )
    } else if report.no_room > 0 {
        let no_room = RuleNotes { no_room: report.no_room, ..RuleNotes::default() }.text();
        if done > 0 { format!("{} {no_room}", tr!("FolderSync", "Files synced: %1.", done)) } else { no_room }
    } else if done > 0 && not_synced > 0 {
        tr!(
            "FolderSync",
            "Files synced: %1. Folders that couldn't be synced: %2. Settings › Files says why.",
            done,
            not_synced
        )
    } else if done > 0 && report.kept_both > 0 {
        tr!("FolderSync", "Files synced: %1. Changed on both sides, both kept: %2.", done, report.kept_both)
    } else if done > 0 {
        tr!("FolderSync", "Files synced: %1.", done)
    } else if report.unreadable > 0 {
        phone_unreadable_text()
    } else if report.pc_unreadable > 0 {
        pc_unreadable_text()
    } else if report.stopped > 0 {
        tr!("FolderSync", "Synced folders that are paused: %1. Settings › Files says why.", report.stopped)
    } else if report.no_bin > 0 {
        RuleNotes { no_bin: report.no_bin, ..RuleNotes::default() }.text()
    } else {
        tr!("FolderSync", "Folders are up to date.")
    }
}

/// Triggers an immediate folder sync pass on the core runtime.
pub fn trigger_sync_now() {
    core_host::spawn(async {
        if let Some(node) = core_host::node() {
            let report = sync_now(&node, true).await;
            crate::bridge::app::show_message(report_text(&report));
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
/// Allowed choices for the folder sync interval setting, in seconds (#1335, #1599).
pub const INTERVAL_CHOICES_SECS: [u32; 6] = [5, 15, 30, 60, 300, 900];
/// After each pass that finds nothing, the poller waits twice as long, up to
/// at least this (or the chosen interval if longer). Each pass lists the whole
/// of every synced folder on the phone, which would keep a phone with nothing
/// to sync busy all day.
pub(super) const POLL_SLOWEST: Duration = Duration::from_secs(10 * 60);

/// Normalises a stored or UI-supplied folder sync interval to one of
/// [`INTERVAL_CHOICES_SECS`], falling back to [`DEFAULT_INTERVAL_SECS`].
pub fn sane_interval_secs(secs: u32) -> u32 {
    if INTERVAL_CHOICES_SECS.contains(&secs) { secs } else { DEFAULT_INTERVAL_SECS }
}

/// The wait after a pass is at least this many times what listing took the
/// phones, so big or slow folders don't keep them busy at a short interval.
const LISTING_REST: u32 = 10;
/// The longest wait [`LISTING_REST`] asks for: a folder listed slowly while
/// the phone was away is looked at again soon once it's back.
pub(super) const LISTING_REST_MOST: Duration = Duration::from_secs(2 * 60);
/// The shortest interval while a synced phone's battery saver is on.
pub(super) const SAVER_FASTEST: Duration = Duration::from_secs(60);

/// The interval to keep where the user chose `chosen`, the last pass's
/// listings took `listing`, and a phone's battery saver is on or not.
pub(super) fn paced(chosen: Duration, listing: Duration, saver: bool) -> Duration {
    let rest = listing.saturating_mul(LISTING_REST).min(LISTING_REST_MOST);
    let saving = if saver { SAVER_FASTEST } else { Duration::ZERO };
    chosen.max(rest).max(saving)
}

/// [`paced`] for the settings and phones as they are now.
fn poll_base(listing: Duration) -> Duration {
    let secs = sane_interval_secs(settings::folder_sync_interval_secs());
    paced(Duration::from_secs(u64::from(secs)), listing, synced_phone_saves_battery())
}

/// Whether a connected phone with a rule that's on has its battery saver on.
/// One pass goes over every rule, so one such phone slows them all.
fn synced_phone_saves_battery() -> bool {
    let synced: HashSet<DeviceId> = settings::folder_sync_rules()
        .iter()
        .filter(|r| r.enabled)
        .filter_map(|r| r.phone_id.parse().ok())
        .collect();
    core_host::host().hub.read(|s| {
        s.devices.iter().any(|d| {
            synced.contains(&d.id)
                && matches!(d.link, LinkState::Online { .. })
                && d.battery.as_ref().is_some_and(|b| b.saver)
        })
    })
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
pub(super) fn poll_wait(base: Duration, quiet: u32) -> Duration {
    let slowest = POLL_SLOWEST.max(base);
    // 2^7 = 128 covers even 5 s -> 640 s > 600 s without overflowing u32.
    let factor = 1u32 << quiet.min(7);
    base.saturating_mul(factor).min(slowest)
}

/// How often the poller checks local PC folders while waiting `wait` between
/// phone passes, or `None` when the next pass is already at `base`.
pub(super) fn local_check_interval(base: Duration, wait: Duration) -> Option<Duration> {
    (wait > base).then_some(base)
}

/// Whether a pass found files to copy or remove (copies that failed included).
pub(super) fn found_work(report: &SyncReport) -> bool {
    report.copied + report.removed + report.failed > 0
}

/// A fingerprint of what's in the folder on this PC of every rule whose phone is there (names,
/// sizes and dates): a file changed here between passes shows in it without
/// asking the phone anything.
fn local_fingerprint() -> u64 {
    fingerprint_of(&rules_there())
}

/// The rules that are on and whose phone is connected. The others have nothing to sync with.
fn rules_there() -> Vec<FolderSyncRule> {
    let there: HashSet<DeviceId> = core_host::host().hub.read(|s| {
        s.devices.iter().filter(|d| matches!(d.link, LinkState::Online { .. })).map(|d| d.id).collect()
    });
    with_phone_there(settings::folder_sync_rules(), &there)
}

pub(super) fn with_phone_there(
    mut rules: Vec<FolderSyncRule>,
    there: &HashSet<DeviceId>,
) -> Vec<FolderSyncRule> {
    rules.retain(|r| r.enabled && r.phone_id.parse::<DeviceId>().is_ok_and(|phone| there.contains(&phone)));
    rules
}

pub(super) fn fingerprint_of(rules: &[FolderSyncRule]) -> u64 {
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

/// The fingerprint now, and how long to leave this PC's folders alone after
/// it: a big folder takes a while to go through here too.
async fn local_fingerprint_now() -> (u64, Duration) {
    let started = Instant::now();
    let fingerprint = tokio::task::spawn_blocking(local_fingerprint).await.unwrap_or_default();
    (fingerprint, started.elapsed().saturating_mul(LISTING_REST).min(LISTING_REST_MOST))
}

/// Whether `rule` syncs `path` (a folder that changed) on `device`'s storage.
pub(super) fn rule_covers(rule: &FolderSyncRule, device: &DeviceId, path: &str) -> bool {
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
///
/// The interval counts from the end of a pass, so passes never overlap. A
/// short one doesn't list the phone more often while nothing changes: the phone
/// watches the folders a pass listed and says when one changes
/// (`storage.changed`), and the interval is how soon the next pass may follow.
pub fn start_poller() {
    core_host::spawn(async {
        let Some(node) = core_host::wait_for_node().await else { return };
        let mut quiet: u32 = 0;
        loop {
            let wake = POLLER_WAKE.notified();
            if rules_there().is_empty() {
                // No pass now, but the rows still say which rules can't run.
                runnable_rules(&node).await;
                // Until the rules change, or a synced phone connects ([`on_event`]).
                wake.await;
                quiet = 0;
                continue;
            }
            RUN_NOW.store(false, Ordering::SeqCst);
            HURRY.store(false, Ordering::SeqCst);
            INTERVAL_CHANGED.store(false, Ordering::SeqCst);
            let report = sync_now(&node, false).await;
            quiet = if found_work(&report) { 0 } else { quiet.saturating_add(1) };
            let ran = tokio::time::Instant::now();
            let mut base = poll_base(report.listing);
            let mut wait = poll_wait(base, quiet);
            // While slower than the chosen interval, look at this PC's folders
            // on that cadence so a file changed here goes across promptly
            // without polling the phone.
            let (mut local, mut rest) = if local_check_interval(base, wait).is_some() {
                let (before, rest) = local_fingerprint_now().await;
                (Some(before), rest)
            } else {
                (None, Duration::ZERO)
            };
            loop {
                let left = (ran + wait).saturating_duration_since(tokio::time::Instant::now());
                if left.is_zero() {
                    break;
                }
                tokio::select! {
                    () = tokio::time::sleep(left.min(base.max(rest))) => {
                        if let Some(before) = local
                            && tokio::time::Instant::now() < ran + wait
                        {
                            let (now, next_rest) = local_fingerprint_now().await;
                            if now != before {
                                quiet = 0;
                                break;
                            }
                            rest = next_rest;
                        }
                    }
                    () = POLLER_WAKE.notified() => {
                        if RUN_NOW.swap(false, Ordering::SeqCst) {
                            quiet = 0;
                            break;
                        }
                        if INTERVAL_CHANGED.swap(false, Ordering::SeqCst) {
                            quiet = 0;
                            base = poll_base(report.listing);
                            wait = poll_wait(base, quiet);
                            local = None;
                        }
                        if HURRY.swap(false, Ordering::SeqCst) {
                            quiet = 0;
                            base = poll_base(report.listing);
                            wait = wait.min(base);
                            local = None;
                        }
                    }
                }
            }
        }
    });
}
