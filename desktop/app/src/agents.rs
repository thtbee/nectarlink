// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! AI agents (docs/agents/README.md): hosts the gateway from
//! `nectarlink-actions`, serves it on `127.0.0.1` to `nectarlink mcp` and
//! `nectarlink do`, keeps each agent's token file, and holds the
//! confirmations waiting for the user.
//!
//! Off by default. Nothing listens and no token works until the user turns
//! agent access on in Settings.

use std::{
    collections::{HashMap, VecDeque},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock},
    time::Duration,
};

use nectarlink_actions::{
    ActionDef, ActionError, ActionHost, Caller, Client, Code, ConfirmRequest, Decision, Gateway, Grant,
    Store, Switches,
    deck::{DeckTile, TileEffects},
    host::BoxFuture,
    store::{IslandProgram, label_ok},
};
use nectarlink_core::{DataKey, DeviceId, KeyProtector, MediaPlayer, NodeEvent, Notification, PowerAction};
use serde_json::{Value, json};
use tokio::{
    net::TcpListener,
    sync::{Semaphore, oneshot},
};

use crate::{
    core_host,
    local_api::{
        HttpRequest, MAX_TURNED_AWAY, bearer_token, read_http_request, turn_away, write_json_response,
    },
    settings::Settings,
    state::Changes,
};

/// Where agents find NectarLink on this PC, next to `local_api`'s 53320.
pub const DEFAULT_PORT: u16 = 53321;
/// How long reading a request may take.
const READ_TIMEOUT: Duration = Duration::from_secs(5);
/// How long writing a response may take.
const WRITE_TIMEOUT: Duration = Duration::from_secs(5);
/// How long a call may take: waiting for the app to start and for the user,
/// then running. The gateway's own limits end a call before this does, with an
/// answer that says which.
const CALL_TIMEOUT: Duration = Duration::from_secs(
    10 + nectarlink_actions::gateway::CONFIRM_WAIT.as_secs()
        + nectarlink_actions::gateway::RUN_TIMEOUT.as_secs()
        + 5,
);
/// How long to wait after a connection couldn't be taken.
const ACCEPT_PAUSE: Duration = Duration::from_millis(100);
/// Maximum concurrent accepted connections handled at once.
const MAX_CONCURRENT_CONNECTIONS: usize = 64;

struct Agents {
    gateway: Arc<Gateway>,
    server: Mutex<Option<Server>>,
    pending: Arc<Mutex<Vec<Pending>>>,
    /// Recently seen hidden notification `(device, key)` pairs so
    /// `NotificationRemoved` stays filtered even when notification history is off.
    hidden_keys: Mutex<HiddenKeys>,
}

const MAX_HIDDEN_KEYS: usize = 2_000;

#[derive(Default)]
struct HiddenKeys(VecDeque<(DeviceId, String)>);

impl HiddenKeys {
    fn insert(&mut self, device: DeviceId, key: String) {
        if self.0.iter().any(|(d, k)| *d == device && *k == key) {
            return;
        }
        if self.0.len() >= MAX_HIDDEN_KEYS {
            self.0.pop_front();
        }
        self.0.push_back((device, key));
    }

    fn take(&mut self, device: DeviceId, key: &str) -> bool {
        if let Some(pos) = self.0.iter().position(|(d, k)| *d == device && k == key) {
            self.0.remove(pos);
            true
        } else {
            false
        }
    }

    fn remove_device(&mut self, device: DeviceId) {
        self.0.retain(|(d, _)| *d != device);
    }
}

struct Server {
    port: u16,
    _stop: oneshot::Sender<()>,
}

/// A confirmation on screen, waiting for the user.
struct Pending {
    request: ConfirmRequest,
    answer: oneshot::Sender<Decision>,
    /// The pictures of the photos it's about, by ID, once they're here.
    previews: Option<HashMap<String, PathBuf>>,
}

/// How long the phone gets for the pictures of an agent's request.
const PREVIEWS_WAIT: Duration = Duration::from_secs(10);

static AGENTS: OnceLock<Option<Agents>> = OnceLock::new();

/// In the data folder: the key the activity's arguments are sealed with, itself sealed by
/// the platform's key store.
pub const ACTIVITY_KEY_FILE: &str = "agents/activity.key";

fn activity_key() -> Option<Arc<DataKey>> {
    static KEY: OnceLock<Arc<DataKey>> = OnceLock::new();
    if let Some(key) = KEY.get() {
        return Some(key.clone());
    }
    let store = core_host::key_protector()?;
    let data_dir = &core_host::try_host()?.data_dir;
    Some(KEY.get_or_init(|| Arc::new(DataKey::new(data_dir, ACTIVITY_KEY_FILE, store))).clone())
}

fn activity_seal() -> Option<Arc<dyn KeyProtector>> {
    let key: Arc<dyn KeyProtector> = activity_key()?;
    Some(key)
}

/// Whether there's a database: without agents and tools there's none, and none is made
/// just to look.
fn has_database() -> bool {
    agents_dir(&core_host::host().data_dir).join("agents.db").exists()
}

/// The key store opened this PC's own key: an activity key it still can't open is set
/// aside, and arguments an earlier version kept in plain text are sealed.
pub fn key_store_opens() {
    if let Some(Err(e)) = activity_key().map(|key| key.set_aside_unreadable()) {
        tracing::warn!(error = %e, "can't read the agents' activity key yet");
        return;
    }
    if has_database()
        && let Some(a) = agents()
        && let Err(e) = a.gateway.store().seal_old()
    {
        tracing::warn!(error = %e, "can't seal the agents' activity yet");
    }
}

fn agents() -> Option<&'static Agents> {
    AGENTS
        .get_or_init(|| {
            let dir = agents_dir(&core_host::host().data_dir);
            if let Err(e) = make_private_dir(&dir) {
                tracing::warn!(error = %e, "can't make the agents folder");
            }
            let store = match Store::open(&dir.join("agents.db")) {
                Ok(s) => Arc::new(s.sealed_with(activity_seal)),
                Err(e) => {
                    tracing::warn!(error = %e, "agent access unavailable");
                    return None;
                }
            };
            let pending = Arc::new(Mutex::new(Vec::new()));
            let host = Arc::new(DesktopHost { pending: pending.clone() });
            Some(Agents {
                gateway: Arc::new(Gateway::new(host, store)),
                server: Mutex::new(None),
                pending,
                hidden_keys: Mutex::new(HiddenKeys::default()),
            })
        })
        .as_ref()
}

/// The agents if they've been needed yet: made when agent access is on, or
/// when Settings shows them.
fn running() -> Option<&'static Agents> {
    AGENTS.get().and_then(Option::as_ref)
}

/// The gateway, for what tools do over the local automation API (`local_api/leave.rs`).
#[cfg(not(test))]
pub fn gateway() -> Option<Arc<Gateway>> {
    let gateway = &agents()?.gateway;
    gateway.set_node(core_host::node().map(Arc::new));
    Some(gateway.clone())
}

/// The local automation API was turned off.
#[cfg(not(test))]
pub fn api_off() {
    if let Some(a) = running() {
        a.gateway.api_off();
    }
}

/// Keeps what agents may follow with `events.wait`, while agent access is on.
pub fn on_event(event: &NodeEvent) {
    if let Some(a) = running().filter(|a| a.gateway.switches().enabled) {
        if matches!(
            event,
            NodeEvent::NotificationPosted { .. }
                | NodeEvent::NotificationsReset { .. }
                | NodeEvent::NotificationRemoved { .. }
                | NodeEvent::SmsChanged { thread: Some(_), .. }
                | NodeEvent::DeviceRemoved(_)
        ) {
            let forward = core_host::host().hub.read(|s| {
                let mut hidden = lock(&a.hidden_keys);
                filter_event(s, &mut hidden, event)
            });
            if !forward {
                return;
            }
        }
        a.gateway.events().push(event);
    }
}

/// `<data_dir>/agents`: the database, token files and `server.json`.
pub fn agents_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("agents")
}

fn make_private_dir(dir: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

pub fn init(settings: &Settings) {
    apply(settings);
}

pub fn sync_from_settings() {
    apply(&Settings::load(&core_host::host().data_dir));
}

/// Holds agents to `settings`' switches at once, in memory: a call that comes
/// in after access goes off, or read-only on, is refused. Saving them, and
/// starting or stopping the server, follow off the GUI thread
/// ([`sync_from_settings`] once saved).
pub fn set_switches_now(settings: &Settings) {
    // Off, and nothing of it made yet: there's no one to hold to it.
    let agents = if settings.agent_access_enabled { agents() } else { running() };
    if let Some(a) = agents {
        a.gateway.set_switches(Switches {
            enabled: settings.agent_access_enabled,
            read_only: settings.agent_read_only,
        });
    }
}

pub fn stop() {
    let file = agents_dir(&core_host::host().data_dir).join("server.json");
    let Some(a) = running() else {
        let _ = std::fs::remove_file(&file);
        return;
    };
    let mut server = lock(&a.server);
    *server = None;
    let _ = std::fs::remove_file(&file);
    drop(server);
    close_all(a);
}

fn apply(settings: &Settings) {
    let dir = agents_dir(&core_host::host().data_dir);
    if !settings.agent_access_enabled && running().is_none() {
        // Saying so takes no database: agent access is off for most people.
        if let Err(e) = make_private_dir(&dir) {
            tracing::warn!(error = %e, "can't make the agents folder");
        }
        write_server_file(&dir, &Gate::Off);
        return;
    }
    let Some(a) = agents() else { return };
    a.gateway.set_switches(Switches {
        enabled: settings.agent_access_enabled,
        read_only: settings.agent_read_only,
    });
    // Held while binding and writing `server.json`, so two quick changes
    // can't start two servers or leave the file saying the wrong one.
    let mut server = lock(&a.server);
    if !settings.agent_access_enabled {
        *server = None;
        write_server_file(&dir, &Gate::Off);
        // Their questions went with the switch above.
        return;
    }
    if server.is_some() {
        return;
    }
    match bind(DEFAULT_PORT).and_then(|listener| serve(listener, a.gateway.clone())) {
        Ok(started) => {
            write_server_file(&dir, &Gate::Listening(started.port));
            tracing::info!(port = started.port, "agent access listening");
            *server = Some(started);
        }
        Err(e) => {
            tracing::warn!(error = %e, "can't start agent access");
            write_server_file(&dir, &Gate::Failed(e.to_string()));
        }
    }
}

/// What `server.json` tells `nectarlink-agent` while the app runs (it goes
/// when the app quits), so the agent can say which of "not running", "access
/// off" and "couldn't start" it is (#1277).
#[derive(Debug)]
enum Gate {
    Listening(u16),
    Off,
    Failed(String),
}

impl Gate {
    fn to_json(&self, pid: u32) -> Value {
        match self {
            Gate::Listening(port) => json!({ "port": port, "pid": pid }),
            Gate::Off => json!({ "access": "off", "pid": pid }),
            Gate::Failed(error) => json!({ "error": error, "pid": pid }),
        }
    }
}

fn write_server_file(dir: &Path, gate: &Gate) {
    use std::io::Write;
    let written = crate::settings::create_private_file(&dir.join("server.json"))
        .and_then(|mut f| f.write_all(gate.to_json(std::process::id()).to_string().as_bytes()));
    if let Err(e) = written {
        tracing::warn!(error = %e, "can't write agents/server.json");
    }
}

// ---- The loopback server ----

/// The listener for agents: on `port` when it's free, else on any free port.
/// Windows can keep blocks of ports for Hyper-V, WSL and Docker (`netsh int
/// ipv4 show excludedportrange protocol=tcp`), and another app may hold it;
/// agents read the port from `server.json` either way (#1277).
fn bind(port: u16) -> std::io::Result<std::net::TcpListener> {
    std::net::TcpListener::bind(("127.0.0.1", port)).or_else(|e| {
        tracing::warn!(port, error = %e, "the agent access port is taken; using another");
        std::net::TcpListener::bind(("127.0.0.1", 0))
    })
}

fn serve(listener: std::net::TcpListener, gateway: Arc<Gateway>) -> std::io::Result<Server> {
    listener.set_nonblocking(true)?;
    let port = listener.local_addr()?.port();
    let (stop_tx, mut stop_rx) = oneshot::channel::<()>();
    let permits = Arc::new(Semaphore::new(MAX_CONCURRENT_CONNECTIONS));
    let spare = Arc::new(Semaphore::new(MAX_TURNED_AWAY));
    core_host::spawn(async move {
        let listener = match TcpListener::from_std(listener) {
            Ok(l) => l,
            Err(e) => {
                tracing::warn!(error = %e, "can't start agent access");
                return;
            }
        };
        loop {
            tokio::select! {
                _ = &mut stop_rx => break,
                accepted = listener.accept() => {
                    let (mut stream, _) = match accepted {
                        Ok(accepted) => accepted,
                        // Out of file handles, say: it fails at once every time
                        // until some are free.
                        Err(e) => {
                            tracing::debug!(error = %e, "couldn't take an agent's connection");
                            tokio::time::sleep(ACCEPT_PAUSE).await;
                            continue;
                        }
                    };
                    let Ok(permit) = permits.clone().try_acquire_owned() else {
                        let busy = ActionError::new(Code::RateLimited, "Too many requests at once. Try again soon.");
                        turn_away(stream, &spare, busy.to_json());
                        continue;
                    };
                    let gateway = gateway.clone();
                    tokio::spawn(async move {
                        let _permit = permit;
                        let Ok(Ok(Some(req))) = tokio::time::timeout(READ_TIMEOUT, read_http_request(&mut stream)).await else {
                            return;
                        };
                        let (status, reason, body) = match tokio::time::timeout(CALL_TIMEOUT, handle(&gateway, port, req)).await {
                            Ok(r) => r,
                            Err(_) => (504, "Gateway Timeout", ActionError::new(Code::Timeout, "It took too long.").to_json()),
                        };
                        let _ = tokio::time::timeout(
                            WRITE_TIMEOUT,
                            write_json_response(&mut stream, status, reason, &body),
                        )
                        .await;
                    });
                }
            }
        }
    });
    Ok(Server { port, _stop: stop_tx })
}

async fn handle(gateway: &Gateway, port: u16, req: HttpRequest) -> (u16, &'static str, Value) {
    // Browsers send Origin; agents and scripts don't. A web page must never get in.
    if req.headers.contains_key("origin") {
        return (
            403,
            "Forbidden",
            ActionError::new(Code::Denied, "Requests from web pages aren't allowed.").to_json(),
        );
    }
    // DNS rebinding: the Host must be this machine and this port.
    let host_ok = req
        .headers
        .get("host")
        .is_some_and(|h| h == &format!("127.0.0.1:{port}") || h == &format!("localhost:{port}"));
    if !host_ok {
        return (403, "Forbidden", ActionError::new(Code::Denied, "Wrong Host header.").to_json());
    }
    // Before its token: the agent's command asks whether this is NectarLink.
    if (req.method.as_str(), req.path.as_str()) == ("GET", "/v2/hello") {
        let asked = |name: &str| req.query.get(name).map(String::as_str).unwrap_or_default();
        return match gateway.hello(asked("who"), asked("nonce"), port) {
            Ok(proof) => (200, "OK", json!({ "ok": true, "result": { "proof": proof } })),
            Err(e) => error_response(e),
        };
    }
    let token =
        req.headers.get("authorization").map(String::as_str).and_then(bearer_token).unwrap_or("").to_owned();
    // Right after start the node may still be coming up: wait a little for it.
    let node = match core_host::node() {
        Some(n) => Some(n),
        None => {
            tokio::time::timeout(Duration::from_secs(10), core_host::wait_for_node()).await.ok().flatten()
        }
    };
    gateway.set_node(node.map(Arc::new));
    match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/v2/status") => match gateway.authenticate(&token) {
            Ok(c) => (200, "OK", json!({ "ok": true, "result": status(gateway, &c) })),
            Err(e) => error_response(e),
        },
        ("GET", "/v2/actions") => match gateway.authenticate(&token) {
            Ok(c) => {
                let list: Vec<Value> = gateway.visible(&c).into_iter().map(describe).collect();
                (200, "OK", json!({ "ok": true, "result": { "actions": list } }))
            }
            Err(e) => error_response(e),
        },
        ("GET", path) if path.starts_with("/v2/actions/") => match gateway.authenticate(&token) {
            Ok(c) => {
                let id = &path["/v2/actions/".len()..];
                match gateway.visible(&c).into_iter().find(|a| a.id == id || a.tool_name() == id) {
                    Some(a) => (200, "OK", json!({ "ok": true, "result": describe(a) })),
                    None => error_response(ActionError::new(
                        Code::UnknownAction,
                        "No such action for this agent.",
                    )),
                }
            }
            Err(e) => error_response(e),
        },
        // Long polling for events: `?since=12&wait=25&kinds=sms.changed,call.changed`.
        ("GET", "/v2/events") => {
            let mut args = json!({});
            for (key, name) in [("since", "since"), ("wait", "wait_s"), ("limit", "limit")] {
                if let Some(v) = req.query.get(key) {
                    match v.parse::<u64>() {
                        Ok(n) => args[name] = json!(n),
                        Err(_) => {
                            return error_response(ActionError::invalid(format!("{key} must be a number.")));
                        }
                    }
                }
            }
            if let Some(kinds) = req.query.get("kinds").filter(|k| !k.is_empty()) {
                args["kinds"] = json!(kinds.split(',').map(str::trim).collect::<Vec<_>>());
            }
            match gateway.invoke(&Caller { token, channel: "http".into() }, "events.wait", args).await {
                Ok(result) => (200, "OK", json!({ "ok": true, "result": result })),
                Err(e) => error_response(e),
            }
        }
        ("POST", path) if path.starts_with("/v2/actions/") => {
            let id = path["/v2/actions/".len()..].to_owned();
            let args = if req.body.is_empty() {
                Value::Null
            } else {
                match serde_json::from_slice::<Value>(&req.body) {
                    Ok(v) => v,
                    Err(_) => return error_response(ActionError::invalid("The body isn't JSON.")),
                }
            };
            let channel = req.headers.get("x-nectarlink-channel").map(String::as_str).unwrap_or("http");
            let channel = if matches!(channel, "mcp-stdio" | "cli") { channel } else { "http" }.to_owned();
            match gateway.invoke(&Caller { token, channel }, &id, args).await {
                Ok(result) => (200, "OK", json!({ "ok": true, "result": result })),
                Err(e) => error_response(e),
            }
        }
        _ => (404, "Not Found", ActionError::new(Code::UnknownAction, "Unknown path.").to_json()),
    }
}

fn error_response(e: ActionError) -> (u16, &'static str, Value) {
    let (status, reason) = match e.code {
        Code::Unauthenticated => (401, "Unauthorized"),
        Code::AgentAccessOff
        | Code::ClientPaused
        | Code::ScopeDenied
        | Code::ReadOnly
        | Code::DeviceNotAllowed
        | Code::Denied
        | Code::ConfirmDenied => (403, "Forbidden"),
        Code::UnknownAction | Code::NotFound | Code::DeviceNotFound => (404, "Not Found"),
        Code::DeviceOffline | Code::DeviceAmbiguous | Code::Unsupported | Code::AppNotReady => {
            (409, "Conflict")
        }
        Code::InvalidArguments => (422, "Unprocessable Entity"),
        Code::RateLimited => (429, "Too Many Requests"),
        Code::ConfirmationPending => (202, "Accepted"),
        Code::Timeout | Code::ConfirmTimeout => (504, "Gateway Timeout"),
        Code::Internal => (500, "Internal Server Error"),
    };
    (status, reason, e.to_json())
}

fn status(gateway: &Gateway, c: &Client) -> Value {
    let switches = gateway.switches();
    json!({
        "version": env!("CARGO_PKG_VERSION"),
        "agent": c.label,
        "name": c.display_name,
        "grants": c.grants_text(),
        "read_only": switches.read_only,
        "app_ready": core_host::node().is_some(),
    })
}

/// An action as agents see it: enough to call it well.
pub fn describe(a: &ActionDef) -> Value {
    json!({
        "id": a.id,
        "tool": a.tool_name(),
        "title": a.title,
        "description": a.description,
        "toolset": a.toolset.as_str(),
        "scope": a.grant().to_text(),
        "confirm": a.confirm.as_str(),
        "read_only": a.read_only_hint(),
        "destructive": a.destructive_hint(),
        "idempotent": a.idempotent,
        "open_world": a.open_world,
        "input_schema": (a.input)(),
    })
}

// ---- The host: what only the app knows ----

#[derive(Debug)]
struct DesktopHost {
    pending: Arc<Mutex<Vec<Pending>>>,
}

impl std::fmt::Debug for Pending {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Pending").field("request", &self.request.id).finish()
    }
}

impl ActionHost for DesktopHost {
    fn api_on(&self) -> bool {
        crate::local_api::is_on()
    }

    fn agent_called(&self) {
        // Settings > AI agents shows "last used", "Connected" and Activity.
        core_host::host().hub.changed(Changes::AGENTS);
    }

    fn allowed_late(&self, client: &str) {
        crate::bridge::app::show_message(crate::i18n::tr!(
            "Agents",
            "Allowed. It happens if %1 asks again soon.",
            shown_name(client)
        ));
    }

    fn withdraw(&self, ids: &[String]) {
        end_unanswered(&self.pending, |p| ids.contains(&p.request.id));
        core_host::host().hub.changed(Changes::AGENTS);
    }

    fn confirm(&self, mut request: ConfirmRequest, expires_s: u64) -> BoxFuture<Decision> {
        request.client = shown_name(&request.client);
        let (tx, rx) = oneshot::channel();
        let id = request.id.clone();
        let title = request.title.clone();
        let client = request.client.clone();
        let photos = request.photos.clone();
        lock(&self.pending).push(Pending { request, answer: tx, previews: None });
        core_host::host().hub.changed(Changes::AGENTS);
        if let Some((device, ids)) = photos {
            core_host::spawn(show_previews(self.pending.clone(), id.clone(), device, ids));
        }
        crate::platform::toast::show(confirm_toast(&id, &client, &title));
        let pending = self.pending.clone();
        Box::pin(async move {
            let answer = tokio::time::timeout(Duration::from_secs(expires_s), rx).await;
            let decision = match answer {
                Ok(Ok(d)) => d,
                _ => Decision::Expired,
            };
            let before = lock(&pending).len();
            lock(&pending).retain(|p| p.request.id != id);
            if lock(&pending).len() != before {
                core_host::host().hub.changed(Changes::AGENTS);
            }
            // Answered, expired or closed: its toast has nothing left to ask.
            crate::platform::toast::remove(TOAST_GROUP, &confirm_toast_key(&id));
            decision
        })
    }

    fn notifications(&self) -> Vec<(DeviceId, Notification)> {
        core_host::host().hub.read(visible_notifications)
    }

    fn notification_history(&self) -> Vec<(DeviceId, Notification)> {
        core_host::host().hub.read(visible_notification_history)
    }

    fn is_app_hidden(&self, app: &str) -> bool {
        core_host::host().hub.read(|s| s.app_rule(app) == crate::state::AppRule::Hidden)
    }

    fn is_notification_hidden(&self, device: DeviceId, key: &str) -> bool {
        core_host::host().hub.read(|s| hidden_notification_key(s, device, key))
    }

    fn media_players(&self) -> Vec<(Option<DeviceId>, MediaPlayer)> {
        core_host::host().hub.read(|s| s.media.iter().map(|p| (Some(p.device), p.player.clone())).collect())
    }

    fn pc_clipboard_read(&self) -> Result<String, String> {
        Ok(crate::local_api::read_pc_clipboard())
    }

    fn pc_clipboard_write(&self, text: &str) -> Result<(), String> {
        crate::local_api::write_pc_clipboard(text)
    }

    fn pc_lock(&self) -> Result<(), String> {
        crate::platform::shell::lock()
    }

    fn transfers(&self) -> Vec<Value> {
        core_host::host()
            .hub
            .read(|s| s.transfers.iter().map(|t| nectarlink_actions::transfer_json(&t.transfer)).collect())
    }

    fn save_dir(&self) -> Option<PathBuf> {
        Some(core_host::downloads_dir())
    }

    fn pc_power(&self, action: PowerAction) -> Result<(), String> {
        match action {
            PowerAction::Lock => crate::platform::shell::lock(),
            PowerAction::Sleep => crate::platform::shell::sleep(),
            PowerAction::Hibernate => crate::platform::shell::hibernate(),
            PowerAction::Shutdown => crate::platform::shell::shutdown(),
            PowerAction::Restart => Err("PC restart is unavailable to agents".into()),
            PowerAction::ScreenOff => crate::platform::shell::screen_off(),
        }
    }

    fn mirror_open(&self, device: DeviceId, app: Option<(String, String)>) -> Result<(), String> {
        match app {
            Some((pkg, label)) => crate::mirror::start_app(device, pkg, label),
            None => crate::mirror::show(device),
        }
        Ok(())
    }

    fn mirror_windows(&self) -> Vec<Value> {
        crate::mirror::windows()
            .into_iter()
            .filter(|(_, shown)| !matches!(shown.phase, crate::mirror::Phase::Ended(_)))
            .map(|(w, shown)| {
                json!({
                    "device": w.device.to_string(),
                    "app": shown.pkg,
                    "app_name": shown.app.as_deref().map(|a| nectarlink_actions::untrusted::clean(a, 80)),
                    "showing": matches!(shown.phase, crate::mirror::Phase::Showing),
                })
            })
            .collect()
    }

    fn mirror_close(&self, device: DeviceId, app: Option<&str>) -> Result<bool, String> {
        let open = crate::mirror::windows().into_iter().find(|(w, shown)| {
            w.device == device
                && shown.pkg.as_deref() == app
                && !matches!(shown.phase, crate::mirror::Phase::Ended(_))
        });
        match open {
            Some((window, _)) => {
                crate::mirror::stop(window);
                Ok(true)
            }
            None => Ok(false),
        }
    }

    fn deck_tiles(&self) -> Vec<Value> {
        crate::deck::config()
            .pages
            .iter()
            .flat_map(|page| page.tiles.iter().map(move |t| (page, t)))
            .map(|(page, t)| {
                let action = serde_json::to_value(&t.action).unwrap_or_default();
                let kind = action.get("kind").and_then(Value::as_str).unwrap_or("").to_owned();
                // Where a tile goes is shown; what it types or runs stays private.
                let target = match kind.as_str() {
                    "open_url" => action.get("url").cloned(),
                    "launch_app" => action.get("path").cloned(),
                    "shortcut" => Some(json!({ "key": action.get("key"), "mods": action.get("mods") })),
                    _ => None,
                };
                json!({
                    "id": t.id,
                    "page": nectarlink_actions::untrusted::clean(&page.name, 80),
                    "label": nectarlink_actions::untrusted::clean(&t.label, 80),
                    "does": kind,
                    "target": target,
                })
            })
            .collect()
    }

    fn deck_tile(&self, tile: &str) -> Option<DeckTile> {
        crate::deck::current_tile(tile).map(|t| DeckTile { label: t.label, action: t.action })
    }

    fn deck_tile_details(&self, tile: &DeckTile) -> Vec<(String, String)> {
        tile_details(tile)
    }

    fn deck_run(&self, tile: &str) -> Result<(), String> {
        // The gateway has checked the tile and asked the user as it needed;
        // a restart is refused here too, whatever reached this far.
        let found = crate::deck::current_tile(tile)
            .ok_or_else(|| "There's no Deck tile with that id. See deck_tiles.".to_owned())?;
        agent_may_run(&found.action)?;
        crate::deck::execute_tile(tile)
    }

    fn calls(&self) -> Vec<(DeviceId, Value)> {
        crate::calls::all()
            .into_iter()
            .map(|(d, c, ringing)| {
                (
                    d,
                    json!({
                        "id": c.id,
                        "state": c.state,
                        "incoming": c.incoming,
                        "ringing": ringing,
                        "number": c.number.as_deref().map(|n| nectarlink_actions::untrusted::clean(n, 40)),
                        "name": c.name.as_deref().map(|n| nectarlink_actions::untrusted::clean(n, 80)),
                    }),
                )
            })
            .collect()
    }
}

/// An agent's name as the user gave it; the local automation API goes by the name it has in
/// Settings.
pub fn shown_name(name: &str) -> String {
    if name == nectarlink_actions::store::API_NAME {
        crate::i18n::tr!("SettingsPage", "Local automation API")
    } else {
        name.to_owned()
    }
}

/// The toast group of agent confirmations. A device ID is 52 characters, so
/// it can't be one.
pub const TOAST_GROUP: &str = "agents";

/// Action button on a confirmation toast: opens NectarLink to the confirmation
/// window. Allowing and denying stay in the app, never on the toast.
pub const ACTION_OPEN: &str = "open";

/// The toast key of confirmation `id`: one toast per request, so each goes
/// when its own request ends.
fn confirm_toast_key(id: &str) -> String {
    format!("confirm:{id}")
}

/// A toast, so the user notices a request while the window is hidden. It
/// only points to the app: allowing stays in the confirmation window.
fn confirm_toast(id: &str, client: &str, title: &str) -> crate::platform::toast::Toast {
    crate::platform::toast::Toast {
        device: TOAST_GROUP.into(),
        key: confirm_toast_key(id),
        title: crate::i18n::tr!("Agents", "%1 is asking", client),
        body: crate::i18n::tr!("Agents", "%1. Open NectarLink to allow or deny it.", title),
        attribution: "NectarLink".into(),
        icon: None,
        image: None,
        // Linux servers already offer an "Open" default action for every
        // notification; a second one would show twice.
        actions: if cfg!(target_os = "linux") {
            Vec::new()
        } else {
            vec![(ACTION_OPEN.into(), crate::i18n::tr!("Notifications", "Open"))]
        },
        reply: None,
        silent: false,
        progress: None,
        call: false,
        persistent: true,
    }
}

// ---- For Settings and the confirmation window ----

/// Gives the request `id` the pictures of the photos it's about: those on this PC, and the
/// others from the phone. One that doesn't come stays out, and the window says so.
async fn show_previews(pending: Arc<Mutex<Vec<Pending>>>, id: String, device: DeviceId, ids: Vec<String>) {
    let on_disk = |ids: &[String]| -> HashMap<String, PathBuf> {
        let path = |id: &String| (id.clone(), crate::photos::thumb_path(device, id));
        ids.iter().map(path).filter(|(_, path)| path.is_file()).collect()
    };
    let here = on_disk(&ids);
    let missing: Vec<String> = ids.iter().filter(|id| !here.contains_key(*id)).cloned().collect();
    if let Some(node) = core_host::node().filter(|_| !missing.is_empty()) {
        let fetch = async {
            for batch in missing.chunks(nectarlink_core::PHOTO_MAX_THUMB_BATCH) {
                let thumbs = match node.photo_thumbs(device, batch.to_vec()).await {
                    Ok(thumbs) => thumbs,
                    Err(e) => {
                        tracing::debug!(error = %e, "can't fetch the pictures for an agent's request");
                        return;
                    }
                };
                for thumb in thumbs.iter().filter(|t| batch.contains(&t.id)) {
                    crate::photos::write_thumb(device, &thumb.id, &thumb.data);
                }
            }
        };
        let _ = tokio::time::timeout(PREVIEWS_WAIT, fetch).await;
    }
    let found = on_disk(&ids);
    if let Some(p) = lock(&pending).iter_mut().find(|p| p.request.id == id) {
        p.previews = Some(found);
    }
    core_host::host().hub.changed(Changes::AGENTS);
}

/// The confirmation on screen, if any, and the pictures of the photos it's about, by ID, once
/// they're here.
pub fn current_confirmation() -> Option<(ConfirmRequest, Option<HashMap<String, PathBuf>>)> {
    running().and_then(|a| lock(&a.pending).first().map(|p| (p.request.clone(), p.previews.clone())))
}

/// The user's answer to confirmation `id`.
pub fn answer(id: &str, decision: Decision) {
    let Some(a) = agents() else { return };
    let taken = {
        let mut pending = lock(&a.pending);
        pending.iter().position(|p| p.request.id == id).map(|i| pending.remove(i))
    };
    if let Some(p) = taken {
        let _ = p.answer.send(decision);
    }
    core_host::host().hub.changed(Changes::AGENTS);
}

/// Closes every waiting request when the app quits. Nobody said no, so they
/// end as unanswered: a denial would tell the agent
/// the user refused, and three of them pause it.
fn close_all(a: &Agents) {
    end_unanswered(&a.pending, |_| true);
}

/// Ends the requests `which` names, as unanswered.
fn end_unanswered(pending: &Mutex<Vec<Pending>>, which: impl Fn(&Pending) -> bool) {
    let ended: Vec<Pending> = {
        let mut pending = lock(pending);
        let (ended, kept) = pending.drain(..).partition(|p| which(p));
        *pending = kept;
        ended
    };
    for p in ended {
        let _ = p.answer.send(Decision::Expired);
    }
}

/// Lets agents kept to the device `old` use `new`, the same one paired again.
/// Without agents there's no database, and none is made for this.
pub fn move_device(old: DeviceId, new: DeviceId) -> bool {
    if !has_database() {
        return false;
    }
    let Some(a) = agents() else { return false };
    let moved = a.gateway.store().move_device(&old.to_string(), &new.to_string()).unwrap_or_else(|e| {
        tracing::warn!(error = %e, "can't move an agent's devices");
        false
    });
    if moved {
        core_host::host().hub.changed(Changes::AGENTS);
    }
    moved
}

pub fn clients() -> Vec<Client> {
    agents().and_then(|a| a.gateway.store().clients().ok()).unwrap_or_default()
}

/// Adds an agent with `grants` and writes its token file. Returns the client.
pub fn add_client(
    label: &str,
    display_name: &str,
    kind: &str,
    grants: &std::collections::BTreeSet<Grant>,
) -> Result<Client, String> {
    let a = agents().ok_or("agent access isn't available")?;
    if !label_ok(label) {
        return Err("invalid name".into());
    }
    let (client, token) =
        a.gateway.store().create_client(label, display_name, kind, grants).map_err(|e| e.to_string())?;
    if let Err(e) = write_token_file(label, &token) {
        let _ = a.gateway.store().delete_client(&client.id);
        return Err(e.to_string());
    }
    core_host::host().hub.changed(Changes::AGENTS);
    Ok(client)
}

fn write_token_file(label: &str, token: &str) -> std::io::Result<()> {
    use std::io::Write;
    let dir = agents_dir(&core_host::host().data_dir);
    make_private_dir(&dir)?;
    let mut f = crate::settings::create_private_file(&dir.join(format!("{label}.token")))?;
    f.write_all(token.as_bytes())
}

pub fn remove_client(id: &str) {
    let Some(a) = agents() else { return };
    if let Ok(Some(c)) = a.gateway.store().client(id) {
        let _ = a.gateway.store().delete_client(id);
        let _ =
            std::fs::remove_file(agents_dir(&core_host::host().data_dir).join(format!("{}.token", c.label)));
        a.gateway.client_changed(id);
    }
    core_host::host().hub.changed(Changes::AGENTS);
}

/// Changes a client's settings with `f`.
pub fn update_client(id: &str, f: impl FnOnce(&mut Client)) {
    let Some(a) = agents() else { return };
    match a.gateway.store().change_client(id, f) {
        // Paused, its tools show nothing either.
        Ok(Some(client)) if client.is_api() && client.paused => crate::island_status::clear(),
        Ok(_) => {}
        Err(e) => tracing::warn!(error = %e, "can't save an agent's settings"),
    }
    a.gateway.client_changed(id);
    core_host::host().hub.changed(Changes::AGENTS);
}

/// The programs the user was asked about for Nectar Island.
pub fn island_programs() -> Vec<IslandProgram> {
    agents().and_then(|a| a.gateway.store().island_programs().ok()).unwrap_or_default()
}

/// Turns `program` on or off in Nectar Island. Off, what it shows goes at once.
pub fn allow_island_program(program: &str, allowed: bool) {
    let Some(a) = agents() else { return };
    if let Err(e) = a.gateway.store().set_island_program(program, allowed) {
        tracing::warn!(error = %e, "can't save a program in Nectar Island");
    }
    if !allowed {
        crate::island_status::take_away(program);
    }
    core_host::host().hub.changed(Changes::AGENTS);
}

/// Forgets `program`: it's asked about when it comes again.
pub fn remove_island_program(program: &str) {
    let Some(a) = agents() else { return };
    if let Err(e) = a.gateway.store().remove_island_program(program) {
        tracing::warn!(error = %e, "can't remove a program in Nectar Island");
    }
    crate::island_status::take_away(program);
    core_host::host().hub.changed(Changes::AGENTS);
}

/// The folders agents may send files from without asking.
pub fn send_folders() -> Vec<PathBuf> {
    agents().and_then(|a| a.gateway.store().send_folders().ok()).unwrap_or_default()
}

/// Lets agents send files from `folder` without asking, or says in the app why
/// it can't be one of those.
pub fn add_send_folder(folder: &Path) {
    use nectarlink_actions::folders::{Refused, add, choose};

    let Some(a) = agents() else { return };
    let added = match choose(folder) {
        Ok(folder) => add(a.gateway.store(), &folder).map_err(|e| {
            tracing::warn!(error = %e, "can't save a folder agents may send from");
            crate::i18n::tr!("Agents", "The folder couldn't be saved. Try again.")
        }),
        Err(Refused::NotAFolder) => Err(crate::i18n::tr!("Agents", "That folder isn't there any more.")),
        Err(Refused::Network) => {
            Err(crate::i18n::tr!("Agents", "Choose a folder on this PC, not one on the network."))
        }
        Err(Refused::Private) => {
            Err(crate::i18n::tr!("Agents", "That folder holds keys or logins, so agents can't use it."))
        }
        Err(Refused::TooWide) => {
            Err(crate::i18n::tr!("Agents", "That's too much to share. Choose a folder inside it."))
        }
    };
    match added {
        Ok(()) => core_host::host().hub.changed(Changes::AGENTS),
        Err(why) => crate::bridge::app::show_message(why),
    }
}

/// Agents ask again before they send a file from `folder`.
pub fn remove_send_folder(folder: &Path) {
    let Some(a) = agents() else { return };
    if let Err(e) = a.gateway.store().remove_send_folder(folder) {
        tracing::warn!(error = %e, "can't remove a folder agents may send from");
    }
    core_host::host().hub.changed(Changes::AGENTS);
}

/// The newest activity, of every agent or only of `client`.
pub fn activity(client: Option<&str>, limit: usize) -> Vec<nectarlink_actions::Activity> {
    agents().and_then(|a| a.gateway.store().activity(client, limit).ok()).unwrap_or_default()
}

pub fn clear_activity() {
    if has_database()
        && let Some(a) = agents()
    {
        match a.gateway.store().clear_activity() {
            Ok(()) => {
                // Nothing is sealed with it any more, so an unreadable one can go.
                if let Some(key) = activity_key() {
                    key.replace_unreadable();
                }
                crate::notification_store::remove_aside(&core_host::host().data_dir, ACTIVITY_KEY_FILE);
            }
            Err(e) => tracing::warn!(error = %e, "can't clear the agents' activity"),
        }
    }
    core_host::host().hub.changed(Changes::AGENTS);
}

/// The port agents connect to, while agent access is on.
pub fn port() -> Option<u16> {
    running().and_then(|a| lock(&a.server).as_ref().map(|s| s.port))
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Agents can't restart the PC ([`ActionHost::pc_power`] above), and a Deck
/// tile mustn't get around that, not even from inside a hand-edited macro.
fn agent_may_run(action: &nectarlink_core::DeckAction) -> Result<(), String> {
    if TileEffects::of(action).restarts {
        return Err("PC restart is unavailable to agents".into());
    }
    Ok(())
}

/// The phones' notifications an agent may see: none from apps set to Hidden.
fn visible_notifications(state: &crate::state::AppState) -> Vec<(DeviceId, Notification)> {
    state
        .notifications
        .iter()
        .filter(|n| state.app_rule(&n.notification.app) != crate::state::AppRule::Hidden)
        .map(|n| (n.device, n.notification.clone()))
        .collect()
}

/// The phones' notification history an agent may see: none from apps set to Hidden.
fn visible_notification_history(state: &crate::state::AppState) -> Vec<(DeviceId, Notification)> {
    state
        .history
        .iter()
        .filter(|h| state.app_rule(&h.notification.app) != crate::state::AppRule::Hidden)
        .map(|h| (h.device, h.notification.clone()))
        .collect()
}

/// Extracts the app package name from a notification-backed chat thread ID
/// (`chat:<app>:<title>`).
fn chat_thread_app(thread: &str) -> Option<&str> {
    let rest = thread.strip_prefix("chat:")?;
    let (app, _) = rest.split_once(':')?;
    (!app.is_empty()).then_some(app)
}

/// Whether notification `key` on `device` belongs to an app set to Hidden.
fn hidden_notification_key(state: &crate::state::AppState, device: DeviceId, key: &str) -> bool {
    if let Some(view) = state.notifications.iter().find(|n| n.device == device && n.notification.key == key) {
        return state.app_rule(&view.notification.app) == crate::state::AppRule::Hidden;
    }
    if let Some(entry) = state.history.iter().find(|h| h.device == device && h.notification.key == key) {
        return state.app_rule(&entry.notification.app) == crate::state::AppRule::Hidden;
    }
    // Android StatusBarNotification keys are `<userId>|<package>|<id>|<tag>|<uid>`.
    let mut parts = key.split('|');
    if let (Some(_), Some(pkg), Some(_)) = (parts.next(), parts.next(), parts.next())
        && !pkg.is_empty()
    {
        return state.app_rule(pkg) == crate::state::AppRule::Hidden;
    }
    false
}

/// Tracks hidden notification keys and returns whether `event` may reach
/// `events.wait`: notifications and notification-backed chat updates from apps
/// set to Hidden stay out, even when notification history is disabled.
fn filter_event(state: &crate::state::AppState, hidden_keys: &mut HiddenKeys, event: &NodeEvent) -> bool {
    match event {
        NodeEvent::NotificationsReset { device, items } => {
            hidden_keys.remove_device(*device);
            for n in items {
                if state.app_rule(&n.app) == crate::state::AppRule::Hidden {
                    hidden_keys.insert(*device, n.key.clone());
                }
            }
            true
        }
        NodeEvent::DeviceRemoved(device) => {
            hidden_keys.remove_device(*device);
            true
        }
        NodeEvent::NotificationPosted { device, notification } => {
            if state.app_rule(&notification.app) == crate::state::AppRule::Hidden {
                hidden_keys.insert(*device, notification.key.clone());
                false
            } else {
                true
            }
        }
        NodeEvent::NotificationRemoved { device, key } => {
            let was_hidden = hidden_keys.take(*device, key);
            !was_hidden && !hidden_notification_key(state, *device, key)
        }
        NodeEvent::SmsChanged { thread: Some(thread), .. } => {
            !chat_thread_app(thread).is_some_and(|app| state.app_rule(app) == crate::state::AppRule::Hidden)
        }
        _ => true,
    }
}

/// The confirmation window's lines for an agent pressing `tile`, in the
/// app's language: [`nectarlink_actions::deck::details`], translated.
fn tile_details(tile: &DeckTile) -> Vec<(String, String)> {
    use nectarlink_actions::deck::Does;

    let mut lines =
        vec![(crate::i18n::tr!("Agents", "Tile"), nectarlink_actions::deck::shown_label(&tile.label))];
    for does in nectarlink_actions::deck::does(&tile.action) {
        let does = match does {
            Does::ShutsDown => crate::i18n::tr!("Agents", "Shuts down the PC"),
            Does::RunsCommand => crate::i18n::tr!("Agents", "Runs a command"),
            Does::RunsSteps => crate::i18n::tr!("Agents", "Runs steps that include a command"),
            Does::TypesText => crate::i18n::tr!("Agents", "Types text"),
            Does::OpensPhoneApps => crate::i18n::tr!("Agents", "Opens apps from the phone"),
            Does::Opens(what) => crate::i18n::tr!("Agents", "Opens %1", what),
            Does::Presses(keys) => crate::i18n::tr!("Agents", "Presses %1", keys),
        };
        lines.push((crate::i18n::tr!("Agents", "Does"), does));
    }
    if let Some(commands) = nectarlink_actions::deck::shown_commands(&tile.action) {
        lines.push((crate::i18n::tr!("Agents", "Command"), commands));
    }
    lines
}

#[cfg(test)]
mod tests {
    use nectarlink_actions::deck::DeckTile;
    use nectarlink_core::{DeckAction, DeviceId, MacroStep, NodeEvent, Notification};

    use crate::state::{AppRule, AppState};

    use super::{
        ACTION_OPEN, Gate, HiddenKeys, TOAST_GROUP, agent_may_run, bind, confirm_toast, filter_event,
        tile_details, visible_notification_history, visible_notifications,
    };

    /// #1347: the toast had no group, so Linux dropped it, and nothing took
    /// it down once the request ended. It now stays on screen until answered
    /// or ended, with only an Open button pointing back to the app.
    #[test]
    fn confirmation_toast_has_its_own_group_and_key() {
        let first = confirm_toast("cf_1", "Claude", "Lock the PC");
        let second = confirm_toast("cf_2", "Claude", "Lock the PC");
        assert_eq!(first.device, TOAST_GROUP);
        assert!(!first.device.trim().is_empty() && !first.key.trim().is_empty());
        assert!(first.device.parse::<DeviceId>().is_err(), "can't be taken for a device");
        assert_ne!(first.key, second.key, "each request has its own toast");
        assert!(first.persistent, "stays on screen until answered or ended");
        assert!(!first.call);
        if cfg!(target_os = "linux") {
            assert!(first.actions.is_empty(), "the server's default action opens the app");
        } else {
            assert_eq!(
                first.actions.len(),
                1,
                "only opens the app; allowing stays in the confirmation window"
            );
            assert_eq!(first.actions[0].0, ACTION_OPEN);
            assert!(!first.actions[0].1.is_empty());
        }
        assert!(first.reply.is_none(), "allowing stays in the app");
    }

    /// #1277: Windows can hold 53321 for Hyper-V, WSL or Docker, or another
    /// app can; agent access then takes any free port instead of none.
    #[test]
    fn agent_access_takes_another_port_when_its_own_is_taken() {
        let holder = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let taken = holder.local_addr().unwrap().port();
        let listener = bind(taken).unwrap();
        let port = listener.local_addr().unwrap().port();
        assert_ne!(port, taken);
        assert!(listener.local_addr().unwrap().ip().is_loopback());
        assert!(std::net::TcpStream::connect(("127.0.0.1", port)).is_ok());
        drop(listener);
        // A free port is used as asked.
        drop(holder);
        assert_eq!(bind(taken).unwrap().local_addr().unwrap().port(), taken);
    }

    /// The shapes `nectarlink-agent` reads (core/nectarlink-mcp/src/client.rs,
    /// `gateway_port`).
    #[test]
    fn server_file_says_which_state_agent_access_is_in() {
        assert_eq!(Gate::Listening(61873).to_json(7), serde_json::json!({ "port": 61873, "pid": 7 }));
        assert_eq!(Gate::Off.to_json(7), serde_json::json!({ "access": "off", "pid": 7 }));
        assert_eq!(
            Gate::Failed("access denied".into()).to_json(7),
            serde_json::json!({ "error": "access denied", "pid": 7 })
        );
    }

    #[test]
    fn agents_cant_restart_the_pc_through_a_deck_tile() {
        assert!(agent_may_run(&DeckAction::RestartPc).is_err());
        assert!(agent_may_run(&DeckAction::MediaPlayPause).is_ok());
        // The gateway asks every time and checks pc.power before a shut down.
        assert!(agent_may_run(&DeckAction::ShutDownPc).is_ok());
        // A macro or toggle can't hold a restart in the first place, and one
        // that somehow does is still refused.
        assert!(!DeckAction::RestartPc.fits_in_macro());
        let odd = DeckAction::Macro { steps: vec![MacroStep { action: DeckAction::RestartPc, delay_ms: 0 }] };
        assert!(agent_may_run(&odd).is_err());
    }

    #[test]
    fn the_confirmation_names_the_tile_and_what_it_does() {
        // With no translation loaded the app's lines are the gateway's own.
        for tile in [
            DeckTile {
                label: "Back up".into(),
                action: DeckAction::RunCommand { command: "backup.bat".into() },
            },
            DeckTile { label: "Night".into(), action: DeckAction::ShutDownPc },
            DeckTile {
                label: "VPN".into(),
                action: DeckAction::Toggle {
                    on: Box::new(DeckAction::RunCommand { command: "vpn up".into() }),
                    off: Box::new(DeckAction::MicMute),
                },
            },
            DeckTile { label: "Play".into(), action: DeckAction::MediaPlayPause },
            DeckTile { label: "Sign".into(), action: DeckAction::TypeText { text: "me".into() } },
            DeckTile { label: "Site".into(), action: DeckAction::OpenUrl { url: "https://a.b/%1".into() } },
            DeckTile {
                label: "Copy".into(),
                action: DeckAction::Shortcut { key: "c".into(), mods: vec![nectarlink_core::KeyMod::Ctrl] },
            },
        ] {
            assert_eq!(tile_details(&tile), nectarlink_actions::deck::details(&tile), "{}", tile.label);
        }
    }

    #[test]
    fn visible_notifications_skips_hidden_apps() {
        let mut state = AppState::default();
        let phone = DeviceId([1; 32]);
        let note = |key: &str, app: &str, when: i64| Notification {
            key: key.into(),
            app: app.into(),
            app_name: app.into(),
            title: Some(key.to_owned()),
            text: Some("body".into()),
            sub: None,
            when,
            actions: Vec::new(),
            silent: false,
            ongoing: false,
            sounded: false,
            lock_screen: Default::default(),
            icon: None,
            image: None,
            live: None,
            conversation: None,
        };

        state.set_history_enabled(true);
        state.set_app_rule("com.quiet", AppRule::Quiet);
        state.set_app_rule("com.hidden", AppRule::Hidden);
        state.apply(&NodeEvent::NotificationPosted {
            device: phone,
            notification: note("k-show", "com.show", 300),
        });
        state.apply(&NodeEvent::NotificationPosted {
            device: phone,
            notification: note("k-quiet", "com.quiet", 200),
        });
        state.apply(&NodeEvent::NotificationPosted {
            device: phone,
            notification: note("k-hidden", "com.hidden", 100),
        });

        let keys: Vec<String> = visible_notifications(&state).into_iter().map(|(_, n)| n.key).collect();
        assert_eq!(keys, ["k-show", "k-quiet"]);
    }

    #[test]
    fn visible_notification_history_and_events_skip_hidden_apps() {
        let mut state = AppState::default();
        let phone = DeviceId([1; 32]);
        let note = |key: &str, app: &str, when: i64| Notification {
            key: key.into(),
            app: app.into(),
            app_name: app.into(),
            title: Some(key.to_owned()),
            text: Some("body".into()),
            sub: None,
            when,
            actions: Vec::new(),
            silent: false,
            ongoing: false,
            sounded: false,
            lock_screen: Default::default(),
            icon: None,
            image: None,
            live: None,
            conversation: None,
        };

        state.set_history_enabled(true);
        state.set_app_rule("com.quiet", AppRule::Quiet);
        state.set_app_rule("com.hidden", AppRule::Hidden);

        let show_ev =
            NodeEvent::NotificationPosted { device: phone, notification: note("k-show", "com.show", 100) };
        let quiet_ev =
            NodeEvent::NotificationPosted { device: phone, notification: note("k-quiet", "com.quiet", 200) };
        let hidden_ev = NodeEvent::NotificationPosted {
            device: phone,
            notification: note("k-hidden", "com.hidden", 300),
        };

        let mut hidden_keys = HiddenKeys::default();
        assert!(filter_event(&state, &mut hidden_keys, &show_ev));
        assert!(filter_event(&state, &mut hidden_keys, &quiet_ev));
        assert!(!filter_event(&state, &mut hidden_keys, &hidden_ev));

        for ev in [&show_ev, &quiet_ev, &hidden_ev] {
            state.apply(ev);
        }
        for key in ["k-show", "k-quiet", "k-hidden"] {
            state.apply(&NodeEvent::NotificationRemoved { device: phone, key: key.into() });
        }

        let keys: Vec<String> =
            visible_notification_history(&state).into_iter().map(|(_, n)| n.key).collect();
        assert_eq!(keys, ["k-quiet", "k-show"]);

        // Removed notifications and chat SmsChanged events from hidden apps stay out,
        // even after history is disabled.
        state.set_history_enabled(false);
        assert!(filter_event(
            &state,
            &mut hidden_keys,
            &NodeEvent::NotificationRemoved { device: phone, key: "k-show".into() }
        ));
        assert!(!filter_event(
            &state,
            &mut hidden_keys,
            &NodeEvent::NotificationRemoved { device: phone, key: "k-hidden".into() }
        ));
        assert!(!filter_event(
            &state,
            &mut hidden_keys,
            &NodeEvent::NotificationRemoved { device: phone, key: "0|com.hidden|42|null|10123".into() }
        ));
        assert!(filter_event(
            &state,
            &mut hidden_keys,
            &NodeEvent::SmsChanged { device: phone, thread: Some("chat:com.show:alice".into()) }
        ));
        assert!(!filter_event(
            &state,
            &mut hidden_keys,
            &NodeEvent::SmsChanged { device: phone, thread: Some("chat:com.hidden:alice".into()) }
        ));
        assert!(filter_event(
            &state,
            &mut hidden_keys,
            &NodeEvent::SmsChanged { device: phone, thread: Some("sms-thread-7".into()) }
        ));
    }
}
