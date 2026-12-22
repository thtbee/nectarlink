// SPDX-License-Identifier: MPL-2.0
//! Opt-in chaos and soak runs on the two-device harness (refactor step
//! `W5-CHAOS`). They build only with the `perf-tests` feature; the long chaos
//! and soak runs are `#[ignore]`, so a plain `cargo test` and PR CI never
//! compile or run them. The weekly workflow runs them in a release build, one
//! at a time:
//!
//! ```text
//! cargo test --release -p nectarlink-core --features perf-tests --test two_devices -- \
//!     --ignored --exact --nocapture --test-threads 1 chaos::<test name>
//! ```
//!
//! - `drops_on_a_seeded_schedule_lose_and_repeat_nothing`: a PC and a phone
//!   carry file transfers both ways, clipboard text, web links and a stream of
//!   notification replies while their connection is dropped 20 times on a
//!   seeded schedule. Every transfer arrives with a matching BLAKE3 hash, no
//!   request or link runs twice (queued links whose later send hits a drop are
//!   not retried: they stay in the send queue as failed and are counted; clips
//!   are at-least-once by design, so their repeats and clips a newer one
//!   replaced in the send queue are counted and printed), nothing else is left
//!   in a send queue or a staging folder, the runtime holds no more tasks than
//!   before, and the two end connected.
//!   The seed is printed first; `NECTARLINK_CHAOS_SEED=<n>` replays its
//!   schedule (the drop sides and the timings, not the threads' interleaving).
//! - `ten_thousand_mixed_events_arrive_once_and_memory_stays_flat`: 10,000
//!   clipboard texts, notifications, links and small transfers over 10
//!   minutes at a steady rate. Each arrives exactly once, and the live heap,
//!   resident memory and open files (the last two on Linux) stay within the
//!   bounds below.
//! - `a_link_whose_answer_is_lost_opens_once`: verifies that links open at
//!   most once when a link's answer is lost with its session.
//!
//! A failure prints the seed and a redacted state dump: counts, states and
//! the test's own item names only, never device IDs, addresses or keys.
//!
//! This module installs a global allocator that counts live heap bytes (two
//! relaxed atomic adds per call), for the soak's memory check. It is part of
//! the `two_devices` binary only when `perf-tests` is on.

use std::{
    alloc::{GlobalAlloc, Layout, System},
    collections::{BTreeMap, BTreeSet, HashMap},
    fmt::Write as _,
    future::Future,
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

use nectarlink_core::{DeviceId, DeviceKind, Error, LinkState, Node, NodeEvent, QueueItem, TransferState};
use tokio::{sync::broadcast::error::RecvError, task::JoinHandle};

use super::{
    TestDevice, WAIT, data, device, grant_notification_access, no_incoming_partials_left, note, outgoing,
    pair_qr, wait_for, wait_online, with_timeout,
};

// ---- Bounds ----

/// Connection drops in one chaos run (`NECTARLINK_CHAOS_DROPS` changes it).
const DROPS: u64 = 20;
/// How long the two get to settle once the drops end: both connected, every
/// send queue empty, every transfer in. Generous: the last drops can leave a
/// dial in its backoff and a 64 MiB transfer half done.
const SETTLE: Duration = Duration::from_secs(180);
/// Files the chaos run's transfer stream sends at most, besides the first
/// 64 MiB one (so a run takes at most ~300 MiB of temporary disk each side).
const CHAOS_FILES: u64 = 16;
/// Tasks the runtime may hold over its warm baseline once everything has
/// settled. A session that outlives its connection keeps at least its reader
/// and its keepalive tasks, so 20 leaked sessions are far past this.
const TASK_SLACK: usize = 8;

/// Soak size and length (`NECTARLINK_SOAK_EVENTS`, `NECTARLINK_SOAK_SECS`
/// change them for a quick local run).
const SOAK_EVENTS: u64 = 10_000;
const SOAK_SECS: u64 = 600;
/// The soak's default seed: a soak does the same work every run unless
/// `NECTARLINK_SOAK_SEED` says otherwise.
const SOAK_SEED: u64 = 0x5eed_50a4;
/// Live heap growth allowed from the settled warm-up point (event 1,000) to
/// the settled end (event 10,000): about 2.7 KiB per measured event. What may
/// grow legitimately is small and capped: SQLite's page cache (2 MiB per
/// connection), the capped clipboard and notification histories, the
/// harness's own records of every event (under 2 MiB), so a leak of a buffer
/// per event or per transfer shows well before this.
const HEAP_GROWTH_MAX: usize = 24 << 20;
/// Resident memory growth allowed over the same span (Linux only). Looser
/// than the heap bound: the allocator keeps freed pages, and this catches
/// what the heap count can't see (thread stacks, mapped files).
const RSS_GROWTH_MAX: u64 = 128 << 20;
/// Open file descriptors allowed over the warm-up count (Linux only): a
/// transfer that leaves a file open leaks one each time.
const FD_GROWTH_MAX: usize = 16;

// ---- Live heap counter ----

/// Counts the bytes held on the heap, by requested size.
struct LiveHeap;

#[global_allocator]
static HEAP: LiveHeap = LiveHeap;

static LIVE_BYTES: AtomicUsize = AtomicUsize::new(0);

fn live_heap() -> usize {
    LIVE_BYTES.load(Ordering::Relaxed)
}

// A global allocator can only be written as an unsafe impl; every call goes
// straight to the system allocator.
#[allow(unsafe_code)]
unsafe impl GlobalAlloc for LiveHeap {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: forwarded unchanged to the system allocator.
        let p = unsafe { System.alloc(layout) };
        if !p.is_null() {
            LIVE_BYTES.fetch_add(layout.size(), Ordering::Relaxed);
        }
        p
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        // SAFETY: forwarded unchanged to the system allocator.
        let p = unsafe { System.alloc_zeroed(layout) };
        if !p.is_null() {
            LIVE_BYTES.fetch_add(layout.size(), Ordering::Relaxed);
        }
        p
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: forwarded unchanged to the system allocator.
        unsafe { System.dealloc(ptr, layout) };
        LIVE_BYTES.fetch_sub(layout.size(), Ordering::Relaxed);
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        // SAFETY: forwarded unchanged to the system allocator.
        let p = unsafe { System.realloc(ptr, layout, new_size) };
        if !p.is_null() {
            // Add first, so the count never dips below what is really held.
            LIVE_BYTES.fetch_add(new_size, Ordering::Relaxed);
            LIVE_BYTES.fetch_sub(layout.size(), Ordering::Relaxed);
        }
        p
    }
}

/// Resident memory, from `/proc` (Linux only).
fn rss_bytes() -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let kb = status.lines().find_map(|l| l.strip_prefix("VmRSS:"))?.trim().strip_suffix("kB")?;
    Some(kb.trim().parse::<u64>().ok()? * 1024)
}

/// Open file descriptors, from `/proc` (Linux only).
fn open_fds() -> Option<usize> {
    std::fs::read_dir("/proc/self/fd").ok().map(Iterator::count)
}

fn alive_tasks() -> usize {
    tokio::runtime::Handle::current().metrics().num_alive_tasks()
}

/// One reading of the process, taken over a quiet window: the fewest tasks
/// and the smallest heap seen in it, so work just finishing doesn't count.
#[derive(Debug, Clone, Copy)]
struct Sample {
    heap: usize,
    tasks: usize,
    rss: Option<u64>,
    fds: Option<usize>,
}

async fn quiet_sample(over: Duration) -> Sample {
    let deadline = Instant::now() + over;
    let (mut heap, mut tasks) = (live_heap(), alive_tasks());
    while Instant::now() < deadline {
        // Sampling interval, not a wait for anything.
        tokio::time::sleep(Duration::from_millis(50)).await;
        heap = heap.min(live_heap());
        tasks = tasks.min(alive_tasks());
    }
    Sample { heap, tasks, rss: rss_bytes(), fds: open_fds() }
}

impl Sample {
    fn line(&self) -> String {
        let opt = |v: Option<u64>| v.map_or_else(|| "na".to_owned(), |v| v.to_string());
        format!(
            "heap_bytes={} tasks={} rss_bytes={} fds={}",
            self.heap,
            self.tasks,
            opt(self.rss),
            opt(self.fds.map(|f| f as u64))
        )
    }
}

// ---- Seeds ----

/// SplitMix64: tiny, and the same sequence on every platform and crate
/// version, so a printed seed always replays the same schedule.
#[derive(Debug, Clone)]
struct Rng(u64);

impl Rng {
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// A number in `lo..=hi` (the modulo bias doesn't matter here).
    fn range(&mut self, lo: u64, hi: u64) -> u64 {
        lo + self.next_u64() % (hi - lo + 1)
    }

    fn chance(&mut self, percent: u64) -> bool {
        self.next_u64() % 100 < percent
    }

    /// A generator of its own for one stream, so streams don't take turns
    /// on one sequence (which would make the schedule depend on timing).
    fn fork(&mut self) -> Rng {
        Rng(self.next_u64())
    }
}

/// A number from the environment, decimal or `0x` hex; `None` when unset.
fn number_from(var: &str) -> Option<u64> {
    let raw = std::env::var(var).ok()?;
    let s = raw.trim();
    let parsed = match s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        Some(hex) => u64::from_str_radix(hex, 16).ok(),
        None => s.parse().ok(),
    };
    Some(parsed.unwrap_or_else(|| panic!("{var}={raw:?} is not a number")))
}

/// A new seed for each run, so the weekly runs cover new schedules.
fn fresh_seed() -> u64 {
    let nanos =
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64);
    Rng(nanos ^ u64::from(std::process::id()).rotate_left(32)).next_u64()
}

// ---- Calls and what became of them ----

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Side {
    Pc,
    Phone,
}

impl Side {
    fn name(self) -> &'static str {
        match self {
            Side::Pc => "pc",
            Side::Phone => "phone",
        }
    }

    fn other(self) -> Side {
        match self {
            Side::Pc => Side::Phone,
            Side::Phone => Side::Pc,
        }
    }
}

/// How a call ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    Ok,
    /// Offline, timed out or a network error: it may or may not have run.
    Lost(&'static str),
    /// Any other error.
    Failed(&'static str),
    /// No answer within `WAIT`.
    Stuck,
}

impl Outcome {
    fn kind(self) -> &'static str {
        match self {
            Outcome::Ok => "ok",
            Outcome::Lost(kind) | Outcome::Failed(kind) => kind,
            Outcome::Stuck => "stuck",
        }
    }
}

/// An error's kind, without its message.
fn error_kind(e: &Error) -> &'static str {
    match e {
        Error::Offline => "offline",
        Error::Timeout => "timeout",
        Error::Network(_) => "network",
        Error::NotPaired => "not_paired",
        Error::Denied => "denied",
        Error::Unsupported => "unsupported",
        Error::NotFound => "not_found",
        Error::TooLarge => "too_large",
        Error::QueueFull(_) => "queue_full",
        Error::Protocol(_) => "protocol",
        Error::Storage(_) => "storage",
        Error::Io(_) => "io",
        _ => "other",
    }
}

fn outcome(ended: Result<nectarlink_core::Result<()>, tokio::time::error::Elapsed>) -> Outcome {
    match ended {
        Err(_) => Outcome::Stuck,
        Ok(Ok(())) => Outcome::Ok,
        Ok(Err(e @ (Error::Offline | Error::Timeout | Error::Network(_)))) => Outcome::Lost(error_kind(&e)),
        Ok(Err(e)) => Outcome::Failed(error_kind(&e)),
    }
}

/// Every call of one stream: the item it carried, and how it ended.
type Ledger = Arc<Mutex<Vec<(String, Outcome)>>>;

/// Runs `call` for items 0, 1, 2... with a seeded pause between calls,
/// until `stop`.
fn stream<F, Fut>(
    stop: Arc<AtomicBool>,
    mut rng: Rng,
    pause_ms: (u64, u64),
    ledger: Ledger,
    mut call: F,
) -> JoinHandle<()>
where
    F: FnMut(u64) -> (String, Fut) + Send + 'static,
    Fut: Future<Output = nectarlink_core::Result<()>> + Send + 'static,
{
    tokio::spawn(async move {
        let mut i = 0;
        while !stop.load(Ordering::SeqCst) {
            let (item, fut) = call(i);
            let ended = outcome(tokio::time::timeout(WAIT, fut).await);
            ledger.lock().unwrap().push((item, ended));
            i += 1;
            // Pacing between calls, not a wait for anything.
            tokio::time::sleep(Duration::from_millis(rng.range(pause_ms.0, pause_ms.1))).await;
        }
    })
}

/// How often each item shows up in what a platform recorded.
fn tally<'a>(seen: impl IntoIterator<Item = &'a String>) -> HashMap<String, usize> {
    let mut counts = HashMap::new();
    for item in seen {
        *counts.entry(item.clone()).or_insert(0) += 1;
    }
    counts
}

/// Counts of a ledger's outcomes by kind, for the summary.
fn outcome_counts(calls: &[(String, Outcome)]) -> String {
    let mut by_kind = BTreeMap::<&str, usize>::new();
    for (_, ended) in calls {
        *by_kind.entry(ended.kind()).or_insert(0) += 1;
    }
    let parts: Vec<String> = by_kind.iter().map(|(k, n)| format!("{k}:{n}")).collect();
    format!("{} [{}]", calls.len(), parts.join(","))
}

/// What a stream promises about repeats and items that never arrive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Delivery {
    /// Each call runs at most once: a repeat is a violation.
    AtMostOnce,
    /// At-most-once with offline queueing (`open_link`): a repeat is a
    /// violation, while a link queued offline whose later send hits a drop is
    /// not retried and may never arrive (counted instead of failed).
    QueuedAtMostOnce,
    /// At-least-once, and the send queue keeps only the newest waiting item
    /// of the kind (clipboard): one queued while offline is replaced by the
    /// next, so a call that succeeded may never arrive once a later one did.
    /// The newest that succeeded must still arrive.
    Newest,
}

/// Checks one stream against what the receiving platform recorded: nothing
/// ran twice, nothing that succeeded went missing, and nothing failed in a
/// way a dropped connection doesn't explain, as `delivery` defines them.
/// Returns `(repeats, missing)`: repeats counted when at-least-once, and
/// calls that returned `Ok` without arriving when allowed (`QueuedAtMostOnce`
/// for queued links dropped in flight, `Newest` for clips replaced before
/// going out).
fn check_stream(
    name: &str,
    calls: &[(String, Outcome)],
    recorded: &HashMap<String, usize>,
    delivery: Delivery,
    violations: &mut Vec<String>,
) -> (usize, usize) {
    // A queued call that a later one replaced never arrives; one after the
    // last call that arrived has nothing to have replaced it.
    let last_arrived = calls.iter().rposition(|(item, _)| recorded.contains_key(item));
    let (mut repeats, mut missing) = (0, 0);
    for (i, (item, ended)) in calls.iter().enumerate() {
        let times = recorded.get(item).copied().unwrap_or(0);
        if times > 1 {
            repeats += 1;
            if matches!(delivery, Delivery::AtMostOnce | Delivery::QueuedAtMostOnce) {
                violations.push(format!("{name}: {item} ran {times} times ({})", ended.kind()));
            }
        }
        let later_arrived = last_arrived.is_some_and(|last| i < last);
        match ended {
            Outcome::Ok if times == 0 && delivery == Delivery::QueuedAtMostOnce => missing += 1,
            Outcome::Ok if times == 0 && delivery == Delivery::Newest && later_arrived => missing += 1,
            Outcome::Ok if times == 0 => {
                violations.push(format!("{name}: {item} succeeded but never arrived"))
            }
            Outcome::Ok | Outcome::Lost(_) => {}
            Outcome::Failed(kind) => violations.push(format!("{name}: {item} failed: {kind}")),
            Outcome::Stuck => violations.push(format!("{name}: {item} got no answer within {WAIT:?}")),
        }
    }
    (repeats, missing)
}

// ---- Files ----

/// A file one side sent, and what it should hash to.
#[derive(Debug, Clone)]
struct SentFile {
    from: Side,
    name: String,
    len: u64,
    hash: blake3::Hash,
    /// The transfer's ID, or why `send_files` refused it.
    id: Result<String, &'static str>,
}

/// Writes `len` seeded bytes to `src` as `<prefix>-<n>.bin` and sends them.
#[allow(clippy::too_many_arguments)]
async fn send_file(
    pc: &Node,
    phone: &Node,
    from: Side,
    src: &Path,
    prefix: &str,
    n: u64,
    len: usize,
    seed: u64,
) -> SentFile {
    let name = format!("{prefix}-{n}.bin");
    let bytes = data(len, seed);
    let hash = blake3::hash(&bytes);
    let file = outgoing(src, &name, &bytes);
    drop(bytes);
    let (sender, to) = match from {
        Side::Pc => (pc, phone.device_id()),
        Side::Phone => (phone, pc.device_id()),
    };
    let id = match tokio::time::timeout(WAIT, sender.send_files(to, vec![file])).await {
        Ok(Ok(id)) => Ok(id),
        Ok(Err(e)) => Err(error_kind(&e)),
        Err(_) => Err("stuck"),
    };
    SentFile { from, name, len: len as u64, hash, id }
}

fn dev_of<'a>(side: Side, pc: &'a TestDevice, phone: &'a TestDevice) -> &'a TestDevice {
    match side {
        Side::Pc => pc,
        Side::Phone => phone,
    }
}

/// How much of `file` is on its receiver, under the name it was sent with.
fn arrived_len(file: &SentFile, pc: &TestDevice, phone: &TestDevice) -> Option<u64> {
    let receiver = dev_of(file.from.other(), pc, phone);
    std::fs::metadata(receiver.node.downloads_dir().join(&file.name)).ok().map(|m| m.len())
}

/// Checks every file that was sent: arrived once, whole, with its hash, and
/// the files `send_files` refused never arrived.
fn check_files(
    files: &[SentFile],
    prefix: &str,
    pc: &TestDevice,
    phone: &TestDevice,
    violations: &mut Vec<String>,
) {
    for file in files {
        let receiver = dev_of(file.from.other(), pc, phone);
        let path = receiver.node.downloads_dir().join(&file.name);
        let route =
            format!("{} {}->{} ({} bytes)", file.name, file.from.name(), file.from.other().name(), file.len);
        match (&file.id, std::fs::read(&path)) {
            (Ok(_), Ok(bytes)) if blake3::hash(&bytes) == file.hash => {}
            (Ok(_), Ok(bytes)) => violations.push(format!(
                "{route}: arrived with the wrong contents ({} bytes, BLAKE3 {} instead of {})",
                bytes.len(),
                blake3::hash(&bytes).to_hex(),
                file.hash.to_hex()
            )),
            (Ok(_), Err(_)) => violations.push(format!("{route}: never arrived")),
            (Err(kind), Ok(_)) => violations.push(format!("{route}: send_files said {kind}, but it arrived")),
            // Refused while the connection was down, and never sent.
            (Err("offline" | "timeout" | "network"), Err(_)) => {}
            (Err(kind), Err(_)) => violations.push(format!("{route}: send_files failed: {kind}")),
        }
    }
    // A transfer that ran twice lands a second copy under a free name.
    for (side, dev) in [(Side::Pc, pc), (Side::Phone, phone)] {
        let expected: BTreeSet<&str> =
            files.iter().filter(|f| f.from.other() == side).map(|f| f.name.as_str()).collect();
        let Ok(entries) = std::fs::read_dir(dev.node.downloads_dir()) else { continue };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with(&format!("{prefix}-")) && !expected.contains(name.as_str()) {
                violations
                    .push(format!("{}: an extra file {name} arrived (a transfer ran twice?)", side.name()));
            }
        }
    }
}

// ---- Watching events ----

/// What one node's events said: transfers that ended badly, notifications
/// that arrived, and whether the watcher fell behind.
#[derive(Debug, Default)]
struct Watched {
    /// Transfer ID -> how it ended, for those that failed or were cancelled.
    bad: BTreeMap<String, String>,
    /// Transfers that finished.
    done: usize,
    /// Titles of the notifications the peer posted, with how often each came.
    titles: HashMap<String, usize>,
    /// Events missed because the watcher fell behind.
    lagged: u64,
}

fn watch(node: &Node, peer: DeviceId) -> (Arc<Mutex<Watched>>, JoinHandle<()>) {
    let mut events = node.events();
    let seen = Arc::new(Mutex::new(Watched::default()));
    let task = tokio::spawn({
        let seen = seen.clone();
        async move {
            loop {
                match events.recv().await {
                    Ok(NodeEvent::Transfer(t)) => {
                        let mut seen = seen.lock().unwrap();
                        match &t.state {
                            TransferState::Done { .. } => seen.done += 1,
                            TransferState::Failed(why) => {
                                seen.bad.insert(t.id.clone(), format!("failed: {why:?}"));
                            }
                            TransferState::Cancelled => {
                                seen.bad.insert(t.id.clone(), "cancelled".to_owned());
                            }
                            _ => {}
                        }
                    }
                    Ok(NodeEvent::NotificationPosted { device, notification }) if device == peer => {
                        if let Some(title) = notification.title {
                            *seen.lock().unwrap().titles.entry(title).or_insert(0) += 1;
                        }
                    }
                    Ok(_) => {}
                    Err(RecvError::Lagged(missed)) => seen.lock().unwrap().lagged += missed,
                    Err(RecvError::Closed) => break,
                }
            }
        }
    });
    (seen, task)
}

// ---- State, for waits and the dump ----

fn link_name(dev: &TestDevice, peer: DeviceId) -> &'static str {
    match dev.node.paired_devices().ok().and_then(|all| all.into_iter().find(|d| d.id == peer)) {
        None => "unpaired",
        Some(d) => match d.link {
            LinkState::Online { .. } => "online",
            LinkState::Connecting => "connecting",
            LinkState::Offline { .. } => "offline",
        },
    }
}

fn queue_of(dev: &TestDevice, peer: DeviceId) -> Vec<QueueItem> {
    dev.node.send_queue(Some(peer)).unwrap_or_default()
}

/// A queued link that went out and got no answer: it isn't sent again (it may
/// have opened), so it stays in the send queue as failed for the user.
fn unanswered_link(item: &QueueItem) -> bool {
    use nectarlink_core::{QueueKind, QueueStatus};
    item.kind == QueueKind::Link
        && matches!(
            &item.status,
            QueueStatus::Failed { error } if error == "Sent, but the device didn't answer"
        )
}

/// The send queue without [`unanswered_link`] rows: what's still to go out.
fn pending_queue_of(dev: &TestDevice, peer: DeviceId) -> Vec<QueueItem> {
    queue_of(dev, peer).into_iter().filter(|item| !unanswered_link(item)).collect()
}

/// One side, redacted: link, session, dial state, send queue by kind and
/// state (no titles, which carry file names and link addresses).
fn describe(dev: &TestDevice, peer: DeviceId) -> String {
    let diag = dev.node.peer_diagnostics(&peer);
    let mut out = format!(
        "{}: link={} session={:?} reconnect_failures={} declined_by_peer={}",
        dev.name,
        link_name(dev, peer),
        dev.node.session_epoch(&peer),
        diag.dial_failures,
        diag.declined_by_peer,
    );
    let queue = queue_of(dev, peer);
    let _ = write!(out, " queue={}", queue.len());
    for item in queue.iter().take(20) {
        let _ = write!(
            out,
            "\n    {:?} {:?} attempts={} bytes={}/{} files={}/{}",
            item.kind,
            item.status,
            item.attempts,
            item.bytes_done,
            item.bytes_total,
            item.files_done,
            item.files_total
        );
    }
    out
}

/// Everything the chaos run watches.
struct Chaos {
    seed: u64,
    pc: TestDevice,
    phone: TestDevice,
    pc_id: DeviceId,
    phone_id: DeviceId,
    /// Each drop as it happened.
    schedule: Vec<String>,
    requests: Ledger,
    links: Ledger,
    clips: Ledger,
    files: Arc<Mutex<Vec<SentFile>>>,
    pc_seen: Arc<Mutex<Watched>>,
    phone_seen: Arc<Mutex<Watched>>,
    tasks_baseline: Option<usize>,
}

impl Chaos {
    fn sessions(&self) -> (Option<u64>, Option<u64>) {
        (self.pc.node.session_epoch(&self.phone_id), self.phone.node.session_epoch(&self.pc_id))
    }

    /// Both connected, nothing waiting in either send queue, and every file
    /// that went into a queue is whole on its receiver.
    fn settled(&self) -> bool {
        let (pc, phone) = self.sessions();
        pc.is_some()
            && phone.is_some()
            && pending_queue_of(&self.pc, self.phone_id).is_empty()
            && pending_queue_of(&self.phone, self.pc_id).is_empty()
            && self
                .files
                .lock()
                .unwrap()
                .iter()
                .filter(|f| f.id.is_ok())
                .all(|f| arrived_len(f, &self.pc, &self.phone) == Some(f.len))
    }

    fn dump(&self, violations: &[String]) -> String {
        let mut out = format!(
            "[CHAOS] seed={seed}\nreplay: NECTARLINK_CHAOS_SEED={seed} cargo test --release -p nectarlink-core \
             --features perf-tests --test two_devices -- --ignored --exact --nocapture --test-threads 1 \
             chaos::drops_on_a_seeded_schedule_lose_and_repeat_nothing\n",
            seed = self.seed
        );
        out.push_str("schedule:\n");
        for line in &self.schedule {
            let _ = writeln!(out, "  {line}");
        }
        let _ = writeln!(out, "{}", describe(&self.pc, self.phone_id));
        let _ = writeln!(out, "{}", describe(&self.phone, self.pc_id));
        let _ = writeln!(
            out,
            "requests={} links={} clips={}",
            outcome_counts(&self.requests.lock().unwrap()),
            outcome_counts(&self.links.lock().unwrap()),
            outcome_counts(&self.clips.lock().unwrap()),
        );
        out.push_str("files:\n");
        for file in self.files.lock().unwrap().iter() {
            let _ = writeln!(
                out,
                "  {} {}->{} len={} send={} arrived={:?}",
                file.name,
                file.from.name(),
                file.from.other().name(),
                file.len,
                file.id.as_ref().map_or_else(|kind| *kind, |_| "queued"),
                arrived_len(file, &self.pc, &self.phone),
            );
        }
        for (name, seen) in [("pc", &self.pc_seen), ("phone", &self.phone_seen)] {
            let seen = seen.lock().unwrap();
            let _ = writeln!(
                out,
                "{name} events: transfers_done={} transfers_bad={:?} lagged={}",
                seen.done,
                seen.bad.values().collect::<Vec<_>>(),
                seen.lagged
            );
        }
        let _ = writeln!(out, "tasks: baseline={:?} now={}", self.tasks_baseline, alive_tasks());
        out.push_str("violations:\n");
        for v in violations {
            let _ = writeln!(out, "  {v}");
        }
        out
    }

    fn fail(&self, what: &str) -> ! {
        panic!("{what}\n{}", self.dump(&[what.to_owned()]));
    }

    /// Drops the connection from `side` (its reconnect switch off, which
    /// closes the session at once), keeps it down for `off`, and waits for a
    /// new session on both sides.
    async fn drop_once(&mut self, n: u64, side: Side, off: Duration) {
        let before = self.sessions();
        let (who, peer) = match side {
            Side::Pc => (&self.pc, self.phone_id),
            Side::Phone => (&self.phone, self.pc_id),
        };
        who.node.set_reconnect(peer, false).unwrap();
        if !until(WAIT, || self.sessions() == (None, None)).await {
            self.fail(&format!("drop {n} from the {}: the session didn't end on both sides", side.name()));
        }
        // A real offline window: the streams keep calling into it.
        tokio::time::sleep(off).await;
        let (who, peer) = match side {
            Side::Pc => (&self.pc, self.phone_id),
            Side::Phone => (&self.phone, self.pc_id),
        };
        who.node.set_reconnect(peer, true).unwrap();
        // Reconnect dials at once (`Node::set_reconnect`), whatever backoff the
        // drops so far built up, so the new session is due well within `WAIT`.
        let back = || {
            let (pc, phone) = self.sessions();
            pc.is_some() && phone.is_some() && pc != before.0 && phone != before.1
        };
        if !until(WAIT, back).await {
            self.fail(&format!("drop {n} from the {}: no new session within {WAIT:?}", side.name()));
        }
        let after = self.sessions();
        self.schedule.push(format!(
            "drop {n}: from the {}, off {} ms; sessions pc {:?}->{:?}, phone {:?}->{:?}",
            side.name(),
            off.as_millis(),
            before.0,
            after.0,
            before.1,
            after.1
        ));
    }
}

/// The start of an ID, enough to tell transfers apart in a dump.
fn short(id: &str) -> String {
    id.chars().take(8).collect()
}

/// Polls `done` every 10 ms until it holds or `within` passes; says which.
async fn until(within: Duration, mut done: impl FnMut() -> bool) -> bool {
    let deadline = tokio::time::Instant::now() + within;
    loop {
        if done() {
            return true;
        }
        if tokio::time::Instant::now() >= deadline {
            return false;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

// ---- The chaos run ----

#[tokio::test(flavor = "multi_thread")]
#[ignore = "chaos run (minutes): needs --features perf-tests, see tests/two_devices/chaos.rs"]
async fn drops_on_a_seeded_schedule_lose_and_repeat_nothing() {
    let seed = number_from("NECTARLINK_CHAOS_SEED").unwrap_or_else(fresh_seed);
    let drops = number_from("NECTARLINK_CHAOS_DROPS").unwrap_or(DROPS);
    // First, so a failure anywhere below can be replayed.
    println!("[CHAOS] seed={seed} drops={drops} (replay with NECTARLINK_CHAOS_SEED={seed})");
    let mut rng = Rng(seed);
    let started = Instant::now();

    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    grant_notification_access(&phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let src = tempfile::tempdir().unwrap();
    let (pc_seen, pc_watch) = watch(&pc.node, phone_id);
    let (phone_seen, phone_watch) = watch(&phone.node, pc_id);

    // What the replies below answer.
    for key in ["warm", "chaos", "final"] {
        phone.node.notification_posted(note(key, "com.chat", "Sam", true)).await;
    }

    // Every path once before the baseline, through one drop, so the
    // baseline counts the tasks a node starts lazily (send queue, transfer
    // workers, a dial supervisor after a drop) as well.
    with_timeout(
        "a warm-up reply",
        pc.node.run_notification_action(phone_id, "warm".into(), "0".into(), Some("warm".into())),
    )
    .await
    .expect("the warm-up reply ran");
    with_timeout("a warm-up link", pc.node.open_link(phone_id, "https://example.com/warm".into()))
        .await
        .expect("the warm-up link opened");
    with_timeout("a warm-up clip", phone.node.send_clipboard(pc_id, "warm".into()))
        .await
        .expect("the warm-up clip arrived");
    let warm = vec![
        send_file(&pc.node, &phone.node, Side::Pc, src.path(), "warm", 0, 64 * 1024, 1).await,
        send_file(&pc.node, &phone.node, Side::Phone, src.path(), "warm", 1, 64 * 1024, 2).await,
    ];

    let mut chaos = Chaos {
        seed,
        pc,
        phone,
        pc_id,
        phone_id,
        schedule: Vec::new(),
        requests: Ledger::default(),
        links: Ledger::default(),
        clips: Ledger::default(),
        files: Arc::new(Mutex::new(warm)),
        pc_seen,
        phone_seen,
        tasks_baseline: None,
    };
    if !until(WAIT, || chaos.settled()).await {
        chaos.fail("the warm-up didn't settle");
    }
    chaos.drop_once(0, Side::Phone, Duration::from_millis(100)).await;
    if !until(WAIT, || chaos.settled()).await {
        chaos.fail("the warm-up drop didn't settle");
    }
    let baseline = quiet_sample(Duration::from_secs(2)).await;
    chaos.tasks_baseline = Some(baseline.tasks);
    println!("[CHAOS] baseline {}", baseline.line());

    // The streams: they run through every drop.
    let stop = Arc::new(AtomicBool::new(false));
    let first = send_file(
        &chaos.pc.node,
        &chaos.phone.node,
        Side::Pc,
        src.path(),
        "chaos",
        0,
        64 * 1024 * 1024,
        rng.next_u64(),
    )
    .await;
    chaos.files.lock().unwrap().push(first);
    let streams = vec![
        stream(stop.clone(), rng.fork(), (5, 40), chaos.requests.clone(), {
            let node = chaos.pc.node.clone();
            move |i| {
                let text = format!("chaos-reply-{i}");
                let node = node.clone();
                let reply = text.clone();
                (text, async move {
                    node.run_notification_action(phone_id, "chaos".into(), "0".into(), Some(reply)).await
                })
            }
        }),
        stream(stop.clone(), rng.fork(), (10, 60), chaos.links.clone(), {
            let node = chaos.pc.node.clone();
            move |i| {
                let url = format!("https://example.com/chaos/{i}");
                let node = node.clone();
                let sent = url.clone();
                (url, async move { node.open_link(phone_id, sent).await })
            }
        }),
        stream(stop.clone(), rng.fork(), (10, 60), chaos.clips.clone(), {
            let node = chaos.phone.node.clone();
            move |i| {
                let text = format!("chaos clip {i}");
                let node = node.clone();
                let sent = text.clone();
                (text, async move { node.send_clipboard(pc_id, sent).await })
            }
        }),
        tokio::spawn({
            let (stop, mut rng, files) = (stop.clone(), rng.fork(), chaos.files.clone());
            let (pc, phone) = (chaos.pc.node.clone(), chaos.phone.node.clone());
            let dir = src.path().to_path_buf();
            async move {
                let mut n = 1;
                while !stop.load(Ordering::SeqCst) && n <= CHAOS_FILES {
                    let from = if rng.chance(50) { Side::Pc } else { Side::Phone };
                    let len = rng.range(256 * 1024, 16 * 1024 * 1024) as usize;
                    let file = send_file(&pc, &phone, from, &dir, "chaos", n, len, rng.next_u64()).await;
                    files.lock().unwrap().push(file);
                    n += 1;
                    // Pacing between files, not a wait for anything.
                    tokio::time::sleep(Duration::from_millis(rng.range(200, 1200))).await;
                }
            }
        }),
    ];

    for n in 1..=drops {
        let side = if rng.chance(50) { Side::Pc } else { Side::Phone };
        let off = Duration::from_millis(rng.range(0, 600));
        let up = Duration::from_millis(rng.range(50, 1500));
        chaos.drop_once(n, side, off).await;
        // Traffic on the new session before the next drop.
        tokio::time::sleep(up).await;
    }

    stop.store(true, Ordering::SeqCst);
    for task in streams {
        // Each call has its own `WAIT`; a stream that outlasts two is stuck.
        match tokio::time::timeout(WAIT * 2, task).await {
            Ok(Ok(())) => {}
            Ok(Err(e)) => chaos.fail(&format!("a stream panicked: {e}")),
            Err(_) => chaos.fail("a stream didn't stop: one of its calls hangs"),
        }
    }

    let mut violations = Vec::new();
    if !until(SETTLE, || chaos.settled()).await {
        violations.push(format!("didn't settle within {SETTLE:?} after the last drop"));
    }
    for (dev, peer) in [(&chaos.pc, chaos.phone_id), (&chaos.phone, chaos.pc_id)] {
        for item in pending_queue_of(dev, peer) {
            violations
                .push(format!("{}: left in the send queue: {:?} {:?}", dev.name, item.kind, item.status));
        }
        if !no_incoming_partials_left(dev.dir.path()) {
            violations.push(format!("{}: partial files left in staging", dev.name));
        }
    }

    // Requests: the at-most-once promise (no repeat, no false success).
    let replies =
        tally(chaos.phone.platform.actions.lock().unwrap().iter().filter_map(|(_, _, r)| r.as_ref()));
    check_stream("request", &chaos.requests.lock().unwrap(), &replies, Delivery::AtMostOnce, &mut violations);
    // Links open at most once: a link that already went out before its answer
    // was lost is not queued or sent again. Any repeat is a violation; a link
    // queued while offline whose later send hits a drop may never arrive and
    // is counted instead.
    let opened = tally(chaos.phone.platform.links.lock().unwrap().iter());
    let (_, link_lost) = check_stream(
        "link",
        &chaos.links.lock().unwrap(),
        &opened,
        Delivery::QueuedAtMostOnce,
        &mut violations,
    );
    // The same text set twice in a row changes nothing; repeats are counted,
    // not failed. Only the newest clip waits in the send queue (a copy made
    // offline replaces the one before it), so clips sent during a drop may
    // never arrive: counted as replaced, as long as a later one arrived.
    let clipped = tally(chaos.pc.platform.clipboard.lock().unwrap().iter());
    let (clip_repeats, clip_replaced) =
        check_stream("clip", &chaos.clips.lock().unwrap(), &clipped, Delivery::Newest, &mut violations);

    check_files(&chaos.files.lock().unwrap(), "chaos", &chaos.pc, &chaos.phone, &mut violations);
    for (name, seen) in [("pc", &chaos.pc_seen), ("phone", &chaos.phone_seen)] {
        for (id, how) in &seen.lock().unwrap().bad {
            violations.push(format!("{name}: transfer {} ended {how}", short(id)));
        }
    }

    // No session outlived its connection.
    let limit = baseline.tasks + TASK_SLACK;
    if !until(Duration::from_secs(15), || alive_tasks() <= limit).await {
        violations.push(format!(
            "{} tasks alive after settling, baseline {} (+{TASK_SLACK} allowed): sessions or streams leaked",
            alive_tasks(),
            baseline.tasks
        ));
    }
    let end = quiet_sample(Duration::from_secs(1)).await;

    // Both ways still work end to end.
    let reply =
        chaos.pc.node.run_notification_action(phone_id, "final".into(), "0".into(), Some("final".into()));
    let reply = outcome(tokio::time::timeout(WAIT, reply).await);
    if reply != Outcome::Ok {
        violations.push(format!("a reply after the chaos: {}", reply.kind()));
    }
    let link = chaos.phone.node.open_link(pc_id, "https://example.com/final".into());
    let link = outcome(tokio::time::timeout(WAIT, link).await);
    if link != Outcome::Ok {
        violations.push(format!("a link after the chaos: {}", link.kind()));
    } else if !chaos.pc.platform.links.lock().unwrap().iter().any(|u| u == "https://example.com/final") {
        violations.push("the final link succeeded but never arrived".into());
    }

    let bytes: u64 = chaos.files.lock().unwrap().iter().map(|f| f.len).sum();
    println!(
        "[CHAOS] seed={seed} drops={drops} requests={} links={} link_lost={link_lost} clips={} clip_repeats={clip_repeats} clip_replaced={clip_replaced} files={} \
         file_bytes={bytes} tasks_baseline={} {} elapsed_s={}",
        outcome_counts(&chaos.requests.lock().unwrap()),
        outcome_counts(&chaos.links.lock().unwrap()),
        outcome_counts(&chaos.clips.lock().unwrap()),
        chaos.files.lock().unwrap().len(),
        baseline.tasks,
        end.line(),
        started.elapsed().as_secs()
    );
    if !violations.is_empty() {
        panic!("{} violation(s)\n{}", violations.len(), chaos.dump(&violations));
    }
    pc_watch.abort();
    phone_watch.abort();
}

// ---- The soak ----

#[tokio::test(flavor = "multi_thread")]
#[ignore = "soak run (10 minutes): needs --features perf-tests, see tests/two_devices/chaos.rs"]
async fn ten_thousand_mixed_events_arrive_once_and_memory_stays_flat() {
    let seed = number_from("NECTARLINK_SOAK_SEED").unwrap_or(SOAK_SEED);
    let events = number_from("NECTARLINK_SOAK_EVENTS").unwrap_or(SOAK_EVENTS).max(10);
    let secs = number_from("NECTARLINK_SOAK_SECS").unwrap_or(SOAK_SECS).max(1);
    let period = Duration::from_micros(secs * 1_000_000 / events);
    let warm_up = events / 10;
    println!("[SOAK] seed={seed} events={events} secs={secs} period_us={}", period.as_micros());
    let mut rng = Rng(seed);

    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    grant_notification_access(&phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let src = tempfile::tempdir().unwrap();
    let (pc_seen, pc_watch) = watch(&pc.node, phone_id);
    let (phone_seen, phone_watch) = watch(&phone.node, pc_id);

    // Sized up front, so the harness's own records don't grow the heap much.
    let n = usize::try_from(events).unwrap_or(usize::MAX);
    let mut clips: Vec<(Side, String, Outcome)> = Vec::with_capacity(n);
    let mut links: Vec<(Side, String, Outcome)> = Vec::with_capacity(n);
    let mut notes: Vec<String> = Vec::with_capacity(n);
    let mut files: Vec<SentFile> = Vec::with_capacity(n);

    let settled = |files: &[SentFile], notes: &[String]| {
        queue_of(&pc, phone_id).is_empty()
            && queue_of(&phone, pc_id).is_empty()
            && files.iter().filter(|f| f.id.is_ok()).all(|f| arrived_len(f, &pc, &phone) == Some(f.len))
            && pc_seen.lock().unwrap().titles.len() >= notes.len()
    };

    let mut tick = tokio::time::interval(period);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let started = Instant::now();
    let mut baseline = None;
    let (mut late, mut worst) = (0u64, Duration::ZERO);
    for i in 0..events {
        if i == warm_up {
            // The baseline: settled, so nothing is in flight.
            if !until(SETTLE, || settled(&files, &notes)).await {
                panic!("[SOAK] seed={seed}: the warm-up didn't settle\n{}", describe(&pc, phone_id));
            }
            let sample = quiet_sample(Duration::from_secs(2)).await;
            println!("[PERF] bench=soak point=baseline event={i} {}", sample.line());
            baseline = Some(sample);
        } else if i > warm_up && i % warm_up == 0 {
            // Mid-run readings, in flight: for the trend only.
            println!(
                "[PERF] bench=soak point=running event={i} heap_bytes={} tasks={} elapsed_s={}",
                live_heap(),
                alive_tasks(),
                started.elapsed().as_secs()
            );
        }
        tick.tick().await;
        let began = Instant::now();
        let from = if rng.chance(50) { Side::Pc } else { Side::Phone };
        let (sender, to) = match from {
            Side::Pc => (&pc.node, phone_id),
            Side::Phone => (&phone.node, pc_id),
        };
        match rng.range(0, 99) {
            0..=29 => {
                let text = format!("soak clip {i}");
                let ended =
                    outcome(tokio::time::timeout(WAIT, sender.send_clipboard(to, text.clone())).await);
                clips.push((from, text, ended));
            }
            30..=59 => {
                // 32 keys over and over: the PC keeps the phone's current
                // notifications, and a phone shows a bounded number at once.
                let title = format!("soak {i}");
                phone
                    .node
                    .notification_posted(note(&format!("soak-{}", i % 32), "com.soak", &title, false))
                    .await;
                notes.push(title);
            }
            60..=84 => {
                let url = format!("https://example.com/soak/{i}");
                let ended = outcome(tokio::time::timeout(WAIT, sender.open_link(to, url.clone())).await);
                links.push((from, url, ended));
            }
            _ => {
                let len = rng.range(1024, 32 * 1024) as usize;
                files.push(
                    send_file(&pc.node, &phone.node, from, src.path(), "soak", i, len, rng.next_u64()).await,
                );
            }
        }
        let took = began.elapsed();
        worst = worst.max(took);
        if took > period {
            late += 1;
        }
    }
    let ran_for = started.elapsed();

    let mut violations = Vec::new();
    if !until(SETTLE, || settled(&files, &notes)).await {
        violations.push(format!("didn't settle within {SETTLE:?} after the last event"));
    }
    let end = quiet_sample(Duration::from_secs(2)).await;
    let baseline = baseline.expect("the warm-up point comes before the end");
    println!("[PERF] bench=soak point=end event={events} {}", end.line());

    // Every event, exactly once.
    for side in [Side::Pc, Side::Phone] {
        let receiver = dev_of(side.other(), &pc, &phone);
        let ours = |calls: &[(Side, String, Outcome)]| -> Vec<(String, Outcome)> {
            calls
                .iter()
                .filter(|(from, _, _)| *from == side)
                .map(|(_, item, ended)| (item.clone(), *ended))
                .collect()
        };
        let clipped = tally(receiver.platform.clipboard.lock().unwrap().iter());
        let opened = tally(receiver.platform.links.lock().unwrap().iter());
        let clip_calls = ours(clips.as_slice());
        let link_calls = ours(links.as_slice());
        check_stream("clip", &clip_calls, &clipped, Delivery::AtMostOnce, &mut violations);
        check_stream("link", &link_calls, &opened, Delivery::AtMostOnce, &mut violations);
        // Nothing dropped the connection: every call should have succeeded.
        for (item, ended) in clip_calls.iter().chain(&link_calls) {
            if let Outcome::Lost(kind) = ended {
                violations.push(format!("{item}: {kind} on a link that never dropped"));
            }
        }
    }
    {
        let seen = pc_seen.lock().unwrap();
        for title in &notes {
            match seen.titles.get(title).copied().unwrap_or(0) {
                1 => {}
                0 if seen.lagged > 0 => {
                    violations.push(format!(
                        "notification {title:?} not seen (the PC watcher missed {} events)",
                        seen.lagged
                    ));
                }
                times => violations.push(format!("notification {title:?} arrived {times} times")),
            }
        }
    }
    check_files(&files, "soak", &pc, &phone, &mut violations);
    for (name, seen) in [("pc", &pc_seen), ("phone", &phone_seen)] {
        for (id, how) in &seen.lock().unwrap().bad {
            violations.push(format!("{name}: transfer {} ended {how}", short(id)));
        }
    }
    for (dev, peer) in [(&pc, phone_id), (&phone, pc_id)] {
        if !no_incoming_partials_left(dev.dir.path()) {
            violations.push(format!("{}: partial files left in staging", dev.name));
        }
        for item in queue_of(dev, peer) {
            violations
                .push(format!("{}: left in the send queue: {:?} {:?}", dev.name, item.kind, item.status));
        }
    }

    // Memory stays flat.
    let heap_growth = end.heap.saturating_sub(baseline.heap);
    if heap_growth > HEAP_GROWTH_MAX {
        violations.push(format!(
            "live heap grew {heap_growth} bytes from event {warm_up} to the end (bound {HEAP_GROWTH_MAX})"
        ));
    }
    let rss_growth = end.rss.zip(baseline.rss).map(|(end, base)| end.saturating_sub(base));
    if let Some(grew) = rss_growth.filter(|grew| *grew > RSS_GROWTH_MAX) {
        violations.push(format!("resident memory grew {grew} bytes (bound {RSS_GROWTH_MAX})"));
    }
    if let Some((end_fds, base_fds)) = end.fds.zip(baseline.fds)
        && end_fds > base_fds + FD_GROWTH_MAX
    {
        violations.push(format!("open files went from {base_fds} to {end_fds} (bound +{FD_GROWTH_MAX})"));
    }
    if end.tasks > baseline.tasks + TASK_SLACK {
        violations.push(format!(
            "{} tasks alive at the end, {} at the warm-up point (+{TASK_SLACK} allowed)",
            end.tasks, baseline.tasks
        ));
    }

    let ok = |calls: &[(Side, String, Outcome)]| calls.iter().filter(|(_, _, e)| *e == Outcome::Ok).count();
    println!(
        "[PERF] bench=soak events={events} secs={secs} ran_s={} late={late} worst_event_ms={} clips={}/{} \
         notes={} links={}/{} files={} heap_growth_bytes={heap_growth} rss_growth_bytes={} heap_bound={HEAP_GROWTH_MAX}",
        ran_for.as_secs(),
        worst.as_millis(),
        ok(clips.as_slice()),
        clips.len(),
        notes.len(),
        ok(links.as_slice()),
        links.len(),
        files.len(),
        rss_growth.map_or_else(|| "na".to_owned(), |g| g.to_string()),
    );
    if !violations.is_empty() {
        let mut dump = format!("[SOAK] seed={seed} events={events} secs={secs}\n");
        let _ = writeln!(dump, "{}", describe(&pc, phone_id));
        let _ = writeln!(dump, "{}", describe(&phone, pc_id));
        let _ = writeln!(dump, "baseline {}\nend {}", baseline.line(), end.line());
        for v in violations.iter().take(50) {
            let _ = writeln!(dump, "  {v}");
        }
        if violations.len() > 50 {
            let _ = writeln!(dump, "  ... and {} more", violations.len() - 50);
        }
        panic!("{} violation(s)\n{dump}", violations.len());
    }
    pc_watch.abort();
    phone_watch.abort();
}

// ---- Links open at most once ----

/// A link the phone opened, whose answer is lost with its session, fails with
/// `Offline` instead of entering the send queue, so it never opens a second
/// time on the session that comes next (the same at-most-once rule
/// `Node::request` keeps, see
/// `a_request_the_peer_ran_fails_and_is_not_sent_again_when_its_answer_is_lost`).
#[tokio::test(flavor = "multi_thread")]
async fn a_link_whose_answer_is_lost_opens_once() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let url = "https://example.com/once".to_owned();

    let mut hold = pc.node.hold_at("reply:ok");
    let open = tokio::spawn({
        let (node, url) = (pc.node.clone(), url.clone());
        async move { node.open_link(phone_id, url).await }
    });
    with_timeout("the phone's answer", hold.reached()).await;
    assert_eq!(
        *phone.platform.links.lock().unwrap(),
        std::slice::from_ref(&url),
        "the phone opened it before it answered"
    );

    // The session ends with the answer still on its way.
    phone.node.set_reconnect(pc_id, false).unwrap();
    let result = with_timeout("the link", open).await.unwrap();
    assert!(matches!(result, Err(Error::Offline)), "no false success: {result:?}");
    assert!(
        queue_of(&pc, phone_id).is_empty(),
        "a link that already went out is not queued: {}",
        describe(&pc, phone_id)
    );
    drop(hold);
    wait_for(&mut pc, "the phone offline", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } } if *device == phone_id => Some(()),
        _ => None,
    })
    .await;

    phone.node.set_reconnect(pc_id, true).unwrap();
    wait_online(&mut pc, phone_id).await;
    // Whatever the queue holds goes out once the session is up.
    if !until(WAIT, || queue_of(&pc, phone_id).is_empty()).await {
        panic!("the send queue didn't drain: {}", describe(&pc, phone_id));
    }
    with_timeout("a link on the new session", pc.node.open_link(phone_id, "https://example.com/next".into()))
        .await
        .expect("opened");
    let opened = phone.platform.links.lock().unwrap().clone();
    assert_eq!(
        opened.iter().filter(|u| **u == url).count(),
        1,
        "the link opened again on the new session (open_link said {:?}); opened: {opened:?}",
        result.as_ref().map_err(error_kind)
    );
}
