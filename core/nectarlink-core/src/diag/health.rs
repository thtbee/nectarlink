// SPDX-License-Identifier: MPL-2.0
//! How each feature has been doing on this device: per day, how often it
//! worked and how often it failed and why, as counts of fixed codes. A
//! report says "files failed 3 times today (no space)" from these, and a
//! check can spot a feature that keeps failing.
//!
//! Counting is one atomic add, from [`observe`] (which sees every event the
//! core sends) and [`count`]. Counts reach `health.json` only when
//! [`flush_if_due`] runs on something that happens anyway (a device
//! connecting or going), at most every [`FLUSH_EVERY`], and when the app
//! quits ([`flush`]). There's no timer. [`DAYS`] days are kept, about 10 KB.

use std::{
    collections::{BTreeMap, HashMap, VecDeque},
    fs,
    path::{Path, PathBuf},
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicU32, AtomicU64, Ordering},
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use nectarlink_protocol::DeviceId;
use serde::{Deserialize, Serialize};

use crate::{
    events::{ConnectionPath, LinkState, NodeEvent, PairingEvent, PairingFailure, PairingUnreached},
    transfer::{TransferFailure, TransferState},
};

/// How many days are kept.
pub const DAYS: usize = 14;
/// The least time between two writes of the file.
pub const FLUSH_EVERY: Duration = Duration::from_secs(5 * 60);
const FILE: &str = "health.json";

macro_rules! closed_enum {
    ($(#[$meta:meta])* $name:ident { $($variant:ident => $text:literal),+ $(,)? }) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub enum $name { $($variant),+ }

        impl $name {
            pub const ALL: &'static [$name] = &[$($name::$variant),+];

            pub fn as_str(self) -> &'static str {
                match self { $($name::$variant => $text),+ }
            }

            pub fn parse(text: &str) -> Option<$name> {
                match text { $($text => Some($name::$variant),)+ _ => None }
            }
        }
    };
}

closed_enum! {
    /// What was counted.
    Feature {
        Connect => "connect",
        Drop => "drop",
        Pairing => "pairing",
        Files => "files",
        Mirror => "mirror",
        AppWindow => "app_window",
        Webcam => "webcam",
        Mic => "mic",
        Clipboard => "clipboard",
        Crash => "crash",
        UncleanExit => "unclean_exit",
        BackgroundKill => "background_kill",
        // The phone's connection service couldn't enter the foreground,
        // the step Android turns into a crash when it's missed (#1184).
        Foreground => "foreground",
        // The Elevated helper brought NectarLink back after Android closed it (#1165).
        Watchdog => "watchdog",
        // The app updating itself: it worked, or why it didn't (`updater` in the desktop app).
        AppUpdate => "app_update",
    }
}

closed_enum! {
    /// How it went: worked (`ok`, or the way it connected), or why not.
    Code {
        Ok => "ok",
        Lan => "lan",
        Usb => "usb",
        Relay => "relay",
        Bluetooth => "bluetooth",
        UsbNetwork => "usbnet",
        Cancelled => "cancelled",
        Denied => "denied",
        Declined => "declined",
        Rejected => "rejected",
        Expired => "expired",
        Unreachable => "unreachable",
        NoSpace => "no_space",
        Interrupted => "interrupted",
        Integrity => "integrity",
        QueueFull => "queue_full",
        Other => "other",
        // Pairing: why the other device couldn't be reached (`PairingUnreached`).
        NoNetwork => "no_network",
        OtherNetwork => "other_network",
        ShutOut => "shut_out",
        NoAnswer => "no_answer",
        // A PC's run that ended without quitting: why, where it can be told (`crash::Ending`).
        Shutdown => "shutdown",
        Update => "update",
        Power => "power",
        // A connection that went without either device ending it ([`count_cut`]).
        Cut => "cut",
        // An update: no safe folder for it, not downloaded or not the right file, setup didn't
        // start, a file was in use, not unpacked, it failed its trial, the old version came back
        // by itself, or because the user wanted it.
        NoFolder => "no_folder",
        Download => "download",
        NotStarted => "not_started",
        InUse => "in_use",
        Unpack => "unpack",
        Trial => "trial",
        WentBack => "went_back",
        TakenBack => "taken_back",
    }
}

impl Code {
    /// Whether it says something went wrong.
    pub fn is_failure(self) -> bool {
        match self {
            Code::Ok
            | Code::Lan
            | Code::Usb
            | Code::UsbNetwork
            | Code::Relay
            | Code::Bluetooth
            | Code::Cancelled
            | Code::Shutdown
            | Code::Update
            | Code::Power
            | Code::TakenBack
            // Leaving the house does it too.
            | Code::Cut => false,
            Code::Denied
            | Code::Declined
            | Code::Rejected
            | Code::Expired
            | Code::Unreachable
            | Code::NoSpace
            | Code::Interrupted
            | Code::Integrity
            | Code::QueueFull
            | Code::Other
            | Code::NoNetwork
            | Code::OtherNetwork
            | Code::ShutOut
            | Code::NoAnswer
            | Code::NoFolder
            | Code::Download
            | Code::NotStarted
            | Code::InUse
            | Code::Unpack
            | Code::Trial
            | Code::WentBack => true,
        }
    }
}

const CELLS: usize = 15 * 33;
const _: () = assert!(Feature::ALL.len() * Code::ALL.len() == CELLS);

static COUNTS: [AtomicU32; CELLS] = [const { AtomicU32::new(0) }; CELLS];
static DIR: OnceLock<PathBuf> = OnceLock::new();
static LAST_FLUSH: AtomicU64 = AtomicU64::new(0);
/// Writes one at a time, and what's needed to count only real changes.
static STATE: Mutex<Seen> = Mutex::new(Seen { online: None, finished: VecDeque::new() });

struct Seen {
    online: Option<HashMap<DeviceId, bool>>,
    finished: VecDeque<String>,
}

/// Where the counts are kept: the diagnostics folder. Counts from before
/// this are kept too, at the next flush.
pub fn init(dir: &Path) {
    let _ = DIR.set(dir.to_owned());
}

/// Counts one `feature` that went `code`.
pub fn count(feature: Feature, code: Code) {
    COUNTS[feature as usize * Code::ALL.len() + code as usize].fetch_add(1, Ordering::Relaxed);
}

/// Counts what `event` says worked or failed.
pub fn observe(event: &NodeEvent) {
    match event {
        NodeEvent::LinkChanged { device, link } => {
            let online = matches!(link, LinkState::Online { .. });
            let was = {
                let mut seen = STATE.lock().unwrap_or_else(|e| e.into_inner());
                seen.online.get_or_insert_with(HashMap::new).insert(*device, online)
            };
            match link {
                LinkState::Online { path, .. } if was != Some(true) => {
                    count(Feature::Connect, path_code(*path))
                }
                LinkState::Offline { .. } if was == Some(true) => count(Feature::Drop, Code::Ok),
                _ => {}
            }
            flush_if_due();
        }
        NodeEvent::Pairing(PairingEvent::Paired(_)) => count(Feature::Pairing, Code::Ok),
        // Counted where it's found out, which knows more ([`count_unreached`]).
        NodeEvent::Pairing(PairingEvent::Failed(PairingFailure::Unreachable)) => {}
        NodeEvent::Pairing(PairingEvent::Failed(why)) => count(Feature::Pairing, pairing_code(why)),
        NodeEvent::Transfer(transfer) if transfer.state.is_finished() => {
            // A finished transfer may be sent more than once; count it once.
            {
                let mut seen = STATE.lock().unwrap_or_else(|e| e.into_inner());
                if seen.finished.contains(&transfer.id) {
                    return;
                }
                if seen.finished.len() >= 64 {
                    seen.finished.pop_front();
                }
                seen.finished.push_back(transfer.id.clone());
            }
            count(Feature::Files, transfer_code(&transfer.state));
        }
        NodeEvent::Mirroring { session, on: true, .. } => {
            count(if *session == 0 { Feature::Mirror } else { Feature::AppWindow }, Code::Ok);
        }
        NodeEvent::Webcam { on: true, .. } => count(Feature::Webcam, Code::Ok),
        NodeEvent::Mic { on: true, .. } => count(Feature::Mic, Code::Ok),
        NodeEvent::ClipboardReceived { .. } => count(Feature::Clipboard, Code::Ok),
        _ => {}
    }
}

/// Counts the connection to `device` as cut: it went without either side ending
/// it. Called before the device shows as offline, which then isn't counted as a
/// connection that was ended too.
pub(crate) fn count_cut(device: &DeviceId) {
    let was = {
        let mut seen = STATE.lock().unwrap_or_else(|e| e.into_inner());
        seen.online.get_or_insert_with(HashMap::new).insert(*device, false)
    };
    if was == Some(true) {
        count(Feature::Drop, Code::Cut);
    }
}

/// Counts a pairing that couldn't reach the other device: why, or `None` when
/// it was reached and then lost.
pub(crate) fn count_unreached(why: Option<PairingUnreached>) {
    count(Feature::Pairing, unreached_code(why));
}

fn unreached_code(why: Option<PairingUnreached>) -> Code {
    match why {
        Some(PairingUnreached::NoNetwork) => Code::NoNetwork,
        Some(PairingUnreached::OtherNetwork) => Code::OtherNetwork,
        Some(PairingUnreached::ShutOut) => Code::ShutOut,
        Some(PairingUnreached::NoAnswer) => Code::NoAnswer,
        None => Code::Unreachable,
    }
}

fn path_code(path: ConnectionPath) -> Code {
    match path {
        ConnectionPath::Lan => Code::Lan,
        ConnectionPath::Usb => Code::Usb,
        ConnectionPath::Relay => Code::Relay,
        ConnectionPath::Bluetooth => Code::Bluetooth,
        ConnectionPath::UsbNetwork => Code::UsbNetwork,
    }
}

fn pairing_code(why: &PairingFailure) -> Code {
    match why {
        PairingFailure::Rejected => Code::Rejected,
        PairingFailure::Declined | PairingFailure::Cancelled => Code::Declined,
        PairingFailure::Expired => Code::Expired,
        PairingFailure::Unreachable => Code::Unreachable,
        PairingFailure::NotPairing => Code::Denied,
        PairingFailure::TooOld | PairingFailure::Other(_) => Code::Other,
    }
}

fn transfer_code(state: &TransferState) -> Code {
    match state {
        TransferState::Done { .. } => Code::Ok,
        TransferState::Cancelled => Code::Cancelled,
        TransferState::Failed(why) => match why {
            TransferFailure::Denied => Code::Denied,
            TransferFailure::Unreachable => Code::Unreachable,
            TransferFailure::NoSpace => Code::NoSpace,
            TransferFailure::Interrupted => Code::Interrupted,
            TransferFailure::Integrity => Code::Integrity,
            TransferFailure::NoSpaceToWait => Code::NoSpace,
            TransferFailure::ShareAgain | TransferFailure::Other(_) => Code::Other,
        },
        _ => Code::Other,
    }
}

/// One day's counts: feature, then code, then how many.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Day {
    /// `2026-11-20` (UTC).
    pub day: String,
    pub counts: BTreeMap<String, BTreeMap<String, u32>>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct HealthFile {
    days: Vec<Day>,
}

/// Writes the counts so far, if the last write was [`FLUSH_EVERY`] ago.
pub fn flush_if_due() {
    let now = now_secs();
    let last = LAST_FLUSH.load(Ordering::Relaxed);
    if now.saturating_sub(last) >= FLUSH_EVERY.as_secs()
        && LAST_FLUSH.compare_exchange(last, now, Ordering::Relaxed, Ordering::Relaxed).is_ok()
    {
        flush();
    }
}

/// Writes the counts so far into today's row.
pub fn flush() {
    let Some(dir) = DIR.get() else { return };
    // One writer at a time, so no count is added twice or lost.
    let _guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let taken: Vec<u32> = COUNTS.iter().map(|c| c.swap(0, Ordering::Relaxed)).collect();
    if taken.iter().all(|&n| n == 0) {
        return;
    }
    let mut file = read(dir);
    add(&mut file, &today(), &taken);
    let _ = fs::create_dir_all(dir);
    if let Ok(json) = serde_json::to_vec(&file) {
        let tmp = dir.join("health.json.tmp");
        if fs::write(&tmp, json).is_ok() {
            let _ = fs::rename(tmp, dir.join(FILE));
        }
    }
}

fn add(file: &mut HealthFile, day: &str, taken: &[u32]) {
    if file.days.last().is_none_or(|d| d.day != day) {
        file.days.push(Day { day: day.to_owned(), counts: BTreeMap::new() });
    }
    let row = file.days.last_mut().expect("just added");
    for feature in Feature::ALL {
        for code in Code::ALL {
            let n = taken[*feature as usize * Code::ALL.len() + *code as usize];
            if n > 0 {
                let cell = row
                    .counts
                    .entry(feature.as_str().into())
                    .or_default()
                    .entry(code.as_str().into())
                    .or_default();
                *cell = cell.saturating_add(n);
            }
        }
    }
    let extra = file.days.len().saturating_sub(DAYS);
    file.days.drain(..extra);
}

fn read(dir: &Path) -> HealthFile {
    let mut file: HealthFile =
        fs::read(dir.join(FILE)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    // Only known names: a file edited by hand can't add others to a report.
    for day in &mut file.days {
        day.counts.retain(|feature, codes| {
            codes.retain(|code, _| Code::parse(code).is_some());
            Feature::parse(feature).is_some()
        });
    }
    file
}

/// The days kept in `dir`, oldest first, with what hasn't been written yet
/// added to today's.
pub fn days(dir: &Path) -> Vec<Day> {
    let mut file = read(dir);
    let pending: Vec<u32> = COUNTS.iter().map(|c| c.load(Ordering::Relaxed)).collect();
    if pending.iter().any(|&n| n > 0) {
        add(&mut file, &today(), &pending);
    }
    file.days
}

pub(super) fn today() -> String {
    let (y, m, d) = super::layer::civil_from_days((now_secs() / 86_400) as i64);
    format!("{y:04}-{m:02}-{d:02}")
}

fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cells(pairs: &[(Feature, Code, u32)]) -> Vec<u32> {
        let mut v = vec![0; CELLS];
        for (f, c, n) in pairs {
            v[*f as usize * Code::ALL.len() + *c as usize] = *n;
        }
        v
    }

    #[test]
    fn each_way_of_connecting_has_its_own_code() {
        assert_eq!(path_code(ConnectionPath::UsbNetwork).as_str(), "usbnet");
        assert_eq!(Code::parse("usbnet"), Some(Code::UsbNetwork));
        let paths = [
            ConnectionPath::Lan,
            ConnectionPath::Usb,
            ConnectionPath::UsbNetwork,
            ConnectionPath::Relay,
            ConnectionPath::Bluetooth,
        ];
        let codes: std::collections::HashSet<_> = paths.into_iter().map(path_code).collect();
        assert_eq!(codes.len(), paths.len());
    }

    #[test]
    fn counts_add_up_per_day_and_old_days_go() {
        let mut file = HealthFile::default();
        add(&mut file, "2026-11-01", &cells(&[(Feature::Files, Code::Ok, 2)]));
        add(
            &mut file,
            "2026-11-01",
            &cells(&[(Feature::Files, Code::Ok, 1), (Feature::Files, Code::NoSpace, 1)]),
        );
        assert_eq!(file.days.len(), 1);
        assert_eq!(file.days[0].counts["files"]["ok"], 3);
        assert_eq!(file.days[0].counts["files"]["no_space"], 1);
        for d in 2..=20 {
            add(&mut file, &format!("2026-11-{d:02}"), &cells(&[(Feature::Connect, Code::Lan, 1)]));
        }
        assert_eq!(file.days.len(), DAYS);
        assert_eq!(file.days[0].day, "2026-11-07");
    }

    #[test]
    fn names_round_trip_and_unknown_ones_are_dropped() {
        for f in Feature::ALL {
            assert_eq!(Feature::parse(f.as_str()), Some(*f));
        }
        for c in Code::ALL {
            assert_eq!(Code::parse(c.as_str()), Some(*c));
        }
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join(FILE),
            r#"{"days":[{"day":"2026-11-20","counts":{"files":{"ok":1,"Mum":5},"secret":{"ok":1}}}]}"#,
        )
        .unwrap();
        let file = read(dir.path());
        assert_eq!(file.days[0].counts.len(), 1);
        assert_eq!(file.days[0].counts["files"].len(), 1);
    }

    #[test]
    fn the_report_service_counts_every_name() {
        // It leaves out names it doesn't know, so a new one goes in its list too.
        let list = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/report-worker/src/usage.ts");
        let source = fs::read_to_string(list).unwrap();
        let names = |list: &str| {
            let start = source.find(&format!("export const {list} = [")).expect("the list is there");
            let end = source[start..].find("];").expect("the list ends");
            source[start..start + end].to_owned()
        };
        let (features, codes) = (names("FEATURES"), names("CODES"));
        for f in Feature::ALL {
            assert!(features.contains(&format!("\"{}\"", f.as_str())), "{f:?} isn't in FEATURES");
        }
        for c in Code::ALL {
            assert!(codes.contains(&format!("\"{}\"", c.as_str())), "{c:?} isn't in CODES");
        }
    }

    #[test]
    fn a_cut_connection_is_counted_once_and_only_while_it_was_there() {
        // Other tests of this crate count too: only this device's own state is looked at.
        let device = DeviceId([0xC7; 32]);
        let online = || STATE.lock().unwrap().online.as_ref().and_then(|o| o.get(&device).copied());
        let cuts =
            || COUNTS[Feature::Drop as usize * Code::ALL.len() + Code::Cut as usize].load(Ordering::Relaxed);
        STATE.lock().unwrap().online.get_or_insert_with(HashMap::new).insert(device, true);
        let before = cuts();
        count_cut(&device);
        assert!(cuts() > before);
        // The offline event that follows finds it gone already.
        assert_eq!(online(), Some(false));
        assert!(!Code::Cut.is_failure());
    }

    #[test]
    fn transfers_and_pairing_map_to_codes() {
        assert_eq!(transfer_code(&TransferState::Failed(TransferFailure::NoSpace)), Code::NoSpace);
        assert_eq!(transfer_code(&TransferState::Failed(TransferFailure::Other("x".into()))), Code::Other);
        assert_eq!(transfer_code(&TransferState::Cancelled), Code::Cancelled);
        assert_eq!(pairing_code(&PairingFailure::Expired), Code::Expired);
        let reasons = [
            None,
            Some(PairingUnreached::NoNetwork),
            Some(PairingUnreached::OtherNetwork),
            Some(PairingUnreached::ShutOut),
            Some(PairingUnreached::NoAnswer),
        ];
        let codes: Vec<&str> = reasons.into_iter().map(|why| unreached_code(why).as_str()).collect();
        assert_eq!(codes, ["unreachable", "no_network", "other_network", "shut_out", "no_answer"]);
        assert!(reasons.into_iter().all(|why| unreached_code(why).is_failure()));
    }
}
