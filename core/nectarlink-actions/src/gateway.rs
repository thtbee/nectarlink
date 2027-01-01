// SPDX-License-Identifier: MPL-2.0
//! The gateway: every agent request, from any channel, passes through
//! [`Gateway::invoke`] and nothing else reaches the node for an agent.
//!
//! In order: agent access on, the token, how often this agent calls at all,
//! the action, the scope, read-only, the arguments, the device and its
//! permission, the action's own rate limit, the user's confirmation, then the
//! handler. Each call leaves an activity row, also one that was cut off;
//! refused ones past the first few in a minute share one.
//!
//! What a tool does over the local automation API comes through [`Gateway::api`]:
//! the same checks and the same row, and then the app does it.

use std::{
    collections::{BTreeSet, HashMap},
    path::PathBuf,
    sync::{Arc, Mutex, RwLock},
    time::{Duration, Instant},
};

use nectarlink_core::{DeckAction, DeviceId, Node};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use tokio::{sync::watch, time::Instant as TokioInstant};

use crate::{
    ask::{self, Shown},
    check,
    deck::{DeckTile, TileEffects},
    def::{Access, ActionDef, ConfirmRule, Grant, Scope, Target},
    error::{ActionError, Code},
    events::EventLog,
    folders::{self, Sending},
    host::{ActionHost, ConfirmRequest, Decision},
    island::{self, ISLAND_STATUS},
    ratelimit::{RateLimiter, Refusal, Refusals},
    registry,
    store::{API_CLIENT, Activity, Client, Store, now},
    untrusted,
};

/// How long a call waits for the user before answering "pending".
pub const CONFIRM_WAIT: Duration = Duration::from_secs(45);
/// How long a confirmation stays open in the window.
pub const CONFIRM_EXPIRES_S: u64 = 120;
/// How long a handler may run.
pub const RUN_TIMEOUT: Duration = Duration::from_secs(60);
/// Denials in this window pause the client.
const DENIAL_WINDOW: Duration = Duration::from_secs(600);
const DENIALS_TO_PAUSE: usize = 3;

/// The action that presses a Deck tile, which the gateway checks tile by tile.
const DECK_RUN: &str = "deck.run";

/// The action that waits for events, holding its connection meanwhile.
const EVENTS_WAIT: &str = "events.wait";
/// How many calls of it one agent may have at a time.
const WAITS_AT_ONCE: usize = 4;
/// How many requests of one agent may wait for the user at a time.
const ASKED_AT_ONCE: usize = 3;

/// The action that sends files, which the folders the user chose are the answer for.
const FILES_SEND: &str = "files.send";
/// What the user can do about files that are asked about.
const CHOOSE_FOLDERS: &str = "Approve it in the NectarLink window. To send from a folder without being asked, add it in NectarLink: Settings > AI agents.";

/// The permission `pc.power` needs, which a tile that shuts the PC down needs too.
pub const POWER_GRANT: Grant = Grant { scope: Scope::PcActions, access: Access::Write };

/// What the user can always allow the local automation API, beside what agents can be.
const API_REMEMBERS: [&str; 2] = ["link.open", "call.control"];

/// Actions that wait for a device that's away instead of failing.
const WAIT_FOR_DEVICE: [&str; 3] = ["files.send", "link.open", "pc.wake"];

/// What a call acts on, for an action the user is asked about.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Review {
    /// Ask every time, whatever the action's rule and "Always allow" say.
    always_ask: bool,
    /// The confirmation window's lines.
    shown: Shown,
    /// The files it sends from this PC, for an action that does.
    sending: Option<Sending>,
    /// What "Always allow" is kept as, when not the action as a whole.
    remember_as: Option<String>,
}

impl Review {
    /// Whether files would go from outside the folders the user chose.
    fn outside(&self) -> bool {
        self.sending.as_ref().is_some_and(|s| s.outside)
    }

    /// Whether what the user approved, or didn't need to, is still what `now`
    /// finds. A folder added meanwhile changes nothing; one taken off the list
    /// does, unless the user was asked about these files.
    fn holds_for(&self, now: &Review) -> bool {
        let paths = |r: &Review| r.sending.as_ref().map(|s| s.paths.clone());
        self.always_ask == now.always_ask
            && self.shown == now.shown
            && paths(self) == paths(now)
            && (self.outside() || !now.outside())
    }
}

/// Whose call it is.
#[derive(Clone, Copy)]
enum Who<'a> {
    /// The agent with this token.
    Agent(&'a str),
    /// A tool that uses the local automation API, which checked its token.
    Api,
}

/// Leave for one act of the local automation API. The app does it and says how it went, for
/// the activity log; dropped without that, it's logged as cut off.
#[derive(Debug)]
pub struct Permit<'a> {
    record: Record<'a>,
    /// The arguments as the user was shown them: these are what's sent.
    pub args: Value,
    /// The files that may go, resolved ([`folders::outgoing`]).
    pub files: Vec<PathBuf>,
}

impl Permit<'_> {
    pub fn done(mut self, worked: bool) {
        let outcome =
            if worked { Ok(Value::Null) } else { Err(ActionError::internal("It couldn't be done.")) };
        self.record.close(&outcome);
    }

    /// Nothing was done, as something that goes with it still waits for the user. Their yes to
    /// this stays good for the same request a while longer, so they aren't asked twice.
    pub fn waits(mut self) {
        if let Some((id, mut approved)) = self.record.approved.take() {
            approved.expires = TokioInstant::now() + Duration::from_secs(CONFIRM_EXPIRES_S);
            lock(&self.record.gateway.pending).insert(id, approved);
        }
        self.record.close(&Err(ActionError::new(
            Code::ConfirmationPending,
            "It waits for the user's other answer.",
        )));
    }
}

/// When the user is asked about `def`. A person sits at many of the API's tools, with a button
/// for one link or one ringing call, so for those the first yes can count for good.
fn rule_for(client: &Client, def: &ActionDef) -> ConfirmRule {
    if client.is_api() && API_REMEMBERS.contains(&def.id) { ConfirmRule::FirstUse } else { def.confirm }
}

/// Who is calling, and over what.
#[derive(Debug, Clone)]
pub struct Caller {
    pub token: String,
    /// `mcp-stdio`, `cli` or `http`.
    pub channel: String,
}

/// What a handler gets.
#[derive(Debug, Clone)]
pub struct Ctx {
    node: Option<Arc<Node>>,
    pub host: Arc<dyn ActionHost>,
    /// The device the call is for, when the action takes one.
    pub device: Option<DeviceId>,
    /// The client may see one-time codes and sensitive notifications.
    pub show_codes: bool,
    /// What the client may do, for actions that cover several areas.
    pub grants: BTreeSet<Grant>,
    /// The devices the client may use, `None` for all.
    pub devices: Option<BTreeSet<String>>,
    pub events: Arc<EventLog>,
    /// The files this call was let through with, resolved.
    sending: Option<Vec<PathBuf>>,
}

impl Ctx {
    /// For tests and other hosts: a context with no node, every device and
    /// the given grants.
    pub fn for_test(host: Arc<dyn ActionHost>, device: Option<DeviceId>, grants: BTreeSet<Grant>) -> Ctx {
        Ctx {
            node: None,
            host,
            device,
            show_codes: false,
            grants,
            devices: None,
            events: Arc::new(EventLog::new()),
            sending: None,
        }
    }

    /// Whether `paths`, resolved just now, are the files the gateway let this
    /// call through with: a link may have been put in their place since.
    pub(crate) fn check_sending(&self, paths: &[PathBuf]) -> Result<(), ActionError> {
        if self.sending.as_deref() == Some(paths) { Ok(()) } else { Err(changed()) }
    }

    /// Whether the client holds `grant` (write includes read).
    pub fn holds(&self, grant: Grant) -> bool {
        self.grants
            .iter()
            .any(|g| g.scope == grant.scope && (g.access == grant.access || g.access == Access::Write))
    }

    /// Whether something from `device` may be shown to this client for
    /// `scope`: the client may use the device, and the device's own
    /// permission for it is on. For actions that list across devices.
    pub fn may_see(&self, device: DeviceId, scope: Scope) -> bool {
        device_visible(self.node.as_deref(), self.devices.as_ref(), device, scope)
    }

    pub fn node(&self) -> Result<&Arc<Node>, ActionError> {
        self.node.as_ref().ok_or_else(not_ready)
    }

    pub fn device(&self) -> Result<DeviceId, ActionError> {
        self.device.ok_or_else(|| ActionError::invalid("This action needs a device."))
    }
}

/// Settings the user changes in the app.
#[derive(Debug, Clone, Copy, Default)]
pub struct Switches {
    /// Agent access as a whole.
    pub enabled: bool,
    /// Every agent is read-only.
    pub read_only: bool,
}

type Waitlist = Arc<Mutex<HashMap<String, Pending>>>;

#[derive(Debug)]
struct Pending {
    client_id: String,
    action: &'static str,
    grant: Grant,
    device: Option<String>,
    args_hash: String,
    decision: watch::Receiver<Option<Decision>>,
    wait: Arc<Mutex<Wait>>,
    expires: TokioInstant,
}

/// Who waits for the answer to a confirmation.
#[derive(Debug, Default)]
struct Wait {
    calls: usize,
    answered: bool,
}

/// A call that waits for the answer; dropped, it doesn't any more.
struct Waiting {
    wait: Arc<Mutex<Wait>>,
    gave_up: bool,
}

impl Waiting {
    fn new(wait: Arc<Mutex<Wait>>) -> Waiting {
        lock(&wait).calls += 1;
        Waiting { wait, gave_up: false }
    }

    /// Stops waiting: whether the answer came at that very moment, and is this call's after all.
    fn give_up(&mut self) -> bool {
        let mut wait = lock(&self.wait);
        if !std::mem::replace(&mut self.gave_up, true) {
            wait.calls -= 1;
        }
        wait.answered
    }
}

impl Drop for Waiting {
    fn drop(&mut self) {
        self.give_up();
    }
}

/// When each client was last told no.
type Denials = Arc<Mutex<HashMap<String, Vec<Instant>>>>;

/// What an answer means from then on, done as soon as it comes: the window stays open longer
/// than a call waits, and the user's no, or the folder they chose, counts either way.
struct Answering {
    store: Arc<Store>,
    host: Arc<dyn ActionHost>,
    denials: Denials,
    client: Client,
    action: &'static str,
    /// The folder "Always from this folder" adds.
    offer: Option<PathBuf>,
    /// What "Always allow" is kept as, if it may be given.
    remember: Option<String>,
    /// The program a question about Nectar Island is about: either answer is kept for it.
    program: Option<String>,
    pending: Waitlist,
    wait: Arc<Mutex<Wait>>,
    /// Its row in the activity log, for an answer no call waits for.
    late: Activity,
    started: Instant,
}

impl Answering {
    /// Notes `answer`, then hands it to the calls that wait. An approval nobody waits for runs
    /// nothing: the agent has to come back for it.
    fn answered(self, answer: Decision, tx: &watch::Sender<Option<Decision>>) {
        let mut paused = false;
        let late = {
            let mut wait = lock(&self.wait);
            if let Some(program) = self.program.as_ref().filter(|_| answer != Decision::Expired)
                && let Err(e) = self.store.set_island_program(program, answer != Decision::Deny)
            {
                tracing::warn!(error = %e, "can't keep the answer about a program in Nectar Island");
            }
            match answer {
                Decision::AllowAlways => self.always(),
                Decision::Deny => paused = denied(&self.store, &self.denials, &self.client),
                Decision::Allow | Decision::Expired => {}
            }
            wait.answered = true;
            let _ = tx.send(Some(answer));
            wait.calls == 0
        };
        if paused {
            // The rest of what it asks could only be refused.
            withdraw(&self.pending, self.host.as_ref(), |p| p.client_id == self.client.id);
        }
        if late {
            self.log_late(answer);
        }
    }

    fn always(&self) {
        if let Some(folder) = &self.offer
            && let Err(e) = folders::add(&self.store, folder)
        {
            tracing::warn!(error = %e, "can't keep a folder agents may send from");
        }
        // The folder is all the window spoke of: an action with a question of its own still
        // asks it, the next time.
        if let Some(remember) = &self.remember {
            let _ = self.store.change_client(&self.client.id, |c| {
                // For a Deck tile that did something else before, only what it does now.
                if let Some((tile, _)) = remember.rsplit_once('.').filter(|_| self.action == DECK_RUN) {
                    c.remembered.retain(|kept| !kept.starts_with(&format!("{tile}.")));
                }
                c.remembered.insert(remember.clone());
            });
        }
    }

    fn log_late(self, answer: Decision) {
        let (decision, error_code) = match answer {
            Decision::Allow | Decision::AllowAlways => ("confirm_late", None),
            Decision::Deny => (decision_of(Code::ConfirmDenied), Some(Code::ConfirmDenied.as_str())),
            Decision::Expired => return,
        };
        // Removed since: its rows went with it.
        if !matches!(self.store.client(&self.client.id), Ok(Some(_))) {
            return;
        }
        let row = Activity {
            ts: now(),
            decision: decision.into(),
            confirm: "pc".into(),
            error_code,
            duration_ms: self.started.elapsed().as_millis() as i64,
            ..self.late
        };
        if let Err(e) = self.store.log_call(&row) {
            tracing::warn!(error = %e, "agent activity not saved");
        }
        self.host.agent_called();
        // A program of the Island needs no second yes: its next status shows.
        if answer != Decision::Deny && self.program.is_none() {
            self.host.allowed_late(&self.client.display_name);
        }
    }
}

/// Takes the requests `which` names off the user's screen, unanswered: they end as if nobody
/// had approved them.
fn withdraw(pending: &Waitlist, host: &dyn ActionHost, which: impl Fn(&Pending) -> bool) {
    let ids: Vec<String> = lock(pending)
        .iter()
        .filter(|(_, p)| p.decision.borrow().is_none() && which(p))
        .map(|(id, _)| id.clone())
        .collect();
    if !ids.is_empty() {
        host.withdraw(&ids);
    }
}

/// What "Always allow" for one of the Deck's tiles is kept as: for that tile, and for what it
/// does now.
fn tile_remembered_as(id: &str, tile: &DeckTile) -> String {
    let short = |v: Value| args_hash(DECK_RUN, &v)[..16].to_owned();
    let does = serde_json::to_value(&tile.action).unwrap_or_default();
    format!("{DECK_RUN}#{}.{}", short(json!(id)), short(json!([id, does])))
}

/// One of an agent's calls that wait for events; dropped, it doesn't any more.
struct EventsWait<'a> {
    waits: &'a Mutex<HashMap<String, usize>>,
    client: String,
}

impl Drop for EventsWait<'_> {
    fn drop(&mut self) {
        let mut waits = lock(self.waits);
        if let Some(count) = waits.get_mut(&self.client) {
            *count -= 1;
            if *count == 0 {
                waits.remove(&self.client);
            }
        }
    }
}

/// Counts a denial; three in ten minutes pause the client, or for the local automation API
/// what asks the user. Whether that happened now.
fn denied(store: &Store, denials: &Denials, client: &Client) -> bool {
    let now = Instant::now();
    let mut denials = lock(denials);
    let list = denials.entry(client.id.clone()).or_default();
    list.retain(|t| now.duration_since(*t) < DENIAL_WINDOW);
    list.push(now);
    if list.len() >= DENIALS_TO_PAUSE {
        list.clear();
        if let Ok(Some(c)) = store.change_client(&client.id, |c| {
            if c.is_api() {
                c.asks_paused = true;
            } else {
                c.paused = true;
            }
        }) {
            tracing::warn!(client = %c.label, "agent paused after repeated denials");
            return true;
        }
    }
    false
}

#[derive(Debug)]
pub struct Gateway {
    node: RwLock<Option<Arc<Node>>>,
    host: Arc<dyn ActionHost>,
    store: Arc<Store>,
    switches: RwLock<Switches>,
    limits: Mutex<RateLimiter>,
    refusals: Arc<Mutex<Refusals>>,
    pending: Waitlist,
    denials: Denials,
    /// The calls each agent has waiting for events.
    waits: Mutex<HashMap<String, usize>>,
    actions: &'static [ActionDef],
    events: Arc<EventLog>,
    run_timeout: Duration,
}

impl Gateway {
    pub fn new(host: Arc<dyn ActionHost>, store: Arc<Store>) -> Gateway {
        Gateway::with_actions(host, store, registry::all())
    }

    /// With a given action list (tests).
    pub fn with_actions(
        host: Arc<dyn ActionHost>,
        store: Arc<Store>,
        actions: &'static [ActionDef],
    ) -> Gateway {
        Gateway {
            node: RwLock::new(None),
            host,
            store,
            switches: RwLock::new(Switches::default()),
            limits: Mutex::new(RateLimiter::default()),
            refusals: Arc::new(Mutex::new(Refusals::default())),
            pending: Waitlist::default(),
            denials: Denials::default(),
            waits: Mutex::new(HashMap::new()),
            actions,
            events: Arc::new(EventLog::new()),
            run_timeout: RUN_TIMEOUT,
        }
    }

    /// Sets how long an action handler may run before timing out (tests).
    pub fn with_run_timeout(mut self, timeout: Duration) -> Gateway {
        self.run_timeout = timeout;
        self
    }

    /// The node, once the app has started it.
    pub fn set_node(&self, node: Option<Arc<Node>>) {
        *self.node.write().unwrap_or_else(|e| e.into_inner()) = node;
    }

    pub fn set_switches(&self, switches: Switches) {
        *self.switches.write().unwrap_or_else(|e| e.into_inner()) = switches;
        // The local automation API has a switch of its own.
        let agents = |p: &Pending| p.client_id != API_CLIENT;
        if !switches.enabled {
            withdraw(&self.pending, self.host.as_ref(), agents);
            lock(&self.pending).retain(|_, p| !agents(p));
        } else if switches.read_only {
            withdraw(&self.pending, self.host.as_ref(), |p| agents(p) && p.grant.access == Access::Write);
        }
    }

    /// The local automation API was turned off: what its tools asked is off the screen.
    pub fn api_off(&self) {
        withdraw(&self.pending, self.host.as_ref(), |p| p.client_id == API_CLIENT);
        lock(&self.pending).retain(|_, p| p.client_id != API_CLIENT);
    }

    /// The user changed, paused or removed the agent `id`: what it may no longer do isn't
    /// asked about any more.
    pub fn client_changed(&self, id: &str) {
        let client = self.store.client(id).ok().flatten();
        let may = |p: &Pending| {
            client.as_ref().is_some_and(|c| {
                let device = c.devices.as_ref().zip(p.device.as_ref());
                !c.paused && c.holds(p.grant) && device.is_none_or(|(may, device)| may.contains(device))
            })
        };
        withdraw(&self.pending, self.host.as_ref(), |p| p.client_id == id && !may(p));
    }

    pub fn switches(&self) -> Switches {
        *self.switches.read().unwrap_or_else(|e| e.into_inner())
    }

    pub fn store(&self) -> &Arc<Store> {
        &self.store
    }

    /// Where the app feeds core events for `events.wait`.
    pub fn events(&self) -> &Arc<EventLog> {
        &self.events
    }

    /// The actions a client may see: its scopes, not hidden by read-only.
    pub fn visible(&self, client: &Client) -> Vec<&'static ActionDef> {
        let read_only = self.switches().read_only;
        self.actions
            .iter()
            .filter(|a| client.holds(a.grant()))
            .filter(|a| !(read_only && a.access == Access::Write))
            .collect()
    }

    /// The client a token belongs to, if agent access is on and it's not paused.
    pub fn authenticate(&self, token: &str) -> Result<Client, ActionError> {
        if !self.switches().enabled {
            return Err(access_off());
        }
        let client = self
            .store
            .client_by_token(token)
            .map_err(|e| ActionError::internal(e.to_string()))?
            .ok_or_else(unknown_agent)?;
        not_paused(client)
    }

    /// Who calls, if they may call at all.
    fn who(&self, who: Who<'_>) -> Result<Client, ActionError> {
        match who {
            Who::Agent(token) => self.authenticate(token),
            Who::Api if !self.host.api_on() => {
                Err(ActionError::new(Code::Denied, "The local automation API is turned off in NectarLink."))
            }
            Who::Api => {
                not_paused(self.store.api_client().map_err(|e| ActionError::internal(e.to_string()))?)
            }
        }
    }

    /// Asks leave for something a tool wants to do over the local automation API: the same
    /// checks, questions and log as for an agent. The app, which knows the API's own answers and
    /// limits, then does it. `args` are the action's, with the device by its full ID.
    pub async fn api(&self, action: &str, args: Value) -> Result<Permit<'_>, ActionError> {
        let started = Instant::now();
        let client = self.who(Who::Api)?;
        let def = registry::for_api(action)
            .ok_or_else(|| ActionError::new(Code::UnknownAction, format!("There's no action {action:?}.")))?;
        let mut record = Record {
            gateway: self,
            client: client.clone(),
            channel: "api",
            action: def.id.to_owned(),
            device: None,
            summary: summarize(&args),
            confirm: "none",
            approved: None,
            started,
            reached: false,
            open: true,
        };
        let args = check::as_sent(def.id, args);
        match self.clear(Who::Api, &client, def, args, None, &mut record).await {
            Ok((ctx, args)) => Ok(Permit { record, args, files: ctx.sending.unwrap_or_default() }),
            Err(e) => {
                record.close(&Err(e.clone()));
                Err(e)
            }
        }
    }

    /// Whether `program` ([`island::name`]) may show a status in Nectar Island: the name it's kept
    /// by. The user is asked once for each program, and may turn it on or off later. What it then
    /// shows isn't logged: a status can change every second.
    pub async fn island(&self, program: &str) -> Result<String, ActionError> {
        self.who(Who::Api)?;
        let kept = || self.store.island_program(program).map_err(|e| ActionError::internal(e.to_string()));
        if kept()?.is_none() {
            let known = self.store.island_programs().map_err(|e| ActionError::internal(e.to_string()))?;
            if known.len() >= island::MAX_PROGRAMS {
                return Err(ActionError::new(
                    Code::RateLimited,
                    "Too many programs have asked already. The user can remove some in NectarLink.",
                )
                .user_action(island::SETTINGS));
            }
            self.api(ISLAND_STATUS, json!({ "program": program })).await?.done(true);
        }
        match kept()? {
            Some(kept) if kept.allowed => Ok(kept.name),
            _ => Err(ActionError::new(Code::Denied, "The user turned this program off for Nectar Island.")
                .user_action(island::SETTINGS)),
        }
    }

    /// Shows the agent `who` that this is NectarLink on `port` ([`crate::hello`]).
    pub fn hello(&self, who: &str, nonce: &str, port: u16) -> Result<String, ActionError> {
        if !self.switches().enabled {
            return Err(access_off());
        }
        let hash = self
            .store
            .token_hash_of(who)
            .map_err(|e| ActionError::internal(e.to_string()))?
            .ok_or_else(unknown_agent)?;
        crate::hello::proof(&hash, nonce, port).ok_or_else(|| ActionError::invalid("That isn't a nonce."))
    }

    /// Runs one action for a caller. The result is the action's output, or
    /// an error every channel turns into the same JSON.
    pub async fn invoke(&self, caller: &Caller, action_id: &str, args: Value) -> Result<Value, ActionError> {
        let started = Instant::now();
        let client = self.authenticate(&caller.token)?;
        let mut args = match args {
            Value::Null => Value::Object(Map::new()),
            Value::Object(m) => Value::Object(m),
            _ => return Err(ActionError::invalid("Arguments must be a JSON object.")),
        };
        let confirmation_id = args
            .as_object_mut()
            .and_then(|m| m.remove("confirmation_id"))
            .and_then(|v| v.as_str().map(str::to_owned));
        let def = self.actions.iter().find(|a| a.id == action_id || a.tool_name() == action_id);
        let mut record = Record {
            gateway: self,
            client: client.clone(),
            channel: &caller.channel,
            action: def.map_or_else(|| untrusted::one_line(action_id, 60), |d| d.id.to_owned()),
            device: None,
            summary: if def.is_some() { summarize(&args) } else { String::new() },
            confirm: "none",
            approved: None,
            started,
            reached: false,
            open: true,
        };
        // Every call counts here, also one that is refused below.
        let allowed = lock(&self.limits).check_any(&client.id, Instant::now()).map_err(too_many);
        let outcome = match (allowed, def) {
            (Err(e), _) => Err(e),
            (Ok(()), None) => {
                Err(ActionError::new(Code::UnknownAction, format!("There's no action named {action_id:?}.")))
            }
            (Ok(()), Some(def)) => {
                let args = check::as_sent(def.id, args);
                self.run(&caller.token, &client, def, args, confirmation_id, &mut record).await
            }
        };
        record.close(&outcome);
        outcome
    }

    async fn run(
        &self,
        token: &str,
        client: &Client,
        def: &'static ActionDef,
        args: Value,
        confirmation_id: Option<String>,
        record: &mut Record<'_>,
    ) -> Result<Value, ActionError> {
        let (ctx, args) = self.clear(Who::Agent(token), client, def, args, confirmation_id, record).await?;
        let _waits = (def.id == EVENTS_WAIT).then(|| self.wait_for_events(&client.id)).transpose()?;
        let out = tokio::time::timeout(self.run_timeout, (def.run)(ctx, args))
            .await
            .map_err(|_| ActionError::new(Code::Timeout, "It took too long and was stopped."))??;
        Ok(wrap(def, out))
    }

    /// Every check on a call, and the user's answer when it needs one: what the action then
    /// runs with.
    async fn clear(
        &self,
        who: Who<'_>,
        client: &Client,
        def: &'static ActionDef,
        args: Value,
        confirmation_id: Option<String>,
        record: &mut Record<'_>,
    ) -> Result<(Ctx, Value), ActionError> {
        self.check_grant(client, def)?;
        // The API has its own, which its tools know.
        if def.access == Access::Write && !client.is_api() {
            check::limits(&(def.input)(), &args)?;
        }
        (def.check)(&args)?;
        let node = self.node.read().unwrap_or_else(|e| e.into_inner()).clone();
        let mut device_name = None;
        let named = args.get("device").and_then(Value::as_str).is_some_and(|d| !d.trim().is_empty());
        let device = match def.target {
            Target::None => None,
            Target::OptionalDevice if !named => None,
            Target::Device | Target::OptionalDevice => {
                let node = node.as_ref().ok_or_else(not_ready)?;
                let wanted = args.get("device").and_then(Value::as_str).map(str::to_owned);
                let (id, name) = resolve_device(node, client, wanted.as_deref())?;
                record.device = Some(name.clone());
                device_name = Some(name);
                check_toggle(node, id, def.scope)?;
                // Nobody is asked about something that can't happen now.
                if def.confirm != ConfirmRule::Never
                    && !WAIT_FOR_DEVICE.contains(&def.id)
                    && !is_online(node, id)?
                {
                    return Err(nectarlink_core::Error::Offline.into());
                }
                Some(id)
            }
        };
        let args = crate::ids::taken(def.id, args, device, node.as_deref(), self.host.as_ref());
        let review = self.review(client, def, &args, device, node.as_deref())?;
        record.reached = true;
        let asked = Asked {
            args: &args,
            device,
            device_name: device_name.as_deref(),
            node: node.as_deref(),
            row: record.row("confirm_pending".into(), None),
            started: record.started,
        };
        let confirmed = self.confirm(client, def, asked, review.as_ref(), confirmation_id).await;
        if confirmed.as_ref().is_err_and(|e| matches!(e.code, Code::ClientPaused | Code::RateLimited)) {
            // Nobody was asked: however often a tool tries, it can't fill the log.
            record.reached = false;
        }
        (record.confirm, record.approved) = confirmed?;
        // Access can change while the user is deciding: turning agent access
        // off, removing or pausing the agent, a new key, narrower scopes or
        // devices, read-only mode, or the device's own permission must win
        // over an approval that was already open.
        let current = self.who(who)?;
        if current.id != client.id {
            return Err(unknown_agent());
        }
        self.check_grant(&current, def)?;
        if let Some(id) = device {
            if current.devices.as_ref().is_some_and(|set| !set.contains(&id.to_string())) {
                return Err(ActionError::new(Code::DeviceNotAllowed, "This agent may not use this device."));
            }
            let node = node.as_ref().ok_or_else(not_ready)?;
            check_toggle(node, id, def.scope)?;
        }
        // The tile, the notification or the chat may have changed while the
        // window was open: what runs must still be what the user approved.
        // Check it with the access the agent has now, not the access it had
        // when the window opened.
        let mut sending = None;
        if let Some(review) = &review {
            let now = self.review(&current, def, &args, device, node.as_deref())?;
            sending = now.as_ref().and_then(|now| now.sending.as_ref()).map(|s| s.paths.clone());
            if !now.is_some_and(|now| review.holds_for(&now)) {
                return Err(changed());
            }
        }
        let ctx = Ctx {
            node,
            host: self.host.clone(),
            device,
            show_codes: current.holds(Grant::new(Scope::NotificationsSensitive, Access::Read)),
            grants: current.grants.clone(),
            devices: current.devices.clone(),
            events: self.events.clone(),
            sending,
        };
        Ok((ctx, args))
    }

    /// Counts one more call of `client`'s that waits for events: each holds a connection, and
    /// they're shared by all agents.
    fn wait_for_events(&self, client: &str) -> Result<EventsWait<'_>, ActionError> {
        let mut waits = lock(&self.waits);
        let count = waits.entry(client.to_owned()).or_default();
        if *count >= WAITS_AT_ONCE {
            return Err(ActionError::new(
                Code::RateLimited,
                format!("This agent already waits for events in {WAITS_AT_ONCE} calls. One is enough."),
            ));
        }
        *count += 1;
        Ok(EventsWait { waits: &self.waits, client: client.to_owned() })
    }

    /// Whether `client` holds what `def` needs, and isn't held back by
    /// read-only for a write.
    fn check_grant(&self, client: &Client, def: &ActionDef) -> Result<(), ActionError> {
        if !client.holds(def.grant()) {
            return Err(ActionError::new(
                Code::ScopeDenied,
                format!("This agent doesn't have the {} permission.", def.grant().to_text()),
            )
            .user_action(format!(
                "In NectarLink, Settings > AI agents, give this agent {} if you want it to do this.",
                def.grant().to_text()
            ))
            .details(json!({ "scope": def.grant().to_text() })));
        }
        if def.access == Access::Write && !client.is_api() && self.switches().read_only {
            return Err(ActionError::new(Code::ReadOnly, "Agents are read-only in NectarLink right now.")
                .user_action("Turn off read-only in NectarLink: Settings > AI agents."));
        }
        Ok(())
    }

    /// Looks at what the call acts on, for actions the user is asked about:
    /// whether the agent may touch it, and the window's lines for it. A Deck
    /// tile that runs a command or shuts the PC down is asked about every time
    /// and needs what doing that directly needs, and agents can't press a tile
    /// that restarts the PC.
    fn review(
        &self,
        client: &Client,
        def: &ActionDef,
        args: &Value,
        device: Option<DeviceId>,
        node: Option<&Node>,
    ) -> Result<Option<Review>, ActionError> {
        if def.confirm == ConfirmRule::Never {
            return Ok(None);
        }
        if matches!(def.id, "notification.dismiss" | "notification.action" | "notification.reply")
            && let Some(id) = device
            && let Some(key) = args.get("key").and_then(Value::as_str)
            && self.host.is_notification_hidden(id, key)
        {
            return Err(ActionError::new(Code::NotFound, "No notification with that key."));
        }
        if def.id == "chat.reply"
            && let Some(id) = device
        {
            let node = node.ok_or_else(not_ready)?;
            check_toggle(node, id, Scope::Notifications)?;
            let thread = args.get("thread").and_then(Value::as_str).unwrap_or_default();
            if node.chat_thread(id, thread).is_none_or(|t| self.host.is_app_hidden(&t.app)) {
                return Err(ActionError::new(Code::NotFound, "No chat thread with that id."));
            }
        }
        if def.id == "transfer.accept" && client.devices.is_some() {
            return Err(ActionError::new(
                Code::DeviceNotAllowed,
                "This agent is limited to specific paired devices.",
            ));
        }
        if def.id == "clipboard.history_delete" {
            let node = node.ok_or_else(not_ready)?;
            let Some(id) = args.get("id").and_then(Value::as_str) else {
                return Err(ActionError::invalid("Invalid arguments: missing or non-string id."));
            };
            if !crate::handlers::clip_visible_for_id(node, id, |d| {
                device_visible(Some(node), client.devices.as_ref(), d, Scope::Clipboard)
            })? {
                return Err(ActionError::new(Code::NotFound, "No clipboard entry with that id."));
            }
        }
        if def.id != DECK_RUN {
            let mut shown = ask::lines(def.id, args, device, node, self.host.as_ref())?;
            let sending = folders::sending(def.id, args, &self.store)?;
            if let Some(sending) = &sending {
                shown.add_files(sending);
            }
            // Nothing brings back a file on the phone that was replaced.
            let always_ask = def.id == "storage.upload" && args.get("replace") == Some(&Value::Bool(true));
            return Ok(Some(Review { always_ask, shown, sending, remember_as: None }));
        }
        let id = args.get("tile").and_then(Value::as_str).unwrap_or_default();
        let tile = self.host.deck_tile(id).ok_or_else(|| {
            ActionError::new(Code::NotFound, "There's no Deck tile with that id. See deck_tiles.")
        })?;
        if tile.action == DeckAction::Touchpad {
            return Err(ActionError::new(
                Code::Unsupported,
                "This tile opens a touchpad on the phone. It runs nothing on the PC.",
            ));
        }
        let effects = TileEffects::of(&tile.action);
        if effects.restarts {
            return Err(ActionError::new(
                Code::Unsupported,
                "Agents can't press a tile that restarts the PC.",
            )
            .user_action("Press it yourself on the phone or on this PC's Deck."));
        }
        if effects.shuts_down && !client.holds(POWER_GRANT) {
            return Err(ActionError::new(
                Code::ScopeDenied,
                format!(
                    "This tile shuts down the PC, and this agent doesn't have the {} permission.",
                    POWER_GRANT.to_text()
                ),
            )
            .user_action(format!(
                "In NectarLink, Settings > AI agents, give this agent {} if you want it to do this.",
                POWER_GRANT.to_text()
            ))
            .details(json!({ "scope": POWER_GRANT.to_text() })));
        }
        // The switch is about what a device may run here; a tool on this PC isn't one, and the
        // user is asked each time.
        if effects.runs_command && !client.is_api() {
            let node = node.ok_or_else(not_ready)?;
            if !on_for_any_device(node, client, nectarlink_core::DECK_COMMANDS_TOGGLE)? {
                return Err(ActionError::new(
                    Code::Denied,
                    "Deck commands are turned off for every device this agent may use.",
                )
                .user_action(
                    "Turn on Deck commands for a device in NectarLink's device permissions if you want agents to press tiles that run commands.",
                ));
            }
        }
        let shown = Shown { target: Vec::new(), details: self.host.deck_tile_details(&tile) };
        Ok(Some(Review {
            always_ask: effects.always_ask(),
            shown,
            sending: None,
            remember_as: Some(tile_remembered_as(id, &tile)),
        }))
    }

    /// Counts a call that runs or asks the user. One that comes back for an answer isn't
    /// another one, and one that's refused for a pause is none.
    fn count(&self, client: &Client, def: &ActionDef) -> Result<(), ActionError> {
        // A widget's or a panel's buttons may be pressed as fast as they like; what the user is
        // asked about every time stays rare for tools too.
        if client.is_api() && rule_for(client, def) != ConfirmRule::Always {
            return Ok(());
        }
        lock(&self.limits).check(&client.id, def.rate, Instant::now()).map_err(too_many)
    }

    /// Asks the user when the rule says so. Returns how it was confirmed, and by which question.
    async fn confirm(
        &self,
        client: &Client,
        def: &'static ActionDef,
        call: Asked<'_>,
        review: Option<&Review>,
        confirmation_id: Option<String>,
    ) -> Result<(&'static str, Option<(String, Pending)>), ActionError> {
        // Files from outside the chosen folders: asked about every time, whatever
        // was always allowed, until the user adds their folder.
        let outside = review.is_some_and(Review::outside);
        let offer = review.and_then(|r| r.sending.as_ref()).and_then(Sending::offer);
        let rule = if outside || review.is_some_and(|r| r.always_ask) {
            ConfirmRule::Always
        } else {
            rule_for(client, def)
        };
        let remember = review.and_then(|r| r.remember_as.clone()).unwrap_or_else(|| def.id.to_owned());
        match rule {
            ConfirmRule::Never => return self.count(client, def).map(|()| ("none", None)),
            // Choosing the folder was the answer.
            ConfirmRule::FirstUse if def.id == FILES_SEND || client.remembered.contains(&remember) => {
                return self.count(client, def).map(|()| ("remembered", None));
            }
            _ => {}
        }
        if client.asks_paused {
            return Err(ActionError::new(
                Code::ClientPaused,
                "The user said no several times, so what needs their answer is paused in NectarLink.",
            )
            .user_action(RESUME));
        }
        // An approval covers what the window showed, not only the arguments.
        let hash = match review {
            Some(r) => {
                let shown = json!([r.shown.target, r.shown.details]);
                args_hash(def.id, &json!({ "args": call.args, "shown": shown }))
            }
            None => args_hash(def.id, call.args),
        };
        let mut decision = 'ask: {
            match confirmation_id {
                Some(id) => {
                    let mut pending = lock(&self.pending);
                    prune_expired(&mut pending);
                    let p = pending.get(&id).ok_or_else(|| {
                        ActionError::new(
                            Code::NotFound,
                            "That confirmation is unknown or has expired. Ask again.",
                        )
                    })?;
                    if p.client_id != client.id || p.action != def.id || p.args_hash != hash {
                        return Err(ActionError::invalid(
                            "That confirmation was for a different request. Send the same arguments, or ask again without it.",
                        ));
                    }
                    (id, p.decision.clone(), Waiting::new(p.wait.clone()))
                }
                None => {
                    let mut shown = review.map(|r| r.shown.clone()).unwrap_or_default();
                    ask::add_names(def.id, &mut shown, call.device, call.node).await;
                    // One look and one entry under the lock, so two calls at once share a window.
                    let mut pending = lock(&self.pending);
                    prune_expired(&mut pending);
                    let open = |p: &Pending| *p.decision.borrow();
                    let same = pending.iter().find(|(_, p)| {
                        (&p.client_id, p.action, &p.args_hash) == (&client.id, def.id, &hash)
                            && open(p) != Some(Decision::Expired)
                    });
                    if let Some((id, p)) = same {
                        // The user is asked this already, or answered after the call stopped waiting.
                        break 'ask (id.clone(), p.decision.clone(), Waiting::new(p.wait.clone()));
                    }
                    let asked =
                        pending.values().filter(|p| p.client_id == client.id && open(p).is_none()).count();
                    if asked >= ASKED_AT_ONCE {
                        return Err(ActionError::new(
                            Code::RateLimited,
                            "The user has several requests of yours to answer already. Wait for those.",
                        ));
                    }
                    self.count(client, def)?;
                    let id = format!("cf_{}", data_encoding::HEXLOWER.encode(&rand::random::<[u8; 8]>()));
                    let request = ConfirmRequest {
                        id: id.clone(),
                        client: client.display_name.clone(),
                        api: client.is_api(),
                        action: def.id.to_owned(),
                        title: def.title.to_owned(),
                        device: call.device_name.map(|name| untrusted::one_line(name, 80)),
                        target: shown.target,
                        details: shown.details,
                        can_remember: rule == ConfirmRule::FirstUse || offer.is_some(),
                        outside,
                        photos: call.device.zip(ask::photo_ids(def.id, call.args)),
                    };
                    let (tx, rx) = watch::channel(None);
                    let answer = self.host.confirm(request, CONFIRM_EXPIRES_S);
                    let wait = Arc::new(Mutex::new(Wait::default()));
                    let waiting = Waiting::new(wait.clone());
                    let answering = Answering {
                        store: self.store.clone(),
                        host: self.host.clone(),
                        denials: self.denials.clone(),
                        client: client.clone(),
                        action: def.id,
                        offer,
                        remember: (rule == ConfirmRule::FirstUse).then_some(remember),
                        program: (def.id == ISLAND_STATUS)
                            .then(|| call.args.get("program").and_then(Value::as_str).map(str::to_owned))
                            .flatten(),
                        pending: self.pending.clone(),
                        wait: wait.clone(),
                        late: call.row,
                        started: call.started,
                    };
                    tokio::spawn(async move {
                        let answer = answer.await;
                        answering.answered(answer, &tx);
                    });
                    pending.insert(
                        id.clone(),
                        Pending {
                            client_id: client.id.clone(),
                            action: def.id,
                            grant: def.grant(),
                            device: call.device.map(|d| d.to_string()),
                            args_hash: hash,
                            decision: rx.clone(),
                            wait,
                            expires: TokioInstant::now() + Duration::from_secs(CONFIRM_EXPIRES_S),
                        },
                    );
                    (id, rx, waiting)
                }
            }
        };
        let answered = tokio::time::timeout(CONFIRM_WAIT, decision.1.wait_for(Option::is_some))
            .await
            .map(|answer| answer.map(|v| *v));
        let value = match answered {
            Ok(Ok(v)) => v,
            Ok(Err(_)) => Some(Decision::Expired),
            Err(_) if decision.2.give_up() => *decision.1.borrow(),
            Err(_) => None,
        };
        let id = decision.0;
        match value {
            None => {
                let pending = ActionError::new(
                    Code::ConfirmationPending,
                    because(
                        outside,
                        "Waiting for the user to approve this in NectarLink. Tell them to look at the NectarLink window.",
                    ),
                )
                .details(json!({ "confirmation_id": id, "expires_in_s": CONFIRM_EXPIRES_S }));
                Err(if outside { pending.user_action(CHOOSE_FOLDERS) } else { pending })
            }
            Some(answer) => {
                // Exactly once: requests sent in parallel with the same
                // confirmation all see the answer, and only the one that takes
                // it from `pending` may act on it.
                // A no is for all of them.
                let question = lock(&self.pending).remove(&id);
                if question.is_none() && answer != Decision::Deny {
                    return Err(ActionError::new(
                        Code::NotFound,
                        "That confirmation was already used. Ask again.",
                    ));
                }
                match answer {
                    // What it means for later was seen to as it came ([`Answering`]).
                    Decision::Allow | Decision::AllowAlways => Ok(("pc", question.map(|q| (id, q)))),
                    Decision::Deny => Err(ActionError::new(
                        Code::ConfirmDenied,
                        because(
                            outside,
                            "The user said no. Don't try again or rephrase it; ask the user what they want instead.",
                        ),
                    )),
                    Decision::Expired => {
                        let expired = ActionError::new(
                            Code::ConfirmTimeout,
                            because(outside, "Nobody approved it in time, so it didn't happen."),
                        );
                        Err(if outside { expired.user_action(CHOOSE_FOLDERS) } else { expired })
                    }
                }
            }
        }
    }

    /// Writes the call's activity row. A refused call only gets one of its own
    /// while there are few: the rest of the minute's share one, or an agent
    /// could push out what it did before by asking for things it can't have.
    fn audit(&self, r: &Record<'_>, outcome: &Result<Value, ActionError>) {
        if outcome.is_err() && !r.reached {
            let known =
                self.actions.iter().any(|a| a.id == r.action) || registry::for_api(&r.action).is_some();
            let action = if known { r.action.as_str() } else { "an unknown action" };
            let refusal = lock(&self.refusals).note(&r.client.id, action, Instant::now());
            match refusal {
                Refusal::Own => {}
                Refusal::Shared => return,
                Refusal::FirstShared => {
                    self.log_shared_refusals(r);
                    return;
                }
            }
        }
        let (decision, code) = match outcome {
            Ok(_) => ("ok".to_owned(), None),
            Err(e) => (decision_of(e.code).to_owned(), Some(e.code.as_str())),
        };
        if let Err(e) = self.store.log_call(&r.row(decision, code)) {
            tracing::warn!(error = %e, "agent activity not saved");
        }
    }

    /// Writes one row for the refused calls that share it, once their minute is over.
    fn log_shared_refusals(&self, r: &Record<'_>) {
        let (store, refusals) = (self.store.clone(), self.refusals.clone());
        let (client_id, client_name) = (r.client.id.clone(), r.client.display_name.clone());
        let channel = r.channel.to_owned();
        // A call always comes in on the runtime; without one there's nothing to wait on.
        let Ok(runtime) = tokio::runtime::Handle::try_current() else { return };
        runtime.spawn(async move {
            tokio::time::sleep(Refusals::WINDOW).await;
            let Some((count, actions)) = lock(&refusals).take(&client_id) else { return };
            let row = Activity {
                id: 0,
                ts: now(),
                client_id,
                client_name,
                channel,
                action: format!("{count} more calls"),
                device: None,
                summary: actions.join(", "),
                decision: "refused".into(),
                confirm: "none".into(),
                error_code: None,
                duration_ms: 0,
            };
            if let Err(e) = store.log_call(&row) {
                tracing::warn!(error = %e, "agent activity not saved");
            }
        });
    }
}

/// What a confirmation is about, beside what [`Gateway::review`] found.
struct Asked<'a> {
    args: &'a Value,
    device: Option<DeviceId>,
    device_name: Option<&'a str>,
    node: Option<&'a Node>,
    /// The call's activity row, for an answer that comes after it.
    row: Activity,
    started: Instant,
}

/// One call as the activity log will have it. Dropped before it's closed (the
/// connection's own limit ran out, or the app is quitting), it's logged as cut
/// off: what the action did by then has happened.
#[derive(Debug)]
struct Record<'a> {
    gateway: &'a Gateway,
    client: Client,
    channel: &'a str,
    action: String,
    device: Option<String>,
    summary: String,
    confirm: &'static str,
    /// The question the user said yes to for this call.
    approved: Option<(String, Pending)>,
    started: Instant,
    /// It got past every check, to the user or to its handler.
    reached: bool,
    open: bool,
}

impl Record<'_> {
    /// Its row in the activity log as it stands.
    fn row(&self, decision: String, error_code: Option<String>) -> Activity {
        Activity {
            id: 0,
            ts: now(),
            client_id: self.client.id.clone(),
            client_name: self.client.display_name.clone(),
            channel: self.channel.to_owned(),
            action: self.action.clone(),
            device: self.device.clone(),
            summary: self.summary.clone(),
            decision,
            confirm: self.confirm.to_owned(),
            error_code,
            duration_ms: self.started.elapsed().as_millis() as i64,
        }
    }

    fn close(&mut self, outcome: &Result<Value, ActionError>) {
        if std::mem::replace(&mut self.open, false) {
            self.gateway.audit(self, outcome);
            self.gateway.host.agent_called();
        }
    }
}

impl Drop for Record<'_> {
    fn drop(&mut self) {
        self.reached = true;
        self.close(&Err(ActionError::new(Code::Timeout, "It was cut off.")));
    }
}

/// What the user can do about a pause.
const RESUME: &str = "Resume it in NectarLink: Settings > AI agents.";

fn not_paused(client: Client) -> Result<Client, ActionError> {
    if client.paused {
        let what = if client.is_api() { "The local automation API" } else { "This agent" };
        return Err(ActionError::new(Code::ClientPaused, format!("{what} is paused in NectarLink."))
            .user_action(RESUME));
    }
    Ok(client)
}

fn unknown_agent() -> ActionError {
    ActionError::new(Code::Unauthenticated, "This agent isn't known to NectarLink.")
        .user_action("Add the agent in NectarLink: Settings > AI agents.")
}

/// `message`, and for files from outside the chosen folders why the user was
/// asked at all.
fn because(outside: bool, message: &str) -> String {
    if outside {
        format!("{message} NectarLink asked because the file isn't in a folder agents may send from.")
    } else {
        message.to_owned()
    }
}

fn changed() -> ActionError {
    ActionError::new(Code::InvalidArguments, "What it acts on changed while waiting for the user. Ask again.")
}

fn not_ready() -> ActionError {
    ActionError::new(Code::AppNotReady, "NectarLink is still starting.")
}

fn too_many(wait: Duration) -> ActionError {
    ActionError::new(Code::RateLimited, "Too many requests from this agent. Wait a little.")
        .details(json!({ "retry_after_ms": wait.as_millis() as u64 }))
}

/// Whether paired device `id` is connected now.
pub(crate) fn is_online(node: &Node, id: DeviceId) -> Result<bool, ActionError> {
    let devices = node.paired_devices().map_err(ActionError::from)?;
    Ok(devices.iter().any(|d| d.id == id && matches!(d.link, nectarlink_core::LinkState::Online { .. })))
}

fn access_off() -> ActionError {
    ActionError::new(Code::AgentAccessOff, "AI agent access is turned off in NectarLink.")
        .user_action("Turn it on in NectarLink: Settings > AI agents.")
}

fn decision_of(code: Code) -> &'static str {
    match code {
        Code::ScopeDenied => "scope_denied",
        Code::ReadOnly => "read_only",
        Code::Denied => "toggle_denied",
        Code::DeviceNotAllowed => "device_denied",
        Code::RateLimited => "rate_limited",
        Code::ClientPaused => "refused",
        Code::ConfirmDenied => "confirm_denied",
        Code::ConfirmTimeout => "confirm_timeout",
        Code::ConfirmationPending => "confirm_pending",
        Code::Timeout => "timeout",
        _ => "error",
    }
}

/// The paired device a call means: by id, id prefix or name, among those
/// the client may use. With none named, the only one there is.
fn resolve_device(
    node: &Node,
    client: &Client,
    wanted: Option<&str>,
) -> Result<(DeviceId, String), ActionError> {
    let devices = node.paired_devices().map_err(ActionError::from)?;
    let allowed: Vec<_> = devices
        .into_iter()
        .filter(|d| client.devices.as_ref().is_none_or(|set| set.contains(&d.id.to_string())))
        .collect();
    let pick = match wanted {
        Some(w) if !w.is_empty() => {
            let lower = w.to_lowercase();
            let matches: Vec<_> = allowed
                .iter()
                .filter(|d| {
                    let id = d.id.to_string();
                    id == w || (w.len() >= 6 && id.starts_with(w)) || d.info.name.to_lowercase() == lower
                })
                .collect();
            match matches.as_slice() {
                [one] => (*one).clone(),
                [] => {
                    return Err(ActionError::new(
                        Code::DeviceNotFound,
                        format!("No device this agent may use matches {w:?}."),
                    )
                    .details(json!({ "devices": names(&allowed) })));
                }
                _ => {
                    return Err(ActionError::new(
                        Code::DeviceAmbiguous,
                        "More than one device matches. Pass its id.",
                    )
                    .details(json!({ "devices": names(&allowed) })));
                }
            }
        }
        _ => match allowed.as_slice() {
            [one] => one.clone(),
            [] => {
                return Err(ActionError::new(
                    Code::DeviceNotAllowed,
                    "This agent may not use any paired device.",
                ));
            }
            _ => {
                return Err(ActionError::new(
                    Code::DeviceAmbiguous,
                    "Several devices are paired. Say which one with `device`.",
                )
                .details(json!({ "devices": names(&allowed) })));
            }
        },
    };
    Ok((pick.id, pick.info.name))
}

fn names(devices: &[nectarlink_core::PairedDevice]) -> Vec<Value> {
    devices
        .iter()
        .map(|d| json!({ "id": d.id.to_string(), "name": untrusted::clean(&d.info.name, 80) }))
        .collect()
}

/// A scope never beats a device's own permission.
fn check_toggle(node: &Node, device: DeviceId, scope: Scope) -> Result<(), ActionError> {
    let Some(toggle) = scope.device_toggle() else { return Ok(()) };
    let toggles = node.device_toggles(device).map_err(ActionError::from)?;
    if toggles.iter().any(|(name, on)| *name == toggle && !*on) {
        let (switch, page) = scope.device_switch().unwrap_or((toggle, "Devices"));
        return Err(ActionError::new(
            Code::Denied,
            format!("“{switch}” is turned off for this device in NectarLink."),
        )
        .user_action(format!("In NectarLink, Settings > {page}, turn on “{switch}” for this device.")));
    }
    Ok(())
}

fn device_visible(
    node: Option<&Node>,
    devices: Option<&BTreeSet<String>>,
    device: DeviceId,
    scope: Scope,
) -> bool {
    if devices.is_some_and(|set| !set.contains(&device.to_string())) {
        return false;
    }
    let (Some(node), Some(toggle)) = (node, scope.device_toggle()) else { return true };
    match node.device_toggles(device) {
        Ok(toggles) => !toggles.iter().any(|(name, on)| *name == toggle && !*on),
        Err(_) => false,
    }
}

/// Whether the device permission `toggle` is on for at least one paired
/// device the client may use.
fn on_for_any_device(node: &Node, client: &Client, toggle: &str) -> Result<bool, ActionError> {
    let devices = node.paired_devices().map_err(ActionError::from)?;
    Ok(devices
        .iter()
        .filter(|d| client.devices.as_ref().is_none_or(|set| set.contains(&d.id.to_string())))
        .any(|d| node.device_toggles(d.id).is_ok_and(|t| t.iter().any(|(name, on)| *name == toggle && *on))))
}

/// Adds the untrusted notice to outputs that carry outside text.
fn wrap(def: &ActionDef, mut out: Value) -> Value {
    if def.tainted
        && let Value::Object(m) = &mut out
    {
        m.insert("_notice".into(), Value::String(untrusted::NOTICE.into()));
    }
    out
}

/// A stable hash of the action and its arguments, so an approval covers
/// exactly what the user saw.
fn args_hash(action: &str, args: &Value) -> String {
    let mut h = Sha256::new();
    h.update(action.as_bytes());
    h.update(b"\0");
    h.update(canonical(args).as_bytes());
    data_encoding::HEXLOWER.encode(&h.finalize())
}

/// JSON with object keys sorted.
fn canonical(v: &Value) -> String {
    match v {
        Value::Object(m) => {
            let mut keys: Vec<_> = m.keys().collect();
            keys.sort();
            let inner: Vec<String> = keys
                .iter()
                .map(|k| format!("{}:{}", Value::String((*k).clone()), canonical(&m[*k])))
                .collect();
            format!("{{{}}}", inner.join(","))
        }
        Value::Array(a) => format!("[{}]", a.iter().map(canonical).collect::<Vec<_>>().join(",")),
        other => other.to_string(),
    }
}

/// Who and what for the activity log, never message content.
fn summarize(args: &Value) -> String {
    const KEEP: [&str; 14] = [
        "to", "number", "paths", "path", "source", "from", "url", "action", "app", "command", "kind",
        "setting", "tile", "program",
    ];
    let Value::Object(m) = args else { return String::new() };
    m.iter()
        .filter(|(k, _)| k.as_str() != "device")
        .map(|(k, v)| {
            let shown = match v {
                Value::String(s) if KEEP.contains(&k.as_str()) => untrusted::clean(s, 80),
                Value::String(s) => format!("{} chars", s.chars().count()),
                Value::Array(a) if KEEP.contains(&k.as_str()) => a
                    .iter()
                    .filter_map(Value::as_str)
                    .map(|s| untrusted::clean(s, 80))
                    .collect::<Vec<_>>()
                    .join(" "),
                Value::Array(a) => format!("{} items", a.len()),
                Value::Object(_) => "{…}".into(),
                other => other.to_string(),
            };
            format!("{k}={shown}")
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn prune_expired(pending: &mut HashMap<String, Pending>) {
    let now = TokioInstant::now();
    pending.retain(|_, p| p.expires > now);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_args_hash_ignores_key_order_but_not_values() {
        let a = json!({ "to": ["1"], "body": "hi" });
        let b = json!({ "body": "hi", "to": ["1"] });
        let c = json!({ "body": "hi!", "to": ["1"] });
        assert_eq!(args_hash("sms.send", &a), args_hash("sms.send", &b));
        assert_ne!(args_hash("sms.send", &a), args_hash("sms.send", &c));
        assert_ne!(args_hash("sms.send", &a), args_hash("chat.reply", &a));
    }

    #[test]
    fn the_log_keeps_who_and_what_but_not_the_message() {
        let s = summarize(&json!({ "to": ["+15550100"], "body": "secret plans", "device": "Pixel" }));
        assert!(s.contains("to=+15550100"), "{s}");
        assert!(s.contains("body=12 chars"), "{s}");
        assert!(!s.contains("secret"), "{s}");
        assert!(!s.contains("Pixel"), "{s}");
    }

    #[test]
    fn the_log_says_which_file_and_setting() {
        assert_eq!(summarize(&json!({ "path": "Download/old.pdf" })), "path=Download/old.pdf");
        let s = summarize(&json!({ "setting": "wifi", "on": false }));
        assert!(s.contains("setting=wifi") && s.contains("on=false"), "{s}");
        assert!(summarize(&json!({ "path": "a".repeat(500) })).len() < 100);
    }
}
