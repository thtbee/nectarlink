// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Which video encoders failed to start on this PC, so screen sharing
//! doesn't try them again on every start.
//!
//! For [`IN_RUN_BLOCK`], a hardware encoder that failed before its first
//! frame is skipped (keyed by its adapter's LUID, which lasts until a
//! reboot), in either mode once it failed in one: the CPU path doesn't try
//! again what the GPU path just saw fail. After that it gets another go, so
//! one moment with the GPU busy doesn't turn it off until the app restarts.
//!
//! Across runs, in `video-encoders.json`, only failures before the first
//! frame are kept, keyed by what the result depends on: the encoder, the
//! codec, the mode, the GPU (vendor, device and subsystem IDs) and its driver
//! version, and [`LOGIC_VERSION`]. An encoder is skipped only once it failed
//! in [`BLOCK_AFTER_RUNS`] separate runs (one bad moment, a busy GPU, doesn't
//! turn it off), is tried again after [`RETRY_AFTER_DAYS`] or a driver
//! update, and is forgotten once it works.
//!
//! A hardware encoder can also crash the app inside its own DLL (#1282: AMD's
//! `amdh264enc64.dll`), which no error code tells. While one is in use, a
//! note of it stays in [`IN_USE_FILE`]; the next start reads it, and when the
//! last run crashed in that encoder's DLL (or the vendor runtime it drives),
//! the encoder is skipped from then on in both modes, as if it had failed in
//! [`BLOCK_AFTER_RUNS`] runs, and the log says so. It's tried again after
//! [`RETRY_AFTER_DAYS`] or a driver update, like any other.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};

/// The file, in the app's data folder.
pub const FILE_NAME: &str = "video-encoders.json";
/// The hardware encoders in use right now, beside [`FILE_NAME`]; gone when none is.
pub const IN_USE_FILE: &str = "video-encoder-in-use.json";
/// What a crash in an encoder is remembered as (`stage`).
const CRASHED: &str = "crashed";
/// Bumped whenever the code driving encoders changes in a way that could
/// make one that failed work, so failures seen by older code don't count.
pub const LOGIC_VERSION: u32 = 1;
/// Separate runs an encoder must fail in before it's skipped.
pub const BLOCK_AFTER_RUNS: u32 = 2;
/// Days after its last failure that a skipped encoder is tried again.
pub const RETRY_AFTER_DAYS: u64 = 14;
/// How long an encoder that failed is skipped within a run.
pub const IN_RUN_BLOCK: Duration = Duration::from_secs(10 * 60);
const FILE_VERSION: u32 = 1;
const MAX_ENTRIES: usize = 32;

/// How frames reach the encoder.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Surface {
    /// GPU textures, with a D3D device manager.
    Gpu,
    /// Frames in memory.
    Cpu,
}

impl Surface {
    /// As logged (`format=`).
    pub fn as_str(self) -> &'static str {
        match self {
            Surface::Gpu => "gpu",
            Surface::Cpu => "cpu",
        }
    }
}

/// The GPU a hardware encoder runs on, as it stays across reboots.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Adapter {
    pub vendor: u32,
    pub device: u32,
    pub subsys: u32,
    /// The driver's version, its four numbers.
    pub driver: [u16; 4],
}

/// One hardware encoder in one mode on this PC.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EncoderKey {
    pub clsid: String,
    pub codec: String,
    pub surface: Surface,
    /// Which adapter this run (LUIDs change on every boot).
    pub luid: u64,
    /// None when it can't be read: then the failure counts for this run only.
    pub adapter: Option<Adapter>,
}

/// This run's key: the LUID instead of what lasts.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct RunKey {
    clsid: String,
    codec: String,
    surface: Surface,
    luid: u64,
}

impl EncoderKey {
    fn run_key(&self, surface: Surface) -> RunKey {
        RunKey { clsid: self.clsid.clone(), codec: self.codec.clone(), surface, luid: self.luid }
    }
}

/// Why an encoder is skipped, as logged (`reason=`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Skip {
    FailedThisRun,
    FailedBefore,
}

impl Skip {
    pub fn as_str(self) -> &'static str {
        match self {
            Skip::FailedThisRun => "failed_this_run",
            Skip::FailedBefore => "failed_before",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Entry {
    clsid: String,
    codec: String,
    surface: Surface,
    #[serde(flatten)]
    adapter: Adapter,
    logic: u32,
    /// The step that failed and its HRESULT, last time.
    stage: String,
    error: i32,
    /// Separate runs it failed in.
    runs: u32,
    /// The run it last failed in.
    run: u64,
    /// Days since 1970, UTC.
    first_day: u64,
    last_day: u64,
}

impl Entry {
    fn matches(&self, key: &EncoderKey) -> bool {
        self.clsid == key.clsid
            && self.codec == key.codec
            && self.surface == key.surface
            && key.adapter == Some(self.adapter)
            && self.logic == LOGIC_VERSION
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct File {
    version: u32,
    entries: Vec<Entry>,
}

/// A hardware encoder in use, as [`IN_USE_FILE`] keeps it: enough to skip it
/// after a crash, and the DLL it's in to tell whether the crash was its.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InUse {
    pub clsid: String,
    pub codec: String,
    pub adapter: Adapter,
    /// The DLL's file name (`amdh264enc64.dll`), from the encoder's registration.
    pub dll: Option<String>,
}

/// The memory: this run's failures and the file's.
#[derive(Debug)]
pub struct Memory {
    path: Option<PathBuf>,
    run: u64,
    /// This run's failures, and when.
    this_run: HashMap<RunKey, Instant>,
    entries: Vec<Entry>,
    /// The hardware encoders in use, by the token [`Memory::begin_use`] gave.
    in_use: Vec<(u64, InUse)>,
    next_token: u64,
}

impl Memory {
    /// Reads `path` (none: this run only). A file that can't be read or is
    /// from another version is ignored, and replaced on the next write.
    pub fn load(path: Option<PathBuf>, run: u64) -> Memory {
        let entries = path
            .as_deref()
            .and_then(|path| std::fs::read(path).ok())
            .and_then(|bytes| serde_json::from_slice::<File>(&bytes).ok())
            .filter(|file| file.version == FILE_VERSION)
            .map(|file| file.entries)
            .unwrap_or_default();
        Memory { path, run, this_run: HashMap::new(), entries, in_use: Vec::new(), next_token: 0 }
    }

    /// The encoder `key` stands for is about to be loaded and used, from its
    /// `dll`: noted in [`IN_USE_FILE`] until [`Memory::end_use`] with the
    /// token this returns. None for an encoder whose GPU can't be told
    /// across runs: nothing to remember it by.
    pub fn begin_use(&mut self, key: &EncoderKey, dll: Option<String>) -> Option<u64> {
        let adapter = key.adapter?;
        self.next_token += 1;
        let token = self.next_token;
        let used = InUse { clsid: key.clsid.clone(), codec: key.codec.clone(), adapter, dll };
        self.in_use.push((token, used));
        self.save_in_use();
        Some(token)
    }

    /// The encoder [`Memory::begin_use`] gave `token` for is shut down.
    pub fn end_use(&mut self, token: u64) {
        let before = self.in_use.len();
        self.in_use.retain(|(t, _)| *t != token);
        if self.in_use.len() != before {
            self.save_in_use();
        }
    }

    /// The last run crashed with exception `code` in `encoder`: skipped from
    /// now on, in both modes, until [`RETRY_AFTER_DAYS`] after `today` or a
    /// driver update.
    pub fn record_crash(&mut self, encoder: &InUse, code: i32, today: u64) {
        let run = self.run;
        for surface in [Surface::Gpu, Surface::Cpu] {
            let key = EncoderKey {
                clsid: encoder.clsid.clone(),
                codec: encoder.codec.clone(),
                surface,
                luid: 0,
                adapter: Some(encoder.adapter),
            };
            match self.entries.iter_mut().find(|entry| entry.matches(&key)) {
                Some(entry) => {
                    entry.runs = entry.runs.max(BLOCK_AFTER_RUNS);
                    entry.run = run;
                    entry.stage = CRASHED.to_owned();
                    entry.error = code;
                    entry.last_day = today;
                }
                None => self.entries.push(Entry {
                    clsid: key.clsid,
                    codec: key.codec,
                    surface,
                    adapter: encoder.adapter,
                    logic: LOGIC_VERSION,
                    stage: CRASHED.to_owned(),
                    error: code,
                    runs: BLOCK_AFTER_RUNS,
                    run,
                    first_day: today,
                    last_day: today,
                }),
            }
        }
        if self.entries.len() > MAX_ENTRIES {
            self.entries.sort_by_key(|entry| std::cmp::Reverse(entry.last_day));
            self.entries.truncate(MAX_ENTRIES);
        }
        self.save();
    }

    fn save_in_use(&self) {
        let Some(path) = self.path.as_deref().map(|path| path.with_file_name(IN_USE_FILE)) else {
            return;
        };
        let result = if self.in_use.is_empty() {
            match std::fs::remove_file(&path) {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
                _ => Ok(()),
            }
        } else {
            let used: Vec<&InUse> = self.in_use.iter().map(|(_, used)| used).collect();
            serde_json::to_vec(&used).map_err(std::io::Error::from).and_then(|bytes| {
                let tmp = path.with_extension(format!("json.{}.tmp", std::process::id()));
                std::fs::write(&tmp, bytes)?;
                std::fs::rename(&tmp, &path)
            })
        };
        if let Err(error) = result {
            tracing::debug!(%error, "can't note the video encoder in use");
        }
    }

    /// Whether to skip the encoder `key` stands for, on `today` at `now`.
    pub fn skip(&self, key: &EncoderKey, today: u64, now: Instant) -> Option<Skip> {
        let recent = |surface| {
            self.this_run
                .get(&key.run_key(surface))
                .is_some_and(|&at| now.saturating_duration_since(at) < IN_RUN_BLOCK)
        };
        // Failed in the GPU path: not tried from memory either. Failed from
        // memory: the GPU path may still work, as it's the one used first.
        let failed_this_run = recent(key.surface) || (key.surface == Surface::Cpu && recent(Surface::Gpu));
        if failed_this_run {
            return Some(Skip::FailedThisRun);
        }
        let blocked = self.entries.iter().any(|entry| {
            entry.matches(key)
                && entry.runs >= BLOCK_AFTER_RUNS
                // Noted while the clock was ahead: it would block until then.
                && entry.last_day <= today
                && today < entry.last_day.saturating_add(RETRY_AFTER_DAYS)
        });
        blocked.then_some(Skip::FailedBefore)
    }

    /// The encoder failed before its first frame, at `stage` with `error`,
    /// on `today` at `now`.
    pub fn record_failure(&mut self, key: &EncoderKey, stage: &str, error: i32, today: u64, now: Instant) {
        self.this_run.insert(key.run_key(key.surface), now);
        let Some(adapter) = key.adapter else {
            return;
        };
        let run = self.run;
        match self.entries.iter_mut().find(|entry| entry.matches(key)) {
            Some(entry) => {
                if entry.run != run {
                    entry.runs = entry.runs.saturating_add(1);
                    entry.run = run;
                }
                entry.stage = stage.to_owned();
                entry.error = error;
                entry.last_day = today;
            }
            None => self.entries.push(Entry {
                clsid: key.clsid.clone(),
                codec: key.codec.clone(),
                surface: key.surface,
                adapter,
                logic: LOGIC_VERSION,
                stage: stage.to_owned(),
                error,
                runs: 1,
                run,
                first_day: today,
                last_day: today,
            }),
        }
        if self.entries.len() > MAX_ENTRIES {
            self.entries.sort_by_key(|entry| std::cmp::Reverse(entry.last_day));
            self.entries.truncate(MAX_ENTRIES);
        }
        self.save();
    }

    /// The encoder works: forget it failed.
    pub fn record_success(&mut self, key: &EncoderKey) {
        self.this_run.remove(&key.run_key(key.surface));
        let Some(adapter) = key.adapter else {
            return;
        };
        let before = self.entries.len();
        // Entries from older code or drivers for it go too: they no longer match anything.
        self.entries.retain(|entry| {
            !(entry.clsid == key.clsid
                && entry.codec == key.codec
                && entry.surface == key.surface
                && entry.adapter.vendor == adapter.vendor
                && entry.adapter.device == adapter.device)
        });
        if self.entries.len() != before {
            self.save();
        }
    }

    /// How many runs `key` failed in, as the file has it.
    #[cfg(test)]
    pub fn failed_runs(&self, key: &EncoderKey) -> u32 {
        self.entries.iter().find(|entry| entry.matches(key)).map_or(0, |entry| entry.runs)
    }

    fn save(&self) {
        let Some(path) = self.path.as_deref() else {
            return;
        };
        let file = File { version: FILE_VERSION, entries: self.entries.clone() };
        if let Err(error) = write_atomically(path, &file) {
            tracing::debug!(%error, "can't save the video encoders that failed");
        }
    }
}

fn write_atomically(path: &Path, file: &File) -> std::io::Result<()> {
    // Its own name, so a second copy of the app writing at once can't mix in.
    let tmp = path.with_extension(format!("json.{}.tmp", std::process::id()));
    std::fs::write(&tmp, serde_json::to_vec_pretty(file)?)?;
    std::fs::rename(&tmp, path)
}

/// The hardware encoders the last run had in use when it ended, from
/// `data_dir`. The note goes either way, so it's never read twice.
pub fn take_in_use(data_dir: &Path) -> Vec<InUse> {
    let path = data_dir.join(IN_USE_FILE);
    let Ok(bytes) = std::fs::read(&path) else { return Vec::new() };
    let _ = std::fs::remove_file(&path);
    serde_json::from_slice(&bytes).unwrap_or_default()
}

/// Runtimes the vendors' encoder DLLs drive, by GPU vendor: a crash in one
/// while that vendor's encoder was in use is the encoder's too.
const VENDOR_RUNTIMES: [(u32, &str); 4] = [
    (0x1002, "amfrt64.dll"),
    (0x10DE, "nvencodeapi64.dll"),
    (0x8086, "libmfxhw64.dll"),
    // 11th generation processors and later, and Arc.
    (0x8086, "libmfx64-gen.dll"),
];

/// Whether a crash at `location` (`amdh264enc64.dll+0x1a2b`) with the stack
/// `frames` (`a.dll+0x10, b.dll+0x20`, innermost first) was in `encoder`: in
/// its DLL, at the top or anywhere down the stack, or in its vendor's
/// encoding runtime at the top.
pub fn crashed_in(encoder: &InUse, location: &str, frames: Option<&str>) -> bool {
    let module = |place: &str| place.trim().rsplit_once("+0x").map(|(module, _)| module.to_ascii_lowercase());
    let top = module(location);
    let dll = encoder.dll.as_deref().map(str::to_ascii_lowercase).filter(|dll| !dll.is_empty());
    if let Some(dll) = &dll {
        let in_stack =
            frames.is_some_and(|frames| frames.split(',').any(|f| module(f).as_ref() == Some(dll)));
        if top.as_ref() == Some(dll) || in_stack {
            return true;
        }
    }
    top.is_some_and(|top| {
        VENDOR_RUNTIMES.iter().any(|&(vendor, runtime)| vendor == encoder.adapter.vendor && top == runtime)
    })
}

/// The exception code in a native crash record's message (`exception
/// c0000005`, maybe with more after it), or 0.
pub fn exception_code(message: &str) -> i32 {
    message
        .strip_prefix("exception ")
        .and_then(|rest| rest.get(..8))
        .and_then(|hex| u32::from_str_radix(hex, 16).ok())
        .map_or(0, |code| code as i32)
}

/// The last run crashed (`location`, `frames`, exception `code`, as its crash
/// record has them) with `in_use` in use: each encoder it crashed in is
/// skipped from now on, and the log says which. Called once at startup with
/// the app's `data_dir`.
pub fn blame_crash(data_dir: &Path, in_use: &[InUse], location: &str, frames: Option<&str>, code: i32) {
    let blamed: Vec<&InUse> = in_use.iter().filter(|used| crashed_in(used, location, frames)).collect();
    if blamed.is_empty() {
        return;
    }
    let today = today();
    with_in(Some(data_dir), |memory| {
        for encoder in blamed {
            tracing::warn!(
                codec = encoder.codec,
                code = encoder.clsid,
                dll = encoder.dll.as_deref().unwrap_or("unknown"),
                vendor = encoder.adapter.vendor,
                gpu_device = encoder.adapter.device,
                "a video encoder crashed the last run; screen sharing skips it and uses another encoder or software"
            );
            memory.record_crash(encoder, code, today);
        }
    });
}

/// Days since 1970, UTC.
pub fn today() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_secs() / 86_400)
}

/// The app's memory, read once from the data folder (this run only when
/// there is none, as in tests).
pub fn with<R>(f: impl FnOnce(&mut Memory) -> R) -> R {
    with_in(None, f)
}

/// [`with`], reading the memory from `data_dir` if it isn't read yet: at
/// startup, before the app's data folder is known to [`with`].
fn with_in<R>(data_dir: Option<&Path>, f: impl FnOnce(&mut Memory) -> R) -> R {
    static MEMORY: Mutex<Option<Memory>> = Mutex::new(None);
    static RUN: OnceLock<u64> = OnceLock::new();
    let run = *RUN.get_or_init(|| {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_nanos() as u64);
        now ^ u64::from(std::process::id()).rotate_left(32)
    });
    let mut memory = MEMORY.lock().unwrap_or_else(|e| e.into_inner());
    let memory = memory.get_or_insert_with(|| {
        let dir = data_dir.or(crate::core_host::try_data_dir());
        Memory::load(dir.map(|dir| dir.join(FILE_NAME)), run)
    });
    f(memory)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: u64 = 20_000;

    /// A moment `minutes` into the run.
    fn at(minutes: u64) -> Instant {
        static START: OnceLock<Instant> = OnceLock::new();
        *START.get_or_init(Instant::now) + Duration::from_secs(minutes * 60)
    }

    fn key(surface: Surface) -> EncoderKey {
        EncoderKey {
            clsid: "966F107C-8EA2-425D-B822-E4A71BEF01D7".into(),
            codec: "h265".into(),
            surface,
            luid: 107_217,
            adapter: Some(Adapter {
                vendor: 0x8086,
                device: 0x591b,
                subsys: 0x1234_1043,
                driver: [31, 0, 101, 2125],
            }),
        }
    }

    #[test]
    fn a_failure_is_skipped_for_the_rest_of_the_run_in_both_modes() {
        let mut memory = Memory::load(None, 1);
        assert_eq!(memory.skip(&key(Surface::Gpu), DAY, at(0)), None);
        memory.record_failure(&key(Surface::Gpu), "output_wait", -2147023436, DAY, at(0));
        assert_eq!(memory.skip(&key(Surface::Gpu), DAY, at(0)), Some(Skip::FailedThisRun));
        assert_eq!(
            memory.skip(&key(Surface::Cpu), DAY, at(0)),
            Some(Skip::FailedThisRun),
            "not tried again from memory"
        );

        let mut cpu_first = Memory::load(None, 1);
        cpu_first.record_failure(&key(Surface::Cpu), "process_output", -2147418113, DAY, at(0));
        assert_eq!(cpu_first.skip(&key(Surface::Gpu), DAY, at(0)), None, "the GPU path may still work");

        let mut other_adapter = key(Surface::Gpu);
        other_adapter.luid = 99;
        assert_eq!(memory.skip(&other_adapter, DAY, at(0)), None);
        let mut other_codec = key(Surface::Gpu);
        other_codec.codec = "h264".into();
        assert_eq!(memory.skip(&other_codec, DAY, at(0)), None);
    }

    #[test]
    fn a_failure_this_run_is_skipped_for_ten_minutes() {
        let gpu = key(Surface::Gpu);
        let mut memory = Memory::load(None, 1);
        memory.record_failure(&gpu, "output_wait", 1, DAY, at(0));
        assert_eq!(memory.skip(&gpu, DAY, at(9)), Some(Skip::FailedThisRun));
        assert_eq!(memory.skip(&key(Surface::Cpu), DAY, at(9)), Some(Skip::FailedThisRun));
        assert_eq!(memory.skip(&gpu, DAY, at(10)), None, "tried again, as the GPU may have been busy");
        assert_eq!(memory.skip(&key(Surface::Cpu), DAY, at(10)), None);
    }

    #[test]
    fn it_takes_two_runs_to_be_skipped_in_the_next() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE_NAME);
        let gpu = key(Surface::Gpu);

        let mut first = Memory::load(Some(path.clone()), 1);
        first.record_failure(&gpu, "output_wait", 1, DAY, at(0));
        first.record_failure(&gpu, "output_wait", 1, DAY, at(0));
        assert_eq!(first.failed_runs(&gpu), 1, "the same run counts once");
        assert_eq!(
            Memory::load(Some(path.clone()), 2).skip(&gpu, DAY, at(0)),
            None,
            "one bad run isn't enough"
        );

        let mut second = Memory::load(Some(path.clone()), 2);
        second.record_failure(&gpu, "output_wait", 1, DAY + 1, at(0));
        let third = Memory::load(Some(path.clone()), 3);
        assert_eq!(third.failed_runs(&gpu), 2);
        assert_eq!(third.skip(&gpu, DAY + 2, at(0)), Some(Skip::FailedBefore));
        assert_eq!(third.skip(&key(Surface::Cpu), DAY + 2, at(0)), None, "another mode is its own entry");
    }

    #[test]
    fn a_skipped_encoder_is_tried_again_after_two_weeks_or_a_driver_update() {
        let gpu = key(Surface::Gpu);
        let mut memory = Memory::load(None, 1);
        memory.record_failure(&gpu, "output_wait", 1, DAY, at(0));
        memory.run = 2;
        memory.record_failure(&gpu, "output_wait", 1, DAY, at(0));
        memory.this_run.clear();
        assert_eq!(memory.skip(&gpu, DAY + RETRY_AFTER_DAYS - 1, at(0)), Some(Skip::FailedBefore));
        assert_eq!(memory.skip(&gpu, DAY + RETRY_AFTER_DAYS, at(0)), None, "tried again after 14 days");

        let mut updated = gpu.clone();
        updated.adapter.as_mut().unwrap().driver = [31, 0, 101, 5000];
        assert_eq!(memory.skip(&updated, DAY, at(0)), None, "a new driver is tried");
        // A new boot only changes the LUID.
        let mut rebooted = gpu.clone();
        rebooted.luid = 5;
        assert_eq!(memory.skip(&rebooted, DAY, at(0)), Some(Skip::FailedBefore));
    }

    #[test]
    fn failures_from_older_code_dont_count() {
        let gpu = key(Surface::Gpu);
        let mut memory = Memory::load(None, 1);
        memory.entries.push(Entry {
            clsid: gpu.clsid.clone(),
            codec: gpu.codec.clone(),
            surface: gpu.surface,
            adapter: gpu.adapter.unwrap(),
            logic: LOGIC_VERSION - 1,
            stage: "output_wait".into(),
            error: 1,
            runs: 5,
            run: 0,
            first_day: DAY,
            last_day: DAY,
        });
        assert_eq!(memory.skip(&gpu, DAY, at(0)), None);
    }

    #[test]
    fn failures_noted_with_the_clock_ahead_dont_count() {
        let gpu = key(Surface::Gpu);
        let mut memory = Memory::load(None, 1);
        memory.entries.push(Entry {
            clsid: gpu.clsid.clone(),
            codec: gpu.codec.clone(),
            surface: gpu.surface,
            adapter: gpu.adapter.unwrap(),
            logic: LOGIC_VERSION,
            stage: "output_wait".into(),
            error: 1,
            runs: 5,
            run: 0,
            first_day: DAY,
            last_day: DAY,
        });
        assert_eq!(memory.skip(&gpu, DAY, at(0)), Some(Skip::FailedBefore));
        assert_eq!(memory.skip(&gpu, DAY - 1000, at(0)), None);
    }

    #[test]
    fn a_success_forgets_the_failures() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE_NAME);
        let gpu = key(Surface::Gpu);
        let mut memory = Memory::load(Some(path.clone()), 1);
        memory.record_failure(&gpu, "output_wait", 1, DAY, at(0));
        memory.record_success(&gpu);
        assert_eq!(memory.skip(&gpu, DAY, at(0)), None);
        assert_eq!(Memory::load(Some(path), 2).failed_runs(&gpu), 0);
    }

    #[test]
    fn the_file_round_trips_and_unknown_versions_are_ignored() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE_NAME);
        let gpu = key(Surface::Gpu);
        Memory::load(Some(path.clone()), 1).record_failure(&gpu, "process_output", -2147418113, DAY, at(0));
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("\"surface\": \"gpu\""), "{text}");
        assert!(text.contains("\"vendor\": 32902"), "{text}");
        let files: Vec<_> = std::fs::read_dir(dir.path()).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(files, [FILE_NAME], "no temporary file left");
        let reread = Memory::load(Some(path.clone()), 2);
        assert_eq!(reread.entries, Memory::load(Some(path.clone()), 3).entries);
        assert_eq!(reread.entries[0].stage, "process_output");
        assert_eq!(reread.entries[0].error, -2147418113);

        std::fs::write(&path, text.replace("\"version\": 1", "\"version\": 99")).unwrap();
        assert!(Memory::load(Some(path.clone()), 4).entries.is_empty());
        std::fs::write(&path, "not json").unwrap();
        assert!(Memory::load(Some(path), 5).entries.is_empty());
    }

    #[test]
    fn an_unknown_gpu_is_remembered_for_this_run_only() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE_NAME);
        let mut unknown = key(Surface::Gpu);
        unknown.adapter = None;
        let mut memory = Memory::load(Some(path.clone()), 1);
        memory.record_failure(&unknown, "output_wait", 1, DAY, at(0));
        assert_eq!(memory.skip(&unknown, DAY, at(0)), Some(Skip::FailedThisRun));
        assert!(!path.exists());
        memory.record_success(&unknown);
        assert_eq!(memory.skip(&unknown, DAY, at(0)), None);
    }

    fn amd_encoder() -> InUse {
        InUse {
            clsid: "ADC9BC80-0F41-46C6-AB75-D693D793597D".into(),
            codec: "h264".into(),
            adapter: Adapter {
                vendor: 0x1002,
                device: 0x73df,
                subsys: 0x2406_1849,
                driver: [31, 0, 24033, 1003],
            },
            dll: Some("amdh264enc64.dll".into()),
        }
    }

    fn key_of(encoder: &InUse, surface: Surface) -> EncoderKey {
        EncoderKey {
            clsid: encoder.clsid.clone(),
            codec: encoder.codec.clone(),
            surface,
            luid: 7,
            adapter: Some(encoder.adapter),
        }
    }

    #[test]
    fn a_crash_in_the_encoders_dll_is_the_encoders() {
        let amd = amd_encoder();
        // #1282, as 0.1.6 reported it, and as a crash note has it.
        assert!(crashed_in(&amd, "amdh264enc64.dll+0x0", None));
        assert!(crashed_in(&amd, "AMDH264ENC64.DLL+0x1a2b", None));
        assert!(crashed_in(
            &amd,
            "ntdll.dll+0x9f1c",
            Some("ntdll.dll+0x9f1c, amdh264enc64.dll+0x4410, mfplat.dll+0x10")
        ));
        assert!(crashed_in(&amd, "amfrt64.dll+0x2c0", None), "AMD's runtime under it");
        let mut intel = amd_encoder();
        intel.adapter.vendor = 0x8086;
        intel.dll = Some("mfx_mft_h264ve_64.dll".into());
        assert!(crashed_in(&intel, "libmfxhw64.dll+0x10", None));
        assert!(crashed_in(&intel, "libmfx64-gen.dll+0x10", None), "Intel's newer runtime");
        assert!(!crashed_in(&amd, "libmfx64-gen.dll+0x10", None));
    }

    #[test]
    fn the_exception_code_is_read_from_the_record() {
        assert_eq!(exception_code("exception c0000005"), 0xC000_0005_u32 as i32);
        assert_eq!(exception_code("exception c0000005 (read null+0x10)"), 0xC000_0005_u32 as i32);
        assert_eq!(exception_code("exception <unknown>"), 0);
        assert_eq!(exception_code("panicked"), 0);
    }

    #[test]
    fn a_crash_elsewhere_is_not_the_encoders() {
        let amd = amd_encoder();
        assert!(!crashed_in(&amd, "Qt6Quick.dll+0x1a2b3c", Some("Qt6Quick.dll+0x1a2b3c, Qt6Gui.dll+0x10")));
        assert!(!crashed_in(&amd, "nvencodeapi64.dll+0x10", None), "another vendor's runtime");
        assert!(!crashed_in(&amd, "unknown", None));
        assert!(!crashed_in(&amd, "", None));
        let unknown_dll = InUse { dll: None, ..amd.clone() };
        assert!(!crashed_in(&unknown_dll, "amdh264enc64.dll+0x0", None), "nothing to tell it by");
        assert!(crashed_in(&unknown_dll, "amfrt64.dll+0x0", None));
    }

    #[test]
    fn a_crashed_encoder_is_skipped_at_once_in_both_modes_and_tried_again_later() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE_NAME);
        let amd = amd_encoder();
        Memory::load(Some(path.clone()), 1).record_crash(&amd, 0xC000_0005_u32 as i32, DAY);

        let next = Memory::load(Some(path.clone()), 2);
        assert_eq!(next.skip(&key_of(&amd, Surface::Gpu), DAY, at(0)), Some(Skip::FailedBefore));
        assert_eq!(next.skip(&key_of(&amd, Surface::Cpu), DAY, at(0)), Some(Skip::FailedBefore));
        assert_eq!(next.entries[0].stage, CRASHED);
        assert_eq!(next.entries[0].error, 0xC000_0005_u32 as i32);
        assert_eq!(next.skip(&key_of(&amd, Surface::Gpu), DAY + RETRY_AFTER_DAYS, at(0)), None);
        let mut updated = key_of(&amd, Surface::Gpu);
        updated.adapter.as_mut().unwrap().driver = [32, 0, 1, 1];
        assert_eq!(next.skip(&updated, DAY, at(0)), None, "a new driver is tried");
        let mut hevc = key_of(&amd, Surface::Gpu);
        hevc.codec = "h265".into();
        assert_eq!(next.skip(&hevc, DAY, at(0)), None, "its other codecs are their own");
    }

    #[test]
    fn a_crash_after_one_failed_run_blocks_rather_than_counting_once() {
        let amd = amd_encoder();
        let mut memory = Memory::load(None, 1);
        memory.record_failure(&key_of(&amd, Surface::Gpu), "output_wait", 1, DAY, at(0));
        memory.this_run.clear();
        memory.record_crash(&amd, 1, DAY);
        assert_eq!(memory.entries.len(), 2, "one per mode");
        assert_eq!(memory.skip(&key_of(&amd, Surface::Gpu), DAY, at(0)), Some(Skip::FailedBefore));
    }

    #[test]
    fn the_encoders_in_use_are_noted_until_they_end() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE_NAME);
        let amd = amd_encoder();
        let mut memory = Memory::load(Some(path), 1);
        let first = memory.begin_use(&key_of(&amd, Surface::Gpu), amd.dll.clone()).unwrap();
        let second = memory.begin_use(&key_of(&amd, Surface::Cpu), None).unwrap();
        assert_ne!(first, second);
        memory.end_use(first);
        // As if the app crashed now.
        let noted = std::fs::read(dir.path().join(IN_USE_FILE)).unwrap();
        assert_eq!(
            serde_json::from_slice::<Vec<InUse>>(&noted).unwrap(),
            [InUse { dll: None, ..amd.clone() }]
        );
        memory.end_use(second);
        assert!(!dir.path().join(IN_USE_FILE).exists(), "gone once none is in use");

        let mut unknown = key_of(&amd, Surface::Gpu);
        unknown.adapter = None;
        assert_eq!(memory.begin_use(&unknown, None), None, "nothing to remember it by");
    }

    #[test]
    fn the_note_is_taken_once() {
        let dir = tempfile::tempdir().unwrap();
        let amd = amd_encoder();
        let mut memory = Memory::load(Some(dir.path().join(FILE_NAME)), 1);
        memory.begin_use(&key_of(&amd, Surface::Gpu), amd.dll.clone()).unwrap();
        assert_eq!(take_in_use(dir.path()), [amd]);
        assert!(take_in_use(dir.path()).is_empty());
        std::fs::write(dir.path().join(IN_USE_FILE), "not json").unwrap();
        assert!(take_in_use(dir.path()).is_empty());
        assert!(!dir.path().join(IN_USE_FILE).exists());
    }

    #[test]
    fn the_file_keeps_the_latest_entries() {
        let mut memory = Memory::load(None, 1);
        for i in 0..(MAX_ENTRIES as u64 + 5) {
            let mut k = key(Surface::Gpu);
            k.clsid = format!("clsid-{i}");
            memory.record_failure(&k, "output_wait", 1, DAY + i, at(0));
        }
        assert_eq!(memory.entries.len(), MAX_ENTRIES);
        assert!(memory.entries.iter().all(|entry| entry.last_day >= DAY + 5));
    }
}
