// SPDX-License-Identifier: MPL-2.0

use serde::{Deserialize, Serialize};

// ---- Problem reports (docs/protocol/diag.md) ----

pub mod diag {
    /// Offered by devices that answer `diag.ask`.
    pub const REPORT: &str = "diag.report";
    /// Most log text in one `diag.log`.
    pub const MAX_LOG_BYTES: usize = 24 * 1024;
    /// Most log lines in one `diag.log`.
    pub const MAX_LOG_LINES: usize = 400;
    /// Most checks, facts or hardware lines in a part.
    pub const MAX_ITEMS: usize = 32;
    /// Most days of feature health in a part.
    pub const MAX_DAYS: usize = 14;
    /// Most crashes in a part.
    pub const MAX_CRASHES: usize = 5;
    /// Longest single text value in a part.
    pub const MAX_TEXT: usize = 200;
    /// Offered by devices that answer link test streams (`sink` and
    /// `source`, docs/protocol/diag.md §4).
    pub const LINK_TEST: &str = "diag.link";
    /// Stream service of the link test.
    pub const SERVICE: &str = "diag";
    /// The opener sends, the receiver reads and drops what arrives, then
    /// says how much did (`diag.link.done`).
    pub const OP_SINK: &str = "sink";
    /// The receiver sends, the opener reads and drops it.
    pub const OP_SOURCE: &str = "source";
    pub const VERSION: u32 = 1;
    /// Longest a link test stream sends for.
    pub const LINK_TEST_MAX_MS: u32 = 5_000;
    /// Most bytes a link test stream carries, so a fast link is only
    /// filled for a moment.
    pub const LINK_TEST_MAX_BYTES: u64 = 128 * 1024 * 1024;
    /// Stream reset code: a side stopped reading a link test stream (its time
    /// was up, or the sender went past the byte cap).
    pub const LINK_TEST_STOPPED: u32 = 15;
}

/// Body of `diag.link.ask`, the first frame after a link test stream's
/// header: how long the sending side sends for, in milliseconds (at most
/// [`diag::LINK_TEST_MAX_MS`]). The receiver answers `ok` before any data
/// flows, or an error (`BUSY` while a test with that device runs).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkTestAsk {
    pub ms: u32,
}

impl LinkTestAsk {
    pub fn is_valid(&self) -> bool {
        self.ms > 0 && self.ms <= diag::LINK_TEST_MAX_MS
    }
}

/// Body of `diag.link.done`, the last frame of a `sink` stream: how many
/// bytes arrived.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkTestDone {
    pub bytes: u64,
}

/// Body of `diag.ask`: a paired device is making a problem report and asks
/// for this device's part. `log` asks for the recent activity log too,
/// which its user has to agree to on this device.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiagAsk {
    #[serde(default)]
    pub log: bool,
    #[serde(default)]
    pub just_now: bool,
    /// Echoed as `diag.log`'s `ask`, so a log nobody asked for is dropped.
    #[serde(default)]
    pub nonce: u64,
}

/// What a device says about itself in a report: versions and hardware,
/// never names.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiagFacts {
    #[serde(default)]
    pub app_version: String,
    #[serde(default)]
    pub channel: String,
    #[serde(default)]
    pub install: String,
    #[serde(default)]
    pub os: String,
    #[serde(default)]
    pub arch: String,
    #[serde(default)]
    pub hardware: Vec<String>,
    /// `[name, value]`, from fixed lists.
    #[serde(default)]
    pub extra: Vec<(String, String)>,
}

/// One day of feature health: feature, then outcome code and count.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiagDay {
    pub day: String,
    pub counts: Vec<(String, Vec<(String, u32)>)>,
}

/// One crash: where in NectarLink's code, what kind, never values.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiagCrash {
    pub sig: String,
    pub kind: String,
    pub location: String,
    pub message: String,
    pub version: String,
    pub at: u64,
    /// `location` with line numbers (0.1.7 phones).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frames: Option<String>,
    /// The root cause's top frames in any code, with line numbers (0.1.7 phones).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cause: Option<String>,
    /// The version code (0.1.7 phones).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub build: Option<u64>,
    /// How the phone's memory looked when it ran out: sizes in MB and
    /// counts, never contents (0.1.7 phones).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory: Option<String>,
}

/// What became of the log a `diag.ask` asked for.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiagLogState {
    /// Not asked for.
    #[default]
    NotAsked,
    /// The user is being asked; `diag.log` follows with the answer.
    Asking,
    /// Asked too recently; not asked again.
    Busy,
    /// A state from a newer device.
    #[serde(other)]
    Unknown,
}

/// Answer to `diag.ask`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiagPart {
    pub facts: DiagFacts,
    /// `[check, outcome]`.
    #[serde(default)]
    pub checks: Vec<(String, String)>,
    #[serde(default)]
    pub health: Vec<DiagDay>,
    #[serde(default)]
    pub crashes: Vec<DiagCrash>,
    #[serde(default)]
    pub log: DiagLogState,
}

impl DiagPart {
    /// Within the limits in [`diag`], whatever the sender put in.
    pub fn sanitized(mut self) -> DiagPart {
        let cut = |s: &mut String| {
            if let Some((at, _)) = s.char_indices().nth(diag::MAX_TEXT) {
                s.truncate(at);
            }
        };
        let f = &mut self.facts;
        for s in [&mut f.app_version, &mut f.channel, &mut f.install, &mut f.os, &mut f.arch] {
            cut(s);
        }
        f.hardware.truncate(diag::MAX_ITEMS);
        f.hardware.iter_mut().for_each(cut);
        f.extra.truncate(diag::MAX_ITEMS);
        self.checks.truncate(diag::MAX_ITEMS);
        for (name, value) in f.extra.iter_mut().chain(self.checks.iter_mut()) {
            cut(name);
            cut(value);
        }
        self.health.truncate(diag::MAX_DAYS);
        for day in &mut self.health {
            cut(&mut day.day);
            day.counts.truncate(diag::MAX_ITEMS);
            for (feature, codes) in &mut day.counts {
                cut(feature);
                codes.truncate(diag::MAX_ITEMS);
                codes.iter_mut().for_each(|(code, _)| cut(code));
            }
        }
        self.crashes.truncate(diag::MAX_CRASHES);
        for c in &mut self.crashes {
            for s in [&mut c.sig, &mut c.kind, &mut c.location, &mut c.message, &mut c.version] {
                cut(s);
            }
            for s in [&mut c.frames, &mut c.cause, &mut c.memory].into_iter().flatten() {
                cut(s);
            }
        }
        self
    }
}

/// Body of `diag.log`: the answer to a `diag.ask` that asked for the log,
/// once this device's user has answered. `ask` is that request's `nonce`.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiagLog {
    pub ask: u64,
    /// The user said no (or didn't answer in time).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub declined: bool,
    #[serde(default)]
    pub lines: Vec<String>,
}

/// Never prints the lines.
impl std::fmt::Debug for DiagLog {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DiagLog")
            .field("ask", &self.ask)
            .field("declined", &self.declined)
            .field("lines", &self.lines.len())
            .finish()
    }
}

impl DiagLog {
    /// At most [`diag::MAX_LOG_LINES`] lines and [`diag::MAX_LOG_BYTES`],
    /// newest kept, one line each.
    pub fn sanitized(mut self) -> DiagLog {
        let skip = self.lines.len().saturating_sub(diag::MAX_LOG_LINES);
        self.lines.drain(..skip);
        let mut total = 0;
        let mut keep = Vec::new();
        for line in self.lines.into_iter().rev() {
            let line = line.replace(['\r', '\n'], " ");
            total += line.len() + 1;
            if total > diag::MAX_LOG_BYTES {
                break;
            }
            keep.push(line);
        }
        keep.reverse();
        self.lines = keep;
        self
    }
}
