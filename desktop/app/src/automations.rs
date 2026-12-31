// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Automations ("When X, Do Y", §3.11 P2): lightweight event-driven rules
//! persisted in `settings.json` (`automation_rules`).

use std::{
    collections::HashMap,
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};

use nectarlink_core::{CallState, DeviceId, NodeEvent};
use serde::{Deserialize, Serialize};

use crate::{deck, link_change::LinkChange, media_interruptions::RulePause, platform, settings};

/// Supported automation trigger identifiers.
pub const TRIGGER_PHONE_CONNECTED: &str = "phone_connected";
pub const TRIGGER_PHONE_DISCONNECTED: &str = "phone_disconnected";
/// The phone confirmed it moved away from this PC (#862): it judges by this
/// PC's beacon or the network and says so; never from "can't tell".
pub const TRIGGER_PHONE_MOVED_AWAY: &str = "phone_moved_away";
/// The phone confirmed it came back after being away a while.
pub const TRIGGER_PHONE_CAME_BACK: &str = "phone_came_back";
/// What an earlier build called "moves away" (never offered in Settings);
/// a rule stored under it still runs.
const TRIGGER_PHONE_WALKED_AWAY: &str = "phone_walked_away";
pub const TRIGGER_CALL_RINGING: &str = "call_ringing";

pub const TRIGGER_CALL_ENDED: &str = "call_ended";
pub const TRIGGER_BATTERY_LOW: &str = "battery_low";
pub const TRIGGER_CHARGING_STARTED: &str = "charging_started";

/// Supported automation action kind identifiers.
pub const ACTION_MUTE_PC: &str = "mute_pc";
pub const ACTION_UNMUTE_PC: &str = "unmute_pc";
pub const ACTION_PAUSE_PC_MEDIA: &str = "pause_pc_media";
pub const ACTION_LOCK_PC: &str = "lock_pc";
pub const ACTION_RUN_COMMAND: &str = "run_command";
pub const ACTION_DECK_TILE: &str = "deck_tile";
/// Runs a command saved on the adb page, on the phone the rule ran for (#1733).
pub const ACTION_ADB_COMMAND: &str = "adb_command";

/// User-configured "When X, Do Y" automation rule persisted in `settings.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutomationRule {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    /// `"phone_connected"` | `"phone_disconnected"` | `"phone_moved_away"` |
    /// `"phone_came_back"` | `"call_ringing"` | `"call_ended"` |
    /// `"battery_low"` | `"charging_started"`
    pub trigger: String,
    /// `"mute_pc"` | `"unmute_pc"` | `"pause_pc_media"` | `"lock_pc"` |
    /// `"run_command"` | `"deck_tile"` | `"adb_command"`
    pub action_kind: String,
    /// Optional command string (`"run_command"`), Deck tile ID (`"deck_tile"`) or saved adb
    /// command ID (`"adb_command"`).
    #[serde(default)]
    pub action_arg: String,
    /// The phone this rule is for; none means any phone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device: Option<String>,
}

impl AutomationRule {
    fn is_for(&self, device: &DeviceId) -> bool {
        self.device.as_ref().is_none_or(|own| *own == device.to_string())
    }
}

/// A rule made in Settings, from its editor's JSON (`trigger`, `actionKind`,
/// `actionArg`, and which phone it's for). None if there's nothing it could run.
pub fn rule_from_editor(json: &str, id: String) -> Option<AutomationRule> {
    let mut rule: serde_json::Value = serde_json::from_str(json).ok()?;
    let name = format!("{} → {}", rule["trigger"].as_str()?, rule["actionKind"].as_str()?);
    let fields = rule.as_object_mut()?;
    fields.insert("id".into(), id.into());
    fields.insert("name".into(), name.into());
    fields.insert("enabled".into(), true.into());
    let rule: AutomationRule = serde_json::from_value(rule).ok()?;
    let trigger = matches!(
        rule.trigger.as_str(),
        TRIGGER_PHONE_CONNECTED
            | TRIGGER_PHONE_DISCONNECTED
            | TRIGGER_PHONE_MOVED_AWAY
            | TRIGGER_PHONE_CAME_BACK
            | TRIGGER_CALL_RINGING
            | TRIGGER_CALL_ENDED
            | TRIGGER_BATTERY_LOW
            | TRIGGER_CHARGING_STARTED
    );
    let action = match rule.action_kind.as_str() {
        ACTION_MUTE_PC | ACTION_UNMUTE_PC | ACTION_PAUSE_PC_MEDIA | ACTION_LOCK_PC => true,
        ACTION_RUN_COMMAND | ACTION_DECK_TILE | ACTION_ADB_COMMAND => !rule.action_arg.trim().is_empty(),
        _ => false,
    };
    (trigger && action).then_some(rule)
}

static PREV_BATTERY: OnceLock<Mutex<HashMap<DeviceId, (u8, bool)>>> = OnceLock::new();

fn battery_history() -> &'static Mutex<HashMap<DeviceId, (u8, bool)>> {
    PREV_BATTERY.get_or_init(|| Mutex::new(HashMap::new()))
}

fn has_trigger(rule: &AutomationRule, trigger: &str) -> bool {
    rule.trigger == trigger
        || (trigger == TRIGGER_PHONE_MOVED_AWAY && rule.trigger == TRIGGER_PHONE_WALKED_AWAY)
}

/// Pure evaluation helper returning all enabled [`AutomationRule`]s that run
/// when `trigger` happens on `phone`.
pub fn matching_rules<'a>(
    rules: &'a [AutomationRule],
    trigger: &str,
    phone: &DeviceId,
) -> Vec<&'a AutomationRule> {
    rules.iter().filter(|r| r.enabled && has_trigger(r, trigger) && r.is_for(phone)).collect()
}

/// Whether `device` is another paired PC. Every trigger is about a phone, so
/// none runs for one: a second PC going to sleep isn't a phone leaving.
fn is_pc(device: &DeviceId) -> bool {
    #[cfg(test)]
    if PCS.with(|pcs| pcs.borrow().contains(device)) {
        return true;
    }
    crate::core_host::try_host()
        .is_some_and(|host| host.hub.read(|s| s.device(device).is_some_and(|d| d.is_pc())))
}

/// Whether `rules` has an enabled "moves away" or "comes back" rule, so
/// phones judge nearness for this PC even with their own limits off.
pub fn wants_walk_away(rules: &[AutomationRule]) -> bool {
    let walks = [TRIGGER_PHONE_MOVED_AWAY, TRIGGER_PHONE_CAME_BACK];
    rules.iter().any(|r| r.enabled && walks.iter().any(|t| has_trigger(r, t)))
}

/// What on this PC waits for a phone to disconnect: `(any phone, these phones)`. Disconnect
/// alerts and clearing photo thumbnails are for all of them, a rule for its own.
fn disconnect_waits(rules: &[AutomationRule], alerts: bool, clears_photos: bool) -> (bool, Vec<DeviceId>) {
    let rules = || rules.iter().filter(|r| r.enabled && has_trigger(r, TRIGGER_PHONE_DISCONNECTED));
    let any = alerts || clears_photos || rules().any(|r| r.device.is_none());
    (any, rules().filter_map(|r| r.device.as_ref()?.parse().ok()).collect())
}

/// Tells the core which phones this PC has to miss soon ([`disconnect_waits`]), so it keeps
/// checking on them while they sleep (#1729): on start, and when one of those settings changes.
pub fn sync_disconnect_waits() {
    let Some(node) = crate::core_host::node() else { return };
    let (any, phones) = disconnect_waits(
        &settings::automation_rules(),
        crate::disconnect_alerts::enabled(),
        settings::clear_photo_thumbnails_on_disconnect(),
    );
    node.set_waits_for_disconnect(any, phones);
}

/// How long a phone stays gone before "When phone disconnects" runs: as for
/// disconnect alerts, a short drop or the phone's app restarting is neither a
/// disconnect nor a connect.
const GONE_FOR: Duration = Duration::from_secs(5);
/// How often a lock rule held back by someone using the PC looks again.
const LOOK_AGAIN: Duration = Duration::from_secs(5);

/// What a "Lock this PC" rule does next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LockStep {
    Lock,
    /// Someone is using the PC: look again, until they stop or the phone is back.
    LookAgain,
    GiveUp,
}

/// Never locks while someone used the keyboard or mouse in the last 10 seconds
/// (`active`). Where the PC can't tell (`None`), a phone that moved away
/// doesn't lock it: locking someone out in the middle of a sentence is worse,
/// and Settings says so. A phone that's gone altogether still does.
fn lock_step(rule: &AutomationRule, active: Option<bool>) -> LockStep {
    match active {
        Some(false) => LockStep::Lock,
        Some(true) => LockStep::LookAgain,
        None if has_trigger(rule, TRIGGER_PHONE_MOVED_AWAY) => LockStep::GiveUp,
        None => LockStep::Lock,
    }
}

/// Phones that just went offline and lock rules held back, until the phone is
/// back or they've run.
struct Waiting {
    last: u64,
    gone: Vec<(DeviceId, u64)>,
    held: Vec<Held>,
}

struct Held {
    mark: u64,
    rule: String,
    trigger: String,
    phone: DeviceId,
}

impl Waiting {
    const fn new() -> Self {
        Self { last: 0, gone: Vec::new(), held: Vec::new() }
    }

    fn mark(&mut self) -> u64 {
        self.last += 1;
        self.last
    }

    /// `phone` went offline: the mark to ask [`Waiting::still_gone`] with.
    fn went(&mut self, phone: DeviceId) -> u64 {
        let mark = self.mark();
        self.gone.retain(|(id, _)| *id != phone);
        self.gone.push((phone, mark));
        mark
    }

    /// Whether `phone` stayed offline since `mark`; asked once.
    fn still_gone(&mut self, phone: &DeviceId, mark: u64) -> bool {
        let before = self.gone.len();
        self.gone.retain(|gone| *gone != (*phone, mark));
        self.gone.len() != before
    }

    /// `phone` is online again; whether it was only a short drop.
    fn returned(&mut self, phone: &DeviceId) -> bool {
        let before = self.gone.len();
        self.gone.retain(|(id, _)| id != phone);
        self.drop_held(TRIGGER_PHONE_DISCONNECTED, phone);
        self.gone.len() != before
    }

    fn hold(&mut self, rule: &AutomationRule, phone: DeviceId) -> u64 {
        let mark = self.mark();
        self.held.retain(|h| !(h.rule == rule.id && h.phone == phone));
        self.held.push(Held { mark, rule: rule.id.clone(), trigger: rule.trigger.clone(), phone });
        mark
    }

    fn holds(&self, mark: u64) -> bool {
        self.held.iter().any(|h| h.mark == mark)
    }

    fn drop_held(&mut self, trigger: &str, phone: &DeviceId) {
        self.held.retain(|h| !(h.trigger == trigger && h.phone == *phone));
    }

    fn forget(&mut self, phone: &DeviceId) {
        self.gone.retain(|(id, _)| id != phone);
        self.held.retain(|h| h.phone != *phone);
    }
}

#[cfg(not(test))]
static WAITING: Mutex<Waiting> = Mutex::new(Waiting::new());

fn waiting<T>(f: impl FnOnce(&mut Waiting) -> T) -> T {
    // Tests run side by side: each has its own.
    #[cfg(test)]
    {
        WAITING.with(|w| f(&mut w.borrow_mut()))
    }
    #[cfg(not(test))]
    {
        f(&mut WAITING.lock().unwrap_or_else(|e| e.into_inner()))
    }
}

/// The phone whose signal Settings shows ("At the desk"), while it does.
static CALIBRATING: Mutex<Option<DeviceId>> = Mutex::new(None);

/// Settings shows `phone`'s signal now, or stopped showing it.
pub fn set_calibrating(phone: Option<DeviceId>) {
    *CALIBRATING.lock().unwrap_or_else(|e| e.into_inner()) = phone;
    sync_watch();
}

/// Tells the core what this PC wants phones to judge: on start, and when the
/// rules or the Settings readout change.
pub fn sync_watch() {
    // Settings shows whether the desktop can tell; asked here, off the UI thread.
    #[cfg(target_os = "linux")]
    nectarlink_core::threads::spawn("desk-check", someone_active);
    let Some(node) = crate::core_host::node() else { return };
    let walk_away = wants_walk_away(&settings::automation_rules());
    let calibrating = *CALIBRATING.lock().unwrap_or_else(|e| e.into_inner());
    crate::core_host::spawn(async move {
        node.set_proximity_watch(walk_away, calibrating).await;
        crate::platform::ble_beacon::wake();
    });
}

/// `phone` confirmed it moved away (`away`) or came back: runs those rules.
fn on_phone_walked(phone: &DeviceId, away: bool) {
    if away {
        fire_trigger(TRIGGER_PHONE_MOVED_AWAY, phone);
    } else {
        waiting(|w| {
            w.drop_held(TRIGGER_PHONE_MOVED_AWAY, phone);
            w.drop_held(TRIGGER_PHONE_WALKED_AWAY, phone);
        });
        fire_trigger(TRIGGER_PHONE_CAME_BACK, phone);
    }
}

/// Runs a "Lock this PC" rule as soon as nobody is using the PC, on a thread
/// of its own: that can take a while, and locking waits to see that it did.
fn lock_when_free(rule: &AutomationRule, phone: &DeviceId) {
    if crate::core_host::try_host().is_none() {
        return;
    }
    let mark = waiting(|w| w.hold(rule, *phone));
    let (rule, phone) = (rule.clone(), *phone);
    let spawned = std::thread::Builder::new().name("lock-rule".into()).spawn(move || {
        let mut told = false;
        // The phone is back, or the rule was changed, turned off or removed.
        let wanted = || {
            waiting(|w| w.holds(mark))
                && settings::automation_rules().contains(&rule)
                && !crate::disconnect_alerts::quitting()
        };
        while wanted() {
            match lock_step(&rule, someone_active()) {
                LockStep::Lock => {
                    // Locked by hand meanwhile: nothing to do or to say.
                    if platform::session_lock_state() != Some(true) {
                        execute_rule(&rule, &phone);
                    }
                    break;
                }
                LockStep::GiveUp => {
                    tracing::info!(rule = %rule.name, "not locking: this desktop can't tell if the PC is in use");
                    break;
                }
                LockStep::LookAgain => {
                    if !std::mem::replace(&mut told, true) {
                        tracing::info!(rule = %rule.name, "someone is using this PC; locking once they stop");
                    }
                    std::thread::sleep(LOOK_AGAIN);
                }
            }
        }
        waiting(|w| w.held.retain(|h| h.mark != mark));
    });
    if let Err(e) = spawned {
        tracing::warn!(error = %e, "can't start a lock rule");
    }
}

/// Whether someone used this PC within the lock rules' guard.
fn someone_active() -> Option<bool> {
    platform::input::user_active_within_ms(nectarlink_core::proximity::tuning::LOCK_INPUT_GUARD_MS)
}

/// Whether this PC can tell if someone is using it: without that, "When phone
/// moves away: Lock this PC" doesn't lock, and Settings says so.
pub fn can_tell_if_used() -> bool {
    #[cfg(target_os = "linux")]
    {
        platform::input::can_tell_if_used()
    }
    #[cfg(not(target_os = "linux"))]
    {
        true
    }
}

fn execute_rule(rule: &AutomationRule, phone: &DeviceId) {
    let res = match rule.action_kind.as_str() {
        ACTION_MUTE_PC => platform::audio::set_speaker_mute(true),
        ACTION_UNMUTE_PC => platform::audio::set_speaker_mute(false),
        ACTION_PAUSE_PC_MEDIA => {
            crate::media_interruptions::pause_for_rule(rule_pause(&rule.trigger));
            Ok(())
        }
        ACTION_LOCK_PC => platform::shell::lock(),
        ACTION_RUN_COMMAND => platform::shell::run_command(&rule.action_arg),
        ACTION_DECK_TILE => deck::execute_tile(&rule.action_arg),
        // Said once the command runs: the phone may not be there for adb.
        ACTION_ADB_COMMAND => {
            let (action, trigger) = (rule.action_kind.clone(), rule.trigger.clone());
            crate::adb_commands::run_saved(
                phone,
                &rule.action_arg,
                Box::new(move || say_it_ran(&action, &trigger)),
            )
        }
        other => Err(format!("unknown automation action_kind: {other}")),
    };
    if let Err(e) = res {
        tracing::warn!(rule = %rule.name, trigger = %rule.trigger, error = %e, "automation action failed");
    } else if done_at_once(&rule.action_kind) {
        say_it_ran(&rule.action_kind, &rule.trigger);
    }
}

/// Whether an action that gave no error is done: an adb command only starts to look for its
/// phone then, and says so itself.
fn done_at_once(action: &str) -> bool {
    action != ACTION_ADB_COMMAND
}

/// Tells the phones what ran and why, in the words Settings uses; only a confirmation, so brief.
fn say_it_ran(action: &str, trigger: &str) {
    crate::pc_notifications::forward_briefly(
        "NectarLink",
        &action_label(action),
        &trigger_label(trigger),
        Duration::from_secs(10),
    );
}

/// How long "Pause PC media" pauses for a rule run by `trigger`: for the
/// call when the phone rings, so it plays again when the call ends (#1618);
/// for good otherwise.
pub(crate) fn rule_pause(trigger: &str) -> RulePause {
    if trigger == TRIGGER_CALL_RINGING { RulePause::ForTheCall } else { RulePause::ForGood }
}

/// A trigger as Settings › Automations names it (its translations are the page's).
fn trigger_label(trigger: &str) -> String {
    let text = match trigger {
        TRIGGER_PHONE_CONNECTED => "When phone connects",
        TRIGGER_PHONE_DISCONNECTED => "When phone disconnects",
        TRIGGER_PHONE_MOVED_AWAY | TRIGGER_PHONE_WALKED_AWAY => "When phone moves away",
        TRIGGER_PHONE_CAME_BACK => "When phone comes back",
        TRIGGER_CALL_RINGING => "When phone rings",
        TRIGGER_CALL_ENDED => "When call ends",
        TRIGGER_BATTERY_LOW => "When phone battery is low",
        TRIGGER_CHARGING_STARTED => "When phone starts charging",
        other => return other.replace('_', " "),
    };
    crate::i18n::translate("SettingsPage", text)
}

/// An action as Settings › Automations names it.
fn action_label(action: &str) -> String {
    let text = match action {
        ACTION_LOCK_PC => "Lock this PC",
        ACTION_PAUSE_PC_MEDIA => "Pause PC media",
        ACTION_MUTE_PC => "Mute PC audio",
        ACTION_UNMUTE_PC => "Unmute PC audio",
        ACTION_RUN_COMMAND => "Run command",
        ACTION_DECK_TILE => "Run Deck tile",
        ACTION_ADB_COMMAND => "Run adb command",
        other => return other.replace('_', " "),
    };
    crate::i18n::translate("SettingsPage", text)
}

/// The least time between two runs of one rule for one phone.
const RUN_AGAIN_AFTER: Duration = Duration::from_secs(5);
/// The least time between two words about a rule held back.
const TELL_AGAIN_AFTER: Duration = Duration::from_secs(60);

/// When the rules last ran, so that nothing a phone reports makes one run over and over: each
/// run can start a program.
#[derive(Default)]
struct LastRuns {
    ran: HashMap<(String, DeviceId), Instant>,
    told: Option<Instant>,
}

impl LastRuns {
    /// Whether rule `id` may run for `phone` now; then it counts as run.
    fn may_run(&mut self, id: &str, phone: &DeviceId, now: Instant) -> bool {
        let key = (id.to_owned(), *phone);
        if self.ran.get(&key).is_some_and(|at| now.duration_since(*at) < RUN_AGAIN_AFTER) {
            return false;
        }
        self.ran.insert(key, now);
        true
    }

    /// Whether to tell the user now that one was held back.
    fn tells(&mut self, now: Instant) -> bool {
        let tells = self.told.is_none_or(|at| now.duration_since(at) >= TELL_AGAIN_AFTER);
        if tells {
            self.told = Some(now);
        }
        tells
    }
}

static LAST_RUNS: Mutex<Option<LastRuns>> = Mutex::new(None);

fn last_runs<T>(f: impl FnOnce(&mut LastRuns) -> T) -> T {
    f(LAST_RUNS.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default())
}

/// `rule` was due again too soon and didn't run: the log says so each time, the app now and then.
fn held_back(rule: &AutomationRule) {
    tracing::info!(rule = %rule.name, trigger = %rule.trigger, "a rule was due again too soon; held back");
    if last_runs(|l| l.tells(Instant::now())) {
        crate::bridge::app::show_message(crate::i18n::tr!(
            "Automations",
            "The rule \"%1\" ran a moment ago, so it didn't run again.",
            rule.name
        ));
    }
}

/// Evaluates all enabled rules in `settings::automation_rules()` for `trigger`
/// on `phone` and runs their configured actions.
fn fire_trigger(trigger: &str, phone: &DeviceId) {
    if is_pc(phone) {
        return;
    }
    #[cfg(test)]
    FIRED.with(|f| f.borrow_mut().push(trigger.to_owned()));
    let rules = settings::automation_rules();
    for rule in matching_rules(&rules, trigger, phone) {
        if rule.action_kind == ACTION_LOCK_PC {
            // Never held back: a PC that's locked stays locked, and one that isn't may be alone.
            lock_when_free(rule, phone);
        } else if last_runs(|l| l.may_run(&rule.id, phone, Instant::now())) {
            execute_rule(rule, phone);
        } else {
            held_back(rule);
        }
    }
}

/// Runs the disconnect rules if `phone` stayed gone since `mark`.
fn settle(phone: &DeviceId, mark: u64) {
    if waiting(|w| w.still_gone(phone, mark)) {
        fire_trigger(TRIGGER_PHONE_DISCONNECTED, phone);
    }
}

/// Fires the phone triggers on a real connect or disconnect only; a phone back
/// within [`GONE_FOR`] was never gone. A new
/// round-trip time is neither, nor is a new session that replaced the last
/// one while it was online, and nor is a move to another path: leaving
/// home moves the phone to the internet without it disconnecting, and a
/// "When phone connects: Lock PC" rule mustn't lock the PC then. For an iPhone,
/// which is only connected while its app is open, neither ever runs.
pub fn on_link_change(device: &DeviceId, change: LinkChange) {
    match change {
        // A phone that sleeps comes and goes with its app, all day long: that
        // says nothing about where it is, so neither rule runs for it.
        LinkChange::Connected | LinkChange::Disconnected if crate::sleepers::sleeps(device) => {
            waiting(|w| w.returned(device));
        }
        LinkChange::Connected => {
            if !waiting(|w| w.returned(device)) {
                fire_trigger(TRIGGER_PHONE_CONNECTED, device);
            }
        }
        LinkChange::Disconnected => {
            let device = *device;
            let mark = waiting(|w| w.went(device));
            if crate::core_host::try_host().is_some() {
                crate::core_host::spawn(async move {
                    tokio::time::sleep(GONE_FOR).await;
                    if !crate::disconnect_alerts::quitting() {
                        settle(&device, mark);
                    }
                });
            }
        }
        LinkChange::Moved | LinkChange::Replaced => {
            waiting(|w| w.returned(device));
        }
        LinkChange::RoundTrip | LinkChange::StillOffline => {}
    }
}

/// A phone never rings longer than this for one call.
const RINGS_AT_MOST: Duration = Duration::from_secs(90);

/// The most calls kept as going on.
const MOST_CALLS: usize = 32;

/// The calls the phones reported and didn't end yet, so "When phone rings" and "When call
/// ended" run once for each:
/// a phone says a call rings again when it learns the number, when its ringer is silenced and
/// when it reconnects.
struct Rung(Vec<RungCall>);

struct RungCall {
    phone: DeviceId,
    call: CallState,
    since: Instant,
}

impl Rung {
    const fn new() -> Self {
        Self(Vec::new())
    }

    /// `phone` says `call` rings: whether that's news.
    fn rings(&mut self, phone: &DeviceId, call: &CallState, now: Instant) -> bool {
        let known = self.0.iter_mut().filter(|r| r.phone == *phone).find(|r| {
            r.call.id == call.id
                || r.call.state == "ringing" && now < r.since + RINGS_AT_MOST && same_ring(&r.call, call)
        });
        match known {
            Some(known) => {
                // An answered call that's said to ring again (never by a phone today) is no news.
                known.call = CallState { photo: None, state: known.call.state.clone(), ..call.clone() };
                false
            }
            None => {
                self.0.push(RungCall {
                    phone: *phone,
                    call: CallState { photo: None, ..call.clone() },
                    since: now,
                });
                true
            }
        }
    }

    /// `call` goes on: another one that rings now is a new one, also from the same number. One
    /// that was dialed, or was going on before this PC heard of it, is known from here on.
    fn answered(&mut self, phone: &DeviceId, call: &CallState, now: Instant) {
        let same = |r: &RungCall| {
            r.phone == *phone
                && (r.call.id == call.id || r.call.state == "ringing" && same_ring(&r.call, call))
        };
        let place = self.0.iter().position(same);
        for known in self.0.iter_mut().filter(|r| r.phone == *phone && r.call.app == call.app) {
            known.call.state.clone_from(&call.state);
        }
        let going_on = CallState { photo: None, ..call.clone() };
        match place {
            Some(place) => self.0[place].call = going_on,
            None => {
                // An end can get lost, so not without a limit.
                if self.0.len() >= MOST_CALLS {
                    self.0.remove(0);
                }
                self.0.push(RungCall { phone: *phone, call: going_on, since: now });
            }
        }
    }

    /// `phone` says call `id` is over: whether a call ended with it. Not one that's over
    /// already, nor one that rings on under another ID.
    fn ended(&mut self, phone: &DeviceId, id: &str) -> bool {
        let Some(place) = self.0.iter().position(|r| r.phone == *phone && r.call.id == id) else {
            return false;
        };
        let over = self.0.remove(place).call;
        over.state != "ringing"
            || !self.0.iter().any(|r| {
                r.phone == *phone && r.call.state == "ringing" && over.app.is_none() && r.call.app.is_none()
            })
    }

    fn forget(&mut self, phone: &DeviceId) {
        self.0.retain(|r| r.phone != *phone);
    }
}

/// Whether two calls a phone reports as ringing under two IDs are one: its app restarted while
/// it rang, say. A phone has one call of its own ringing at a time.
fn same_ring(a: &CallState, b: &CallState) -> bool {
    a.app.is_none() && b.app.is_none() && a.number.is_some() && a.number == b.number
}

#[cfg(not(test))]
static RUNG: Mutex<Rung> = Mutex::new(Rung::new());

fn rung<T>(f: impl FnOnce(&mut Rung) -> T) -> T {
    // Tests run side by side: each has its own.
    #[cfg(test)]
    {
        RUNG.with(|r| f(&mut r.borrow_mut()))
    }
    #[cfg(not(test))]
    {
        f(&mut RUNG.lock().unwrap_or_else(|e| e.into_inner()))
    }
}

/// Hooks into the main `NodeEvent` loop to fire triggers on call and battery
/// transitions (links come through [`on_link_change`]).
pub fn on_event(event: &NodeEvent) {
    match event {
        NodeEvent::Call { device, call } => match call.state.as_str() {
            // Not forgotten when the phone disconnects: it may come back while it still rings.
            "ringing" if rung(|r| r.rings(device, call, Instant::now())) => {
                fire_trigger(TRIGGER_CALL_RINGING, device);
            }
            "active" => rung(|r| r.answered(device, call, Instant::now())),
            "ended" if rung(|r| r.ended(device, &call.id)) => fire_trigger(TRIGGER_CALL_ENDED, device),
            _ => {}
        },
        NodeEvent::DeviceRemoved(device) => {
            waiting(|w| w.forget(device));
            rung(|r| r.forget(device));
        }
        NodeEvent::PhoneWalked { device, away } => on_phone_walked(device, *away),
        NodeEvent::Battery { device, battery } => {
            let prev = battery_history()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(*device, (battery.level, battery.charging));
            let was_low = prev.is_some_and(|(lvl, chg)| lvl <= 20 && !chg);
            // The first report only sets the scene: it's not a phone that was
            // just plugged in.
            let was_charging = prev.is_none_or(|(_, chg)| chg);
            if battery.level <= 20 && !battery.charging && !was_low {
                fire_trigger(TRIGGER_BATTERY_LOW, device);
            }
            if battery.charging && !was_charging {
                fire_trigger(TRIGGER_CHARGING_STARTED, device);
            }
        }
        _ => {}
    }
}

// The triggers fired on this thread, the devices that are PCs, and what waits (tests).
#[cfg(test)]
thread_local! {
    static WAITING: std::cell::RefCell<Waiting> = const { std::cell::RefCell::new(Waiting::new()) };
    static RUNG: std::cell::RefCell<Rung> = const { std::cell::RefCell::new(Rung::new()) };
    static PCS: std::cell::RefCell<Vec<DeviceId>> = const { std::cell::RefCell::new(Vec::new()) };
    static FIRED: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::link_change::LinkTracker;
    use nectarlink_core::{ConnectionPath, LinkState};

    const PHONE: DeviceId = DeviceId([7; 32]);
    const OTHER: DeviceId = DeviceId([8; 32]);

    #[test]
    fn a_rule_for_one_phone_ignores_the_others() {
        let mut own = rule(TRIGGER_PHONE_DISCONNECTED, ACTION_LOCK_PC);
        own.device = Some(PHONE.to_string());
        let any = rule(TRIGGER_PHONE_DISCONNECTED, ACTION_PAUSE_PC_MEDIA);
        let rules = [own.clone(), any.clone()];
        assert_eq!(matching_rules(&rules, TRIGGER_PHONE_DISCONNECTED, &PHONE), [&own, &any]);
        assert_eq!(matching_rules(&rules, TRIGGER_PHONE_DISCONNECTED, &OTHER), [&any]);

        let mut walks = own;
        walks.trigger = TRIGGER_PHONE_MOVED_AWAY.into();
        assert!(wants_walk_away(&[walks]), "that phone still has to judge");
    }

    #[test]
    fn another_pc_never_fires_a_phone_trigger() {
        FIRED.with(|f| f.borrow_mut().clear());
        PCS.with(|pcs| pcs.borrow_mut().push(OTHER));
        on_link_change(&OTHER, LinkChange::Connected);
        on_link_change(&OTHER, LinkChange::Disconnected);
        on_event(&NodeEvent::PhoneWalked { device: OTHER, away: true });
        assert!(FIRED.with(|f| f.borrow().is_empty()));
        settle(&OTHER, waiting(|w| w.last));
        assert!(FIRED.with(|f| f.borrow().is_empty()));
        on_link_change(&PHONE, LinkChange::Disconnected);
        settle(&PHONE, waiting(|w| w.last));
        assert_eq!(FIRED.with(|f| f.borrow().clone()), [TRIGGER_PHONE_DISCONNECTED]);
        PCS.with(|pcs| pcs.borrow_mut().clear());
    }

    /// A device that says it sleeps leaves whenever its app isn't open. This PC
    /// tells such devices it knows that (`presence.knows-sleep`), so it must:
    /// an iPhone pairs with no PC that doesn't.
    #[test]
    fn a_phone_that_sleeps_runs_no_rule_by_coming_or_going() {
        let listed: serde_json::Value =
            serde_json::from_str(include_str!("../../../docs/protocol/capabilities.json")).unwrap();
        let knows = listed["capabilities"]
            .as_array()
            .unwrap()
            .iter()
            .find(|cap| cap["id"] == nectarlink_protocol::capabilities::PRESENCE_KNOWS_SLEEP);
        let sent_by = knows.expect("a PC says that it knows")["sent_by"].as_array().unwrap();
        for pc in ["pc/windows", "pc/linux", "pc/macos"] {
            assert!(sent_by.iter().any(|sender| sender == pc), "{pc}");
        }

        FIRED.with(|f| f.borrow_mut().clear());
        waiting(|w| *w = Waiting::new());
        crate::sleepers::SLEEPERS.with(|s| s.borrow_mut().push(PHONE));
        for _ in 0..3 {
            on_link_change(&PHONE, LinkChange::Connected);
            on_link_change(&PHONE, LinkChange::Disconnected);
            settle(&PHONE, waiting(|w| w.last));
        }
        assert!(FIRED.with(|f| f.borrow().is_empty()));
        // What it says itself still counts: a call, its battery.
        fire_trigger(TRIGGER_CALL_ENDED, &PHONE);
        assert_eq!(FIRED.with(|f| f.borrow().clone()), [TRIGGER_CALL_ENDED]);
        crate::sleepers::SLEEPERS.with(|s| s.borrow_mut().clear());
    }

    #[test]
    fn rules_saved_before_they_had_a_phone_are_for_any() {
        let old = r#"{"id":"a","name":"n","enabled":true,"trigger":"call_ringing","actionKind":"lock_pc"}"#;
        let old: AutomationRule = serde_json::from_str(old).unwrap();
        assert_eq!(old.device, None);
        assert!(!serde_json::to_string(&old).unwrap().contains("device"));
    }

    #[test]
    fn an_adb_command_is_said_to_run_only_once_it_does() {
        assert!(!done_at_once(ACTION_ADB_COMMAND));
        assert!([ACTION_LOCK_PC, ACTION_RUN_COMMAND, ACTION_DECK_TILE].into_iter().all(done_at_once));
    }

    #[test]
    fn deck_tile_uses_the_settings_label() {
        assert_eq!(action_label(ACTION_DECK_TILE), crate::i18n::translate("SettingsPage", "Run Deck tile"));
    }

    /// The triggers a run of links for one phone fires, as dispatch hands them on.
    fn fired_by(links: &[(LinkState, Option<u64>)]) -> Vec<String> {
        FIRED.with(|f| f.borrow_mut().clear());
        waiting(|w| *w = Waiting::new());
        let mut tracker = LinkTracker::default();
        for (link, session) in links {
            let change = tracker.observe(PHONE, link, *session, false);
            if change != LinkChange::RoundTrip {
                on_link_change(&PHONE, change);
            }
        }
        FIRED.with(|f| f.borrow().clone())
    }

    fn lan(rtt_ms: u32) -> LinkState {
        LinkState::Online { path: ConnectionPath::Lan, rtt_ms }
    }

    fn rule(trigger: &str, action: &str) -> AutomationRule {
        AutomationRule {
            id: "r".into(),
            name: "rule".into(),
            enabled: true,
            trigger: trigger.into(),
            action_kind: action.into(),
            action_arg: String::new(),
            device: None,
        }
    }

    #[test]
    fn moves_fire_only_from_the_phones_confirmed_word() {
        FIRED.with(|f| f.borrow_mut().clear());
        let device = DeviceId([7; 32]);
        // Can't-tell and near-again updates are only `Proximity` events.
        on_event(&NodeEvent::Proximity { device, view: None });
        assert!(FIRED.with(|f| f.borrow().is_empty()));
        on_event(&NodeEvent::PhoneWalked { device, away: true });
        on_event(&NodeEvent::PhoneWalked { device, away: false });
        assert_eq!(FIRED.with(|f| f.borrow().clone()), [TRIGGER_PHONE_MOVED_AWAY, TRIGGER_PHONE_CAME_BACK]);
    }

    fn call(id: &str, state: &str, number: Option<&str>) -> CallState {
        CallState {
            id: id.into(),
            state: state.into(),
            incoming: true,
            number: number.map(Into::into),
            name: None,
            photo: None,
            missed: false,
            since: None,
            controls: None,
            app: None,
            quiet: None,
            silenced: false,
        }
    }

    /// How many times "When phone rings" runs for these reports.
    fn rings(calls: &[CallState]) -> usize {
        rung(|r| *r = Rung::new());
        FIRED.with(|f| f.borrow_mut().clear());
        for call in calls {
            on_event(&NodeEvent::Call { device: PHONE, call: call.clone() });
        }
        FIRED.with(|f| f.borrow().iter().filter(|t| *t == TRIGGER_CALL_RINGING).count())
    }

    #[test]
    fn a_rule_runs_at_most_once_in_a_few_seconds_for_a_phone() {
        let mut runs = LastRuns::default();
        let now = Instant::now();
        assert!(runs.may_run("a", &PHONE, now));
        assert!(!runs.may_run("a", &PHONE, now + Duration::from_secs(4)));
        assert!(runs.may_run("b", &PHONE, now), "another rule");
        assert!(runs.may_run("a", &OTHER, now), "another phone");
        // Held back again and again, it still gets its turn: counted from the last run.
        assert!(runs.may_run("a", &PHONE, now + Duration::from_secs(5)));
        assert!(runs.tells(now) && !runs.tells(now + Duration::from_secs(59)));
        assert!(runs.tells(now + Duration::from_secs(60)));
    }

    #[test]
    fn a_ringing_call_runs_its_rules_once() {
        let sam = Some("+12125550100");
        let ada = Some("+13125550100");
        // Without its number, with it, and with the ringer silenced.
        let silenced = CallState { silenced: true, ..call("1", "ringing", sam) };
        let first = [call("1", "ringing", None), call("1", "ringing", sam), silenced];
        assert_eq!(rings(&first), 1);

        // The next call is another one, also with an ID used before.
        let ended = call("1", "ended", sam);
        assert_eq!(rings(&[first[1].clone(), ended.clone(), call("2", "ringing", sam)]), 2);
        assert_eq!(rings(&[first[1].clone(), ended, call("1", "ringing", sam)]), 2);

        // A second call while the first goes on, and an app's beside a phone call.
        let app = CallState { app: Some("Chat".into()), ..call("app:1", "ringing", None) };
        let answered = call("1", "active", sam);
        assert_eq!(rings(&[first[1].clone(), answered.clone(), call("2", "ringing", ada)]), 2);
        assert_eq!(rings(&[first[1].clone(), answered, call("2", "ringing", sam)]), 2);
        let both = [first[1].clone(), app.clone(), first[1].clone(), app];
        assert_eq!(rings(&both), 2);

        // A phone whose app restarted while it rang gives the call another ID.
        assert_eq!(rings(&[first[1].clone(), call("9", "ringing", sam)]), 1);
        assert_eq!(rings(&[first[1].clone(), call("9", "ringing", ada)]), 2);
    }

    /// The triggers these reports fire.
    fn fired(calls: &[CallState]) -> Vec<String> {
        rings(calls);
        FIRED.with(|f| f.borrow().clone())
    }

    #[test]
    fn a_call_that_ended_runs_its_rules_once() {
        let sam = Some("+12125550100");
        let (rang, on, over) = (TRIGGER_CALL_RINGING, TRIGGER_CALL_ENDED, call("1", "ended", sam));
        assert_eq!(fired(&[call("1", "ringing", sam), over.clone(), over.clone()]), [rang, on]);
        // Dialed, or going on before this PC heard of it.
        assert_eq!(fired(&[call("1", "active", sam), over.clone(), over.clone()]), [on]);
        assert!(fired(std::slice::from_ref(&over)).is_empty(), "nobody knew of it");
        // Beside another that rings.
        let app = CallState { app: Some("Chat".into()), ..call("app:1", "ringing", None) };
        assert_eq!(fired(&[call("1", "active", sam), app, over]), [rang, on]);
    }

    /// As the core tells of it: the call that's there, then the end of the one with the old ID.
    #[test]
    fn a_phone_whose_app_restarted_in_a_call_still_has_one_call() {
        let sam = Some("+12125550100");
        let (rang, ended) = (TRIGGER_CALL_RINGING, TRIGGER_CALL_ENDED);
        let start = [call("1", "ringing", sam), call("9", "ringing", sam), call("1", "ended", sam)];
        assert_eq!(fired(&start), [rang]);
        let then = [&start[..], &[call("9", "active", sam), call("9", "ended", sam)]].concat();
        assert_eq!(fired(&then), [rang, ended]);
        // Answered meanwhile.
        let answered = [
            call("1", "ringing", sam),
            call("9", "active", sam),
            call("1", "ended", sam),
            call("9", "ended", sam),
        ];
        assert_eq!(fired(&answered), [rang, ended]);
    }

    #[test]
    fn a_reconnect_while_it_rings_is_the_same_call_and_another_phone_isnt() {
        let ringing = call("1", "ringing", Some("+12125550100"));
        assert_eq!(rings(std::slice::from_ref(&ringing)), 1);
        on_link_change(&PHONE, LinkChange::Disconnected);
        on_event(&NodeEvent::Call { device: PHONE, call: ringing.clone() });
        let count = || FIRED.with(|f| f.borrow().iter().filter(|t| *t == TRIGGER_CALL_RINGING).count());
        assert_eq!(count(), 1);
        on_event(&NodeEvent::Call { device: OTHER, call: ringing.clone() });
        assert_eq!(count(), 2);
        // An end that never came doesn't hold back that number's next call.
        let mut rung = Rung::new();
        let now = Instant::now();
        assert!(rung.rings(&PHONE, &ringing, now));
        let next = CallState { id: "2".into(), ..ringing };
        assert!(!rung.rings(&PHONE, &next, now + Duration::from_secs(5)));
        let mut rung = Rung::new();
        assert!(rung.rings(&PHONE, &call("1", "ringing", next.number.as_deref()), now));
        assert!(rung.rings(&PHONE, &next, now + Duration::from_secs(120)));
        rung.forget(&PHONE);
        assert!(rung.rings(&PHONE, &next, now + Duration::from_secs(121)));
    }

    #[test]
    fn charging_starts_only_when_the_phone_is_plugged_in_while_connected() {
        FIRED.with(|f| f.borrow_mut().clear());
        let device = DeviceId([41; 32]);
        let report = |level, charging| {
            let battery = serde_json::json!({ "level": level, "charging": charging });
            let battery = serde_json::from_value(battery).unwrap();
            on_event(&NodeEvent::Battery { device, battery });
        };
        report(60, true);
        assert!(FIRED.with(|f| f.borrow().is_empty()), "it was on its charger when the app started");
        report(61, false);
        report(61, true);
        assert_eq!(FIRED.with(|f| f.borrow().clone()), [TRIGGER_CHARGING_STARTED]);
        assert!(!trigger_label(TRIGGER_CHARGING_STARTED).contains('_'));
    }

    #[test]
    fn the_editor_makes_only_rules_that_can_run() {
        let made = |json: &str| rule_from_editor(json, "auto-1".into());
        let rule = made(r#"{"trigger":"call_ended","actionKind":"unmute_pc","actionArg":""}"#).unwrap();
        assert_eq!((rule.id.as_str(), rule.enabled), ("auto-1", true));
        assert_eq!(
            (rule.trigger.as_str(), rule.action_kind.as_str()),
            (TRIGGER_CALL_ENDED, ACTION_UNMUTE_PC)
        );
        let command = made(r#"{"trigger":"phone_came_back","actionKind":"run_command","actionArg":"calc"}"#);
        let command = command.unwrap();
        assert_eq!((command.action_arg.as_str(), command.device), ("calc", None));
        let adb = made(r#"{"trigger":"phone_connected","actionKind":"adb_command","actionArg":"adb-1"}"#);
        assert_eq!(adb.unwrap().action_arg, "adb-1");
        assert_eq!(
            action_label(ACTION_ADB_COMMAND),
            crate::i18n::translate("SettingsPage", "Run adb command")
        );
        let one = made(r#"{"trigger":"phone_connected","actionKind":"lock_pc","device":"abc"}"#);
        assert_eq!(one.unwrap().device.as_deref(), Some("abc"), "for the phone it was made for");
        for nothing in [
            r#"{"trigger":"phone_came_back","actionKind":"run_command","actionArg":" "}"#,
            r#"{"trigger":"phone_came_back","actionKind":"deck_tile"}"#,
            r#"{"trigger":"phone_came_back","actionKind":"adb_command","actionArg":""}"#,
            r#"{"trigger":"full_moon","actionKind":"lock_pc"}"#,
            r#"{"trigger":"call_ended","actionKind":"dance"}"#,
            r#"{"actionKind":"lock_pc"}"#,
            "[]",
            "",
        ] {
            assert_eq!(made(nothing), None, "{nothing}");
        }
    }

    #[test]
    fn lock_pc_never_runs_right_after_someone_used_the_pc() {
        let away = rule(TRIGGER_PHONE_MOVED_AWAY, ACTION_LOCK_PC);
        let old = rule(TRIGGER_PHONE_WALKED_AWAY, ACTION_LOCK_PC);
        let gone = rule(TRIGGER_PHONE_DISCONNECTED, ACTION_LOCK_PC);
        for rule in [&away, &old, &gone] {
            assert_eq!(lock_step(rule, Some(true)), LockStep::LookAgain);
            assert_eq!(lock_step(rule, Some(false)), LockStep::Lock);
        }
        // Can't tell: a phone that moved away doesn't lock, one that's gone does.
        assert_eq!(lock_step(&away, None), LockStep::GiveUp);
        assert_eq!(lock_step(&old, None), LockStep::GiveUp);
        assert_eq!(lock_step(&gone, None), LockStep::Lock);
        assert_eq!(nectarlink_core::proximity::tuning::LOCK_INPUT_GUARD_MS, 10_000);
    }

    #[test]
    fn a_held_lock_ends_when_its_phone_is_back() {
        let gone = rule(TRIGGER_PHONE_DISCONNECTED, ACTION_LOCK_PC);
        let away = rule(TRIGGER_PHONE_MOVED_AWAY, ACTION_LOCK_PC);
        waiting(|w| *w = Waiting::new());
        let mark = waiting(|w| w.hold(&gone, PHONE));
        on_link_change(&OTHER, LinkChange::Connected);
        assert!(waiting(|w| w.holds(mark)), "another phone");
        on_link_change(&PHONE, LinkChange::Connected);
        assert!(!waiting(|w| w.holds(mark)));

        let mark = waiting(|w| w.hold(&away, PHONE));
        on_link_change(&PHONE, LinkChange::Connected);
        assert!(waiting(|w| w.holds(mark)), "online, and still away");
        on_event(&NodeEvent::PhoneWalked { device: PHONE, away: false });
        assert!(!waiting(|w| w.holds(mark)));

        // Fired again, the newest one counts; unpaired, none does.
        let first = waiting(|w| w.hold(&away, PHONE));
        let second = waiting(|w| w.hold(&away, PHONE));
        assert!(waiting(|w| !w.holds(first) && w.holds(second)));
        on_event(&NodeEvent::DeviceRemoved(PHONE));
        assert!(!waiting(|w| w.holds(second)));
    }

    #[test]
    fn what_waits_for_a_phone_to_disconnect() {
        let none = (false, Vec::new());
        assert_eq!(disconnect_waits(&[], false, false), none);
        // Alerts and clearing photos are for every phone.
        assert_eq!(disconnect_waits(&[], true, false), (true, Vec::new()));
        assert_eq!(disconnect_waits(&[], false, true), (true, Vec::new()));
        // A rule for one phone, whatever it does; for any phone; turned off; for something else.
        let mut own = rule(TRIGGER_PHONE_DISCONNECTED, ACTION_RUN_COMMAND);
        own.device = Some(PHONE.to_string());
        assert_eq!(disconnect_waits(std::slice::from_ref(&own), false, false), (false, vec![PHONE]));
        own.enabled = false;
        assert_eq!(disconnect_waits(&[own], false, false), none);
        let any = rule(TRIGGER_PHONE_DISCONNECTED, ACTION_LOCK_PC);
        assert_eq!(disconnect_waits(&[any], false, false), (true, Vec::new()));
        assert_eq!(disconnect_waits(&[rule(TRIGGER_PHONE_MOVED_AWAY, ACTION_LOCK_PC)], false, false), none);
    }

    #[test]
    fn a_moves_away_rule_asks_phones_to_judge_and_the_old_name_still_runs() {
        assert!(!wants_walk_away(&[rule(TRIGGER_PHONE_DISCONNECTED, ACTION_LOCK_PC)]));
        assert!(wants_walk_away(&[rule(TRIGGER_PHONE_CAME_BACK, ACTION_RUN_COMMAND)]));
        let mut off = rule(TRIGGER_PHONE_MOVED_AWAY, ACTION_LOCK_PC);
        off.enabled = false;
        assert!(!wants_walk_away(&[off]));
        let old = [rule(TRIGGER_PHONE_WALKED_AWAY, ACTION_LOCK_PC)];
        assert_eq!(matching_rules(&old, TRIGGER_PHONE_MOVED_AWAY, &PHONE).len(), 1);
        assert!(wants_walk_away(&old));
        assert_eq!(trigger_label(TRIGGER_PHONE_WALKED_AWAY), trigger_label(TRIGGER_PHONE_MOVED_AWAY));
    }

    #[test]
    fn round_trip_jitter_fires_nothing_after_the_connect() {
        // What the core sends on heartbeats whose round trip moved 5 ms or more.
        let links = [10, 40, 12, 30].map(|rtt| (lan(rtt), Some(1)));
        assert_eq!(fired_by(&links), [TRIGGER_PHONE_CONNECTED]);
    }

    #[test]
    fn a_short_drop_fires_nothing() {
        let offline = LinkState::Offline { last_seen: Some(1) };
        let links = [(lan(10), Some(1)), (offline, None), (lan(10), Some(2)), (lan(30), Some(2))];
        assert_eq!(fired_by(&links), [TRIGGER_PHONE_CONNECTED]);
        // The timer of that drop finds the phone back.
        settle(&PHONE, waiting(|w| w.last));
        assert_eq!(FIRED.with(|f| f.borrow().len()), 1);
    }

    #[test]
    fn a_phone_that_stays_gone_fires_once_each_way() {
        let offline = LinkState::Offline { last_seen: Some(1) };
        assert_eq!(fired_by(&[(lan(10), Some(1)), (offline, None)]), [TRIGGER_PHONE_CONNECTED]);
        let mark = waiting(|w| w.last);
        settle(&PHONE, mark);
        settle(&PHONE, mark);
        on_link_change(&PHONE, LinkChange::Connected);
        assert_eq!(
            FIRED.with(|f| f.borrow().clone()),
            [TRIGGER_PHONE_CONNECTED, TRIGGER_PHONE_DISCONNECTED, TRIGGER_PHONE_CONNECTED]
        );
    }

    #[test]
    fn a_replaced_session_fires_nothing_after_the_connect() {
        // The phone's app restarted: also when the round trip reads the same.
        let links = [(lan(10), Some(1)), (lan(16), Some(2)), (lan(16), Some(3))];
        assert_eq!(fired_by(&links), [TRIGGER_PHONE_CONNECTED]);
    }

    #[test]
    fn a_path_change_fires_nothing() {
        let relay = LinkState::Online { path: ConnectionPath::Relay, rtt_ms: 90 };
        let links = [(lan(10), Some(1)), (relay, Some(1)), (lan(10), Some(1))];
        assert_eq!(fired_by(&links), [TRIGGER_PHONE_CONNECTED]);
    }

    #[test]
    fn matching_rules_filters_by_trigger_and_enabled_flag() {
        let rules = vec![
            AutomationRule {
                id: "r1".into(),
                name: "Mute on call".into(),
                enabled: true,
                trigger: TRIGGER_CALL_RINGING.into(),
                action_kind: ACTION_MUTE_PC.into(),
                action_arg: String::new(),
                device: None,
            },
            AutomationRule {
                id: "r2".into(),
                name: "Disabled rule".into(),
                enabled: false,
                trigger: TRIGGER_CALL_RINGING.into(),
                action_kind: ACTION_PAUSE_PC_MEDIA.into(),
                action_arg: String::new(),
                device: None,
            },
            AutomationRule {
                id: "r3".into(),
                name: "Lock on disconnect".into(),
                enabled: true,
                trigger: TRIGGER_PHONE_DISCONNECTED.into(),
                action_kind: ACTION_LOCK_PC.into(),
                action_arg: String::new(),
                device: None,
            },
        ];

        let matched = matching_rules(&rules, TRIGGER_CALL_RINGING, &PHONE);
        assert_eq!(matched.len(), 1);
        assert_eq!(matched[0].id, "r1");

        let disconnect = matching_rules(&rules, TRIGGER_PHONE_DISCONNECTED, &PHONE);
        assert_eq!(disconnect.len(), 1);
        assert_eq!(disconnect[0].id, "r3");

        assert!(matching_rules(&rules, TRIGGER_BATTERY_LOW, &PHONE).is_empty());
    }

    #[test]
    fn automation_rule_round_trips_json() {
        let rule = AutomationRule {
            id: "auto_1".into(),
            name: "Run backup when charging".into(),
            enabled: true,
            trigger: TRIGGER_CHARGING_STARTED.into(),
            action_kind: ACTION_DECK_TILE.into(),
            action_arg: "tile_1".into(),
            device: None,
        };
        let json = serde_json::to_string(&rule).unwrap();
        let decoded: AutomationRule = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, rule);
    }
}
