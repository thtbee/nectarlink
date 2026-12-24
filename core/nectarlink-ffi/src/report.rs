// SPDX-License-Identifier: MPL-2.0

use nectarlink_core as core;

use super::*;

/// One of the two activity log files on a phone.
const PHONE_LOG_SEGMENT_BYTES: u64 = 256 * 1024;

/// What the app asks for. Without a word on it, iroh's warnings of each connection that came
/// to nothing stay out: any device nearby can make as many of those as it likes.
fn log_filter(asked: &str) -> tracing_subscriber::EnvFilter {
    use tracing_subscriber::EnvFilter;
    const QUIET: &str = "iroh::protocol=error";
    EnvFilter::try_new(format!("{QUIET},{asked}")).unwrap_or_else(|_| {
        EnvFilter::new(format!("info,iroh=warn,iroh::net_report=error,{QUIET},swarm_discovery=error"))
    })
}

/// Sends core logs to the platform log (logcat on Android) and to the
/// private activity log in `diag_dir/logs` (`nectarlink_core::diag`), and
/// keeps a record of any Rust panic in `diag_dir/crashes`. Call once, before
/// starting the node; later calls change nothing. `filter` uses tracing's
/// syntax, e.g. "info"; `data_dir` is the app's own folder, named in log
/// text instead of spelled out.
#[uniffi::export]
pub fn init_logging(filter: String, diag_dir: String, data_dir: String, version: String) {
    use std::sync::Arc;

    use core::diag::{self, RedactedLayer, RingLayer, RingLog};
    use tracing_subscriber::prelude::*;
    let diag_dir = std::path::PathBuf::from(diag_dir);
    let _ = DIAG_DIR.set(diag_dir.clone());
    crate::offload::init(&diag_dir);
    diag::init_roots(std::path::Path::new(&data_dir));
    diag::crash::configure(&diag_dir, &version);
    diag::health::init(&diag_dir);
    diag::crash::install_panic_hook();
    let filter = log_filter(&filter);
    // The platform log gets what the activity log keeps, hidden and redacted
    // the same way: other apps with log access, and adb, can read logcat.
    #[cfg(target_os = "android")]
    let layer = RedactedLayer::new(paranoid_android::AndroidLogMakeWriter::new("Nectarlink".to_owned()));
    #[cfg(not(target_os = "android"))]
    let layer = RedactedLayer::new(std::io::stderr);
    let ring = RingLog::open(&diag_dir.join("logs"), PHONE_LOG_SEGMENT_BYTES)
        .ok()
        .map(|r| RingLayer::new(Arc::new(r)));
    let _ = tracing_subscriber::registry()
        .with(filter)
        .with(layer)
        .with(ring)
        .with(crate::offload::OffloadWatch)
        .try_init();
}

/// Counts one `feature` that went `code` in the feature health counts
/// (`nectarlink_core::diag::health`). Unknown names are ignored.
#[uniffi::export]
pub fn count_health(feature: String, code: String) {
    use core::diag::health::{Code, Feature, count};
    if let (Some(feature), Some(code)) = (Feature::parse(&feature), Code::parse(&code)) {
        count(feature, code);
    }
}

/// Writes the feature health counts so far (when the app goes to the
/// background: Android may end it without warning after that).
#[uniffi::export]
pub fn flush_health() {
    core::diag::health::flush();
}

/// A crash the phone app found itself (its own Java or Kotlin crash, or one
/// Android reported), kept with the core's own records. `kind` is
/// `exception`, `native` or `anr`; `location` and `message` must be fixed
/// text and names from the app's code, never values.
#[uniffi::export]
pub fn record_crash(kind: String, location: String, message: String, thread: Option<String>, at: u64) {
    use core::diag::crash;
    let clean = |text: &str| -> String { core::diag::redact::text(text).chars().take(200).collect() };
    let (kind, location, message) = (clean(&kind), clean(&location), clean(&message));
    let record = crash::CrashRecord {
        sig: crash::signature(&[&kind, &location, &message]),
        kind,
        location,
        message,
        thread: thread.map(|t| clean(&t)),
        version: crash::version(),
        at,
        frames: None,
        cause: None,
        build: None,
        memory: None,
    };
    crash::record(&record);
    core::diag::health::count(core::diag::health::Feature::Crash, core::diag::health::Code::Ok);
}

/// Where the phone keeps its diagnostics, from [`init_logging`].
static DIAG_DIR: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();

/// The report made last, for Send and Open on GitHub.
static LAST_REPORT: std::sync::Mutex<Option<core::diag::report::Report>> = std::sync::Mutex::new(None);

fn diag_dir() -> std::path::PathBuf {
    DIAG_DIR.get().cloned().unwrap_or_default()
}

fn now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// A `name: value` fact, or a check and its outcome, for a report.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ReportPair {
    pub name: String,
    pub value: String,
}

/// Paired devices' parts from `report_ask`, by device.
static PEER_PARTS: std::sync::Mutex<Option<std::collections::HashMap<DeviceId, core::PeerPart>>> =
    std::sync::Mutex::new(None);

pub(super) struct PeerParts(
    std::sync::MutexGuard<'static, Option<std::collections::HashMap<DeviceId, core::PeerPart>>>,
);

impl std::ops::Deref for PeerParts {
    type Target = std::collections::HashMap<DeviceId, core::PeerPart>;
    fn deref(&self) -> &Self::Target {
        self.0.as_ref().expect("made on lock")
    }
}

impl std::ops::DerefMut for PeerParts {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.0.as_mut().expect("made on lock")
    }
}

pub(super) fn peer_parts() -> PeerParts {
    let mut guard = PEER_PARTS.lock().unwrap_or_else(|e| e.into_inner());
    guard.get_or_insert_with(Default::default);
    PeerParts(guard)
}

/// A new report is started: what paired devices sent for an earlier one goes,
/// so it's never in this one. Then `report_ask` each device again.
#[uniffi::export]
pub fn report_start() {
    peer_parts().clear();
}

/// Adds a log that arrived to the part it was asked with. False when no
/// part is waiting for it.
pub(super) fn peer_log_arrived(device: DeviceId, nonce: u64, lines: Option<Vec<String>>) -> bool {
    let mut parts = peer_parts();
    let Some(part) = parts.get_mut(&device).filter(|p| p.nonce == nonce) else { return false };
    part.log = core::PeerLog::NotAsked;
    if let Some(lines) = lines {
        part.part.log = lines;
    }
    true
}

/// What became of asking a paired device for its part of a report.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum ReportPeer {
    /// Its part is in the report.
    Included,
    /// Its part is in, and its user is being asked to share its log.
    Asking,
    /// Its part is in; it was asked for its log moments ago.
    Busy,
    /// It's offline, or didn't answer in time.
    Offline,
    /// It runs a NectarLink that doesn't answer yet.
    Unsupported,
}

/// What a device says about itself in a report: versions and hardware,
/// never names. `extra` and `checks` come from fixed lists.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ReportDevice {
    /// The paired device's ID; "" for this phone.
    #[uniffi(default = "")]
    pub id: String,
    /// `Phone` or `PC`.
    pub role: String,
    pub app_version: String,
    pub channel: String,
    pub install: String,
    pub os: String,
    pub arch: String,
    pub hardware: Vec<String>,
    pub extra: Vec<ReportPair>,
    pub checks: Vec<ReportPair>,
}

impl ReportDevice {
    pub(super) fn split(self) -> (core::diag::report::DeviceFacts, Vec<(String, String)>) {
        let pairs = |list: Vec<ReportPair>| list.into_iter().map(|p| (p.name, p.value)).collect::<Vec<_>>();
        let checks = pairs(self.checks);
        let facts = core::diag::report::DeviceFacts {
            role: self.role,
            app_version: self.app_version,
            channel: self.channel,
            install: self.install,
            os: self.os,
            arch: self.arch,
            hardware: self.hardware,
            extra: pairs(self.extra),
        };
        (facts, checks)
    }
}

/// The area a recent crash or failure on this phone points to: an `Area` id.
#[uniffi::export]
pub fn report_guess_area() -> String {
    core::diag::report::guess_area(&diag_dir()).id().to_owned()
}

/// Makes a report on this phone and returns its exact text. `phone` is this
/// phone with its checks; `others` are paired devices as far as the phone
/// knows them. `parts` leaves out the parts whose bit isn't set (1 devices,
/// 2 checks, 4 health, 8 crashes, 16 log).
#[uniffi::export]
pub fn report_prepare(
    area: String,
    other: String,
    text: String,
    just_now: bool,
    parts: i32,
    phone: ReportDevice,
    others: Vec<ReportDevice>,
) -> String {
    use core::diag::report::{self, Area, DevicePart, Parts};
    let dir = diag_dir();
    let mut made = report::Report::new(Area::parse(&area).unwrap_or(Area::Other), &other, &text, just_now);
    made.parts = Parts {
        devices: parts & 1 != 0,
        checks: parts & 2 != 0,
        health: parts & 4 != 0,
        crashes: parts & 8 != 0,
        log: parts & 16 != 0,
    };
    let (facts, checks) = phone.split();
    made.devices.push(report::local_part(&dir, &dir.join("logs"), facts, checks, just_now));
    if others.is_empty() {
        made.missing.push("no_paired_device".into());
    }
    let parts = peer_parts();
    for device in others {
        let asked = parse_id(&device.id).ok().and_then(|id| parts.get(&id));
        let role = device.role.clone();
        let (mut facts, checks) = device.split();
        match asked {
            Some(peer) => {
                let mut part = peer.part.clone();
                part.facts.role = role;
                part.facts.extra.extend(facts.extra);
                if peer.log == core::PeerLog::Asking && made.parts.log {
                    made.missing
                        .push(format!("{}_log_waiting_for_its_user", part.facts.role.to_ascii_lowercase()));
                }
                made.devices.push(part);
            }
            None => {
                facts.role = role;
                made.devices.push(DevicePart { facts, checks, ..DevicePart::default() });
            }
        }
    }
    drop(parts);
    let rendered = made.render();
    *LAST_REPORT.lock().unwrap_or_else(|e| e.into_inner()) = Some(made);
    rendered
}

/// Whether `text` seems to have an email address or phone number in it.
#[uniffi::export]
pub fn report_looks_like_contact(text: String) -> bool {
    core::diag::report::looks_like_contact(&text)
}

/// A new GitHub issue for the report made last, with its short parts
/// filled in; the full text is pasted into it.
#[uniffi::export]
pub fn report_issue_url() -> Option<String> {
    LAST_REPORT.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(core::diag::report::Report::issue_url)
}

/// A report ready to POST to [`report_services`]`/v1/report`.
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct OutgoingReport {
    pub rid: String,
    /// Sent as is, as `application/json`.
    pub body: String,
    /// Sent as `X-Proof`.
    pub proof: String,
    pub at: u64,
    /// Kept on the phone to reply from the app; never sent.
    pub reply_key: String,
}

impl From<core::diag::send::Outgoing> for OutgoingReport {
    fn from(o: core::diag::send::Outgoing) -> Self {
        OutgoingReport { rid: o.rid, body: o.body, proof: o.proof, at: o.at, reply_key: o.reply_key }
    }
}

impl From<OutgoingReport> for core::diag::send::Outgoing {
    fn from(o: OutgoingReport) -> Self {
        core::diag::send::Outgoing {
            rid: o.rid,
            body: o.body,
            proof: o.proof,
            at: o.at,
            reply_key: o.reply_key,
        }
    }
}

/// The report service's addresses, preferred first.
#[uniffi::export]
pub fn report_services() -> Vec<String> {
    core::diag::send::REPORT_SERVICES.into_iter().map(str::to_owned).collect()
}

/// The request for the report made last, with its proof of work. Takes
/// about a second: call it off the main thread. `crash_sig` makes it a
/// crash report, sent from the crash card.
#[uniffi::export]
pub fn report_outgoing(crash_sig: Option<String>) -> Option<OutgoingReport> {
    use core::diag::send::{Kind, Outgoing};
    let made = LAST_REPORT.lock().unwrap_or_else(|e| e.into_inner()).clone()?;
    let kind = if crash_sig.is_some() { Kind::Crash } else { Kind::Person };
    Some(Outgoing::new(&made, kind, crash_sig.as_deref(), now_secs()).into())
}

/// What became of a sent report.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum ReportOutcome {
    Filed {
        issue: u64,
    },
    Queued,
    /// Couldn't reach the service: kept, and sent at the next chance.
    Later,
    Limited,
    Failed,
}

/// Reads the service's answer to `outgoing` (`status` 0 when it couldn't be
/// reached), keeps what has to be kept, and says what happened. `follow`
/// checks its issue for replies later (not for crash reports, whose issue
/// gets a count comment).
#[uniffi::export]
pub fn report_answer(outgoing: OutgoingReport, status: u16, body: Vec<u8>, follow: bool) -> ReportOutcome {
    use core::diag::send::{self, Answer, Sent};
    let dir = diag_dir();
    let answer = if status == 0 { Answer::Later } else { Answer::read(status, &body) };
    let outgoing: send::Outgoing = outgoing.into();
    let keep = |sent: Sent| {
        done_with_parts(&outgoing.rid);
        send::clear_pending_if(&dir, &outgoing.rid);
        if follow {
            send::remember(&dir, sent, now_secs());
        }
    };
    // Followed from now: one kept to send later may be weeks old.
    let sent = Sent { at: now_secs(), ..Sent::from_outgoing(&outgoing, None) };
    match answer {
        Answer::Filed { issue, reply } => {
            keep(sent.filed(issue, reply));
            ReportOutcome::Filed { issue }
        }
        Answer::Queued => {
            keep(sent);
            ReportOutcome::Queued
        }
        Answer::Later => {
            done_with_parts(&outgoing.rid);
            send::keep_pending(&dir, &outgoing);
            ReportOutcome::Later
        }
        Answer::Limited => ReportOutcome::Limited,
        Answer::Refused => {
            send::clear_pending_if(&dir, &outgoing.rid);
            ReportOutcome::Failed
        }
    }
}

/// The report made last is sent or kept to send: what paired devices sent
/// for it isn't needed any more. One kept from before leaves the parts of a
/// report being made alone.
fn done_with_parts(rid: &str) {
    if LAST_REPORT.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|r| r.id == rid) {
        peer_parts().clear();
    }
}

/// What this phone says about itself in the daily count.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct CountInstall {
    pub app: String,
    pub channel: String,
    pub platform: String,
    pub os: String,
    pub hardware: String,
}

/// Today's count to POST to `report_services()/v1/ping` (as JSON, with
/// `X-Proof`), or null when it went out already today.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct DailyCount {
    pub body: String,
    pub proof: String,
}

#[uniffi::export]
pub fn daily_count_due(install: CountInstall) -> Option<DailyCount> {
    let install = core::diag::usage::Install {
        app: install.app,
        channel: install.channel,
        platform: install.platform,
        os: install.os,
        hardware: install.hardware,
    };
    core::diag::usage::due(&diag_dir(), &install, now_secs()).map(|(body, proof)| DailyCount { body, proof })
}

/// Today's count went out (or was refused for good): not again today.
#[uniffi::export]
pub fn daily_count_sent() {
    core::diag::usage::sent(&diag_dir(), now_secs());
}

/// The daily count is off: deletes the install's count ID, so a count turned
/// on again later starts with a new one.
#[uniffi::export]
pub fn daily_count_forget() {
    core::diag::usage::forget(&diag_dir());
}

/// The report that couldn't be sent yet, proved to send now, at an update
/// check. Takes about a second: call it off the main thread.
#[uniffi::export]
pub fn report_pending() -> Option<OutgoingReport> {
    core::diag::send::pending_due(&diag_dir(), now_secs()).map(Into::into)
}

/// Sent reports still waiting in the service's queue: their `rid`s, to ask
/// `GET /v1/report/<rid>` which issue each became.
#[uniffi::export]
pub fn report_queued() -> Vec<String> {
    core::diag::send::sent(&diag_dir(), now_secs())
        .into_iter()
        .filter(|s| s.issue.is_none())
        .map(|s| s.rid)
        .collect()
}

/// A sent report this phone follows for replies.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FollowedReport {
    pub rid: String,
    pub issue: u64,
    /// GitHub's public API address for it.
    pub url: String,
    /// How many comments it had when last checked, for `report_latest_answer`.
    pub comments: u64,
}

/// Something new on a followed report.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum ReportNotice {
    Replied { issue: u64 },
    Closed { issue: u64 },
}

/// The crash on the crash card.
static CARD: std::sync::Mutex<Option<core::diag::crash::CrashRecord>> = std::sync::Mutex::new(None);

/// A crash the crash card offers to report.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct CrashCard {
    pub sig: String,
    /// The report area it points to (an `Area` id).
    pub area: String,
}

/// The crash the crash card should offer for this `version`: once per
/// crash per version, unless turned off.
#[uniffi::export]
pub fn crash_card(version: String) -> Option<CrashCard> {
    let record = core::diag::crash::for_card(&diag_dir(), &version, now_secs())?;
    let card = CrashCard {
        sig: record.sig.clone(),
        area: core::diag::report::Area::guess(Some(&record.location), None).id().to_owned(),
    };
    *CARD.lock().unwrap_or_else(|e| e.into_inner()) = Some(record);
    Some(card)
}

/// The version that fixes the card's crash, from the known-crashes `list`
/// (`known_crashes_url()`), when a newer one does.
#[uniffi::export]
pub fn crash_card_fixed_in(list: Vec<u8>) -> Option<String> {
    let card = CARD.lock().unwrap_or_else(|e| e.into_inner()).clone()?;
    core::diag::known::fixed_in(&list, &card.sig, &card.version)
}

/// Where the list of crashes already fixed is.
#[uniffi::export]
pub fn known_crashes_url() -> String {
    core::diag::known::KNOWN_URL.to_owned()
}

/// The card was answered (sent, looked at, or put away): not again for it.
#[uniffi::export]
pub fn crash_card_done() {
    if let Some(record) = CARD.lock().unwrap_or_else(|e| e.into_inner()).take() {
        core::diag::crash::card_shown(&diag_dir(), &record);
    }
}

/// "Don't ask about crashes".
#[uniffi::export]
pub fn crash_card_off() {
    core::diag::crash::card_off(&diag_dir());
    CARD.lock().unwrap_or_else(|e| e.into_inner()).take();
}

/// The sent reports to check for replies (at most 3, for 30 days).
#[uniffi::export]
pub fn report_followed() -> Vec<FollowedReport> {
    core::diag::send::sent(&diag_dir(), now_secs())
        .into_iter()
        .filter_map(|s| {
            s.issue.map(|issue| FollowedReport {
                rid: s.rid,
                issue,
                url: core::diag::send::issue_api_url(issue),
                comments: s.comments,
            })
        })
        .collect()
}

/// GitHub's answer about followed report `rid`: what's new, if anything.
#[uniffi::export]
pub fn report_issue_answer(rid: String, status: u16, body: Vec<u8>) -> Option<ReportNotice> {
    use core::diag::send::{self, Notice};
    send::check_issue(&diag_dir(), &rid, status, &body, now_secs()).map(|n| match n {
        Notice::Replied { issue } => ReportNotice::Replied { issue },
        Notice::Closed { issue } => ReportNotice::Closed { issue },
    })
}

/// The service's answer about the queued report `rid`.
#[uniffi::export]
pub fn report_queued_answer(rid: String, status: u16, body: Vec<u8>) {
    use core::diag::send::{self, Answer};
    let dir = diag_dir();
    match Answer::read(status, &body) {
        Answer::Filed { issue, reply } => {
            if let Some(entry) = send::sent(&dir, now_secs()).into_iter().find(|s| s.rid == rid) {
                send::remember(&dir, entry.filed(issue, reply), now_secs());
            }
        }
        Answer::Refused => send::forget(&dir, &rid),
        _ => {}
    }
}

/// A sent report in "Your reports": the answers on it are read with
/// [`report_thread`] from `comments_url`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ReportConversation {
    pub rid: String,
    /// Its issue; none while it waits in the service's queue.
    pub issue: Option<u64>,
    /// When it was sent, in seconds since 1970.
    pub at: u64,
    pub closed: bool,
    /// Whether the person can reply from the app (sent with a reply key, and filed).
    pub can_reply: bool,
    /// GitHub's public API address for its comments.
    pub comments_url: Option<String>,
}

/// The reports this phone sent and still follows, newest first.
#[uniffi::export]
pub fn report_conversations() -> Vec<ReportConversation> {
    let mut all: Vec<ReportConversation> = core::diag::send::sent(&diag_dir(), now_secs())
        .into_iter()
        .map(|s| ReportConversation {
            can_reply: s.can_reply(),
            comments_url: s.issue.map(core::diag::send::comments_api_url),
            rid: s.rid,
            issue: s.issue,
            at: s.at,
            closed: s.closed,
        })
        .collect();
    all.reverse();
    all
}

/// One answer on a report's issue.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ReportAnswer {
    /// `team`, `you` or `someone`.
    pub who: String,
    /// The GitHub login, for `someone`.
    pub login: String,
    pub text: String,
    /// When, as GitHub gives it (`2026-11-25T17:14:26Z`).
    pub at: String,
}

fn answers(entries: Vec<core::diag::send::ThreadEntry>) -> Vec<ReportAnswer> {
    use core::diag::send::Who;
    entries
        .into_iter()
        .map(|e| {
            let (who, login) = match e.who {
                Who::Team => ("team", String::new()),
                Who::You => ("you", String::new()),
                Who::Someone(login) => ("someone", login),
            };
            ReportAnswer { who: who.into(), login, text: e.text, at: e.at }
        })
        .collect()
}

/// The answers on report `rid`'s issue, from GitHub's answer (`status`,
/// `body`) for its `comments_url`; none when GitHub didn't answer.
#[uniffi::export]
pub fn report_thread(rid: String, status: u16, body: Vec<u8>) -> Option<Vec<ReportAnswer>> {
    core::diag::send::read_thread(&rid, status, &body).map(|t| answers(core::diag::send::visible(t)))
}

/// The team's newest answer after the first `seen` comments, for a notification.
#[uniffi::export]
pub fn report_latest_answer(rid: String, status: u16, body: Vec<u8>, seen: u64) -> Option<ReportAnswer> {
    let entries = core::diag::send::read_thread(&rid, status, &body)?;
    let latest = core::diag::send::latest_answer(&entries, seen)?.clone();
    answers(vec![latest]).pop()
}

/// A reply ready to POST to `path` on [`report_services`] as `application/json`, with `X-Proof`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ReportReplyRequest {
    pub path: String,
    pub body: String,
    pub proof: String,
}

/// Builds a reply to report `rid` (about a second: off the main thread);
/// none when it can't take one or `text` is empty or too long.
#[uniffi::export]
pub fn report_reply_request(rid: String, text: String) -> Option<ReportReplyRequest> {
    let sent = core::diag::send::sent(&diag_dir(), now_secs()).into_iter().find(|s| s.rid == rid)?;
    core::diag::send::reply_request(&sent, &text, now_secs()).map(|r| ReportReplyRequest {
        path: r.path,
        body: r.body,
        proof: r.proof,
    })
}

/// What the service said to a reply.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum ReportReplyOutcome {
    Sent,
    Limited,
    Later,
    Refused,
}

/// Reads the service's answer to a reply (`0` when it couldn't be reached).
#[uniffi::export]
pub fn report_reply_answer(status: u16) -> ReportReplyOutcome {
    use core::diag::send::ReplyAnswer;
    match ReplyAnswer::read(status) {
        ReplyAnswer::Sent => ReportReplyOutcome::Sent,
        ReplyAnswer::Limited => ReportReplyOutcome::Limited,
        ReplyAnswer::Later => ReportReplyOutcome::Later,
        ReplyAnswer::Refused => ReportReplyOutcome::Refused,
    }
}

/// The person's reply to `rid` went: it isn't news at the next check.
#[uniffi::export]
pub fn report_reply_sent(rid: String) {
    let dir = diag_dir();
    if let Some(sent) = core::diag::send::sent(&dir, now_secs()).into_iter().find(|s| s.rid == rid) {
        let comments = sent.comments + 1;
        core::diag::send::remember(&dir, core::diag::send::Sent { comments, ..sent }, now_secs());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device(id: &str, role: &str) -> ReportDevice {
        ReportDevice {
            id: id.into(),
            role: role.into(),
            app_version: String::new(),
            channel: String::new(),
            install: String::new(),
            os: String::new(),
            arch: String::new(),
            hardware: Vec::new(),
            extra: Vec::new(),
            checks: Vec::new(),
        }
    }

    fn prepare(pc: DeviceId) -> String {
        let others = vec![device(&pc.to_string(), "PC")];
        report_prepare("files".into(), String::new(), String::new(), true, 31, device("", "Phone"), others)
    }

    fn share_log(pc: DeviceId) {
        let mut part = core::diag::report::DevicePart::default();
        part.log.push("2026-12-20T10:00:00.000000Z I nectarlink: from the PC".into());
        peer_parts().insert(pc, core::PeerPart { part, log: core::PeerLog::NotAsked, nonce: 1 });
    }

    #[test]
    fn a_stranger_cant_fill_the_log() {
        use tracing::{Level, enabled, subscriber::with_default};
        use tracing_subscriber::prelude::*;
        let warns = |filter: &str| {
            with_default(tracing_subscriber::registry().with(log_filter(filter)), || {
                assert!(enabled!(target: "iroh::protocol", Level::ERROR), "{filter}");
                assert!(enabled!(target: "iroh::socket", Level::WARN), "{filter}");
                enabled!(target: "iroh::protocol", Level::WARN)
            })
        };
        // What the iPhone's app asks for, what Android's does, and what can't be read.
        assert!(!warns("info,iroh=warn,iroh::net_report=error"));
        assert!(!warns("debug,iroh=info,iroh::net_report=error,swarm_discovery=error"));
        assert!(!warns("info,iroh=nonsense"));
        assert!(warns("info,iroh::protocol=warn"), "asked for");
    }

    #[test]
    fn a_devices_log_is_only_in_the_report_it_was_shared_for() {
        let pc = DeviceId([77; 32]);
        share_log(pc);
        assert!(prepare(pc).contains("from the PC"));
        // One kept from before went: the report being made keeps its parts.
        done_with_parts("another report");
        assert!(prepare(pc).contains("from the PC"));
        // This one went.
        let rid = LAST_REPORT.lock().unwrap().as_ref().unwrap().id.clone();
        done_with_parts(&rid);
        assert!(!prepare(pc).contains("from the PC"));

        // Shared for one that was never sent, and the device is gone for the next.
        share_log(pc);
        report_start();
        assert!(!prepare(pc).contains("from the PC"));
    }
}
