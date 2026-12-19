// SPDX-License-Identifier: GPL-3.0-or-later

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
        });
        entry.tries = if entry.states == states { entry.tries.saturating_add(1) } else { 1 };
        entry.states = states;
        let wait = RETRY_FIRST.saturating_mul(1 << (entry.tries - 1).min(4)).min(RETRY_MOST);
        entry.retry_at = now + wait;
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
}

/// Carries out one copy. `listed` is the PC file's size and date when the pass looked.
/// `None`: the PC's file changed while it was compared, and nothing was done.
pub(super) async fn copy(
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
pub(super) async fn sync_rule_pass<FAllow, FProgress>(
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
pub(super) const POLL_SLOWEST: Duration = Duration::from_secs(10 * 60);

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
pub(super) fn poll_wait(base: Duration, quiet: u32) -> Duration {
    let slowest = POLL_SLOWEST.max(base);
    // 2^6 = 64 covers even 15 s -> 960 s > 600 s without overflowing u32.
    let factor = 1u32 << quiet.min(6);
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

/// A fingerprint of what's in every enabled rule's folder on this PC (names,
/// sizes and dates): a file changed here between passes shows in it without
/// asking the phone anything.
fn local_fingerprint() -> u64 {
    fingerprint_of(&settings::folder_sync_rules())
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

async fn local_fingerprint_now() -> u64 {
    tokio::task::spawn_blocking(local_fingerprint).await.unwrap_or_default()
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
