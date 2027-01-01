// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

/// Handle to a running loopback API server instance.
#[derive(Debug)]
pub struct ServerHandle {
    pub(super) port: u16,
    pub(super) shutdown: Option<oneshot::Sender<()>>,
    pub(super) task: Option<tokio::task::JoinHandle<()>>,
}

impl ServerHandle {
    /// Stops the server loop.
    pub fn stop(&mut self) {
        if let Some(tx) = self.shutdown.take() {
            let _ = tx.send(());
        }
    }

    fn stop_and_take_task(&mut self) -> Option<tokio::task::JoinHandle<()>> {
        self.stop();
        self.task.take()
    }
}

impl Drop for ServerHandle {
    fn drop(&mut self) {
        self.stop();
    }
}

/// How the API stands, for Settings.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ApiState {
    #[default]
    Off,
    Starting,
    Listening,
    /// Another program, or the system, has its port.
    PortTaken,
    Failed,
}

impl ApiState {
    /// As `Preferences.localApiState` has it.
    pub fn as_str(self) -> &'static str {
        match self {
            ApiState::Off => "off",
            ApiState::Starting => "starting",
            ApiState::Listening => "listening",
            ApiState::PortTaken => "taken",
            ApiState::Failed => "failed",
        }
    }
}

pub fn state() -> ApiState {
    running_slot().lock().unwrap_or_else(|e| e.into_inner()).state
}

/// Tells Settings to look at [`state`] again. Not while the slot is locked.
fn state_changed() {
    #[cfg(not(test))]
    crate::core_host::host().hub.changed(crate::state::Changes::PREFS);
}

#[derive(Default)]
pub(super) struct ServerSlot {
    state: ApiState,
    /// Bumped on every intent change (start, port change, or immediate stop)
    /// so pending async starts from older intents never publish or overwrite
    /// `api-token.json`.
    generation: u64,
    pub(super) handle: Option<ServerHandle>,
    /// Accept loops already told to stop whose listeners may still be closing.
    stopping: Vec<tokio::task::JoinHandle<()>>,
    /// Latest intended listening port (`None` when stopped/disabled).
    desired: Option<u16>,
}

pub(super) static RUNNING: OnceLock<Mutex<ServerSlot>> = OnceLock::new();
impl ServerSlot {
    /// Which start this is: it changes when the API is turned off, or starts again.
    pub(super) fn generation(&self) -> u64 {
        self.generation
    }
}

static TOKEN_LOCK: Mutex<()> = Mutex::new(());
static LIFECYCLE_LOCK: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();

pub(super) fn running_slot() -> &'static Mutex<ServerSlot> {
    RUNNING.get_or_init(|| Mutex::new(ServerSlot::default()))
}

fn lifecycle_lock() -> &'static tokio::sync::Mutex<()> {
    LIFECYCLE_LOCK.get_or_init(|| tokio::sync::Mutex::new(()))
}

/// Synchronizes the running localhost API server with `desktop-settings.json`.
pub fn sync_from_settings() {
    let data_dir = crate::core_host::host().data_dir.clone();
    let settings = Settings::load(&data_dir);
    apply_settings(&data_dir, &settings);
}

/// Holds the API to `settings` at once: off, it stops answering; private
/// data off, a phone's notifications, messages, calls and photos stop
/// answering. Saving, the token file and starting the server follow off the
/// GUI thread ([`sync_from_settings`] once saved).
pub fn set_switches_now(settings: &Settings) {
    leave::set_on(settings.local_api_enabled);
    set_private(settings.local_api_enabled && settings.local_api_private);
    if !settings.local_api_enabled {
        stop();
    }
}

/// Initializes the localhost API server from `settings` on startup.
pub fn init(settings: &Settings) {
    let data_dir = crate::core_host::host().data_dir.clone();
    apply_settings(&data_dir, settings);
}

/// Stops the running localhost API server, if any, and invalidates any
/// in-flight start so it cannot publish afterwards.
pub fn stop() {
    let mut slot = running_slot().lock().unwrap_or_else(|e| e.into_inner());
    slot.generation = slot.generation.wrapping_add(1);
    slot.desired = None;
    let was = std::mem::take(&mut slot.state);
    if let Some(mut handle) = slot.handle.take()
        && let Some(task) = handle.stop_and_take_task()
    {
        slot.stopping.push(task);
    }
    drop(slot);
    if was != ApiState::Off {
        state_changed();
    }
}

/// Whether a phone's notifications, messages, call history and photos answer
/// (`localApiPrivate`, its own switch, off by default): the low bit. Every
/// change moves the whole value on, so a read that started before the switch
/// went off (or off and on again) can tell, and answers nothing.
static PRIVATE: AtomicU64 = AtomicU64::new(0);

pub(super) fn set_private(allowed: bool) {
    let _ = PRIVATE.try_update(Ordering::AcqRel, Ordering::Acquire, |now| {
        (now & 1 != u64::from(allowed)).then(|| now.wrapping_add(1))
    });
}

/// While private reads are allowed, which time they've been turned on.
pub(super) fn private_epoch() -> Option<u64> {
    let now = PRIVATE.load(Ordering::Acquire);
    (now & 1 == 1).then_some(now)
}

fn is_current_generation(generation: u64) -> bool {
    running_slot().lock().unwrap_or_else(|e| e.into_inner()).generation == generation
}

/// Ends the start `generation` as `state`, unless a newer one took over. The token file goes:
/// tools would send its token to whoever has the port.
fn give_up(data_dir: &Path, generation: u64, state: ApiState) {
    let _token_guard = TOKEN_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut slot = running_slot().lock().unwrap_or_else(|e| e.into_inner());
    if slot.generation != generation {
        return;
    }
    slot.desired = None;
    slot.state = state;
    drop(slot);
    remove_token_file(data_dir);
    state_changed();
}

pub(super) async fn drain_stopping() {
    let tasks = {
        let mut slot = running_slot().lock().unwrap_or_else(|e| e.into_inner());
        std::mem::take(&mut slot.stopping)
    };
    for task in tasks {
        let _ = task.await;
    }
}

pub(super) fn disable_and_remove_token(data_dir: &Path) {
    let _token_guard = TOKEN_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    stop();
    remove_token_file(data_dir);
}

pub(super) fn begin_start(data_dir: &Path, port: u16) -> Option<u64> {
    let _token_guard = TOKEN_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let has_token = read_token_file(data_dir).is_some_and(|tf| tf.port == port);
    let mut slot = running_slot().lock().unwrap_or_else(|e| e.into_inner());
    if slot.desired == Some(port) {
        if slot.handle.as_ref().is_some_and(|h| h.port == port) && has_token {
            return None;
        }
        slot.handle.as_ref()?;
    }
    slot.generation = slot.generation.wrapping_add(1);
    slot.desired = Some(port);
    slot.state = ApiState::Starting;
    if let Some(mut handle) = slot.handle.take()
        && let Some(task) = handle.stop_and_take_task()
    {
        slot.stopping.push(task);
    }
    let generation = slot.generation;
    drop(slot);
    state_changed();
    Some(generation)
}

pub(super) async fn finish_start(dir: PathBuf, port: u16, generation: u64) {
    let _serial = lifecycle_lock().lock().await;
    if !is_current_generation(generation) {
        return;
    }
    drain_stopping().await;
    if !is_current_generation(generation) {
        return;
    }
    // The last one, which tools may have kept. When another program had the port it's gone
    // ([`give_up`]): that one can have been sent it.
    let kept = {
        let _token_guard = TOKEN_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        read_token_file(&dir).map(|existing| existing.token)
    };
    let Some(token) = kept.or_else(generate_token) else {
        tracing::warn!("can't write api-token.json: no secure random source");
        give_up(&dir, generation, ApiState::Failed);
        return;
    };
    match start_on_port(port, token.clone()).await {
        Ok((addr, handle)) => {
            let mut unwritten = false;
            let unused = {
                let _token_guard = TOKEN_LOCK.lock().unwrap_or_else(|e| e.into_inner());
                if !is_current_generation(generation) {
                    Some(handle)
                } else if let Err(e) = write_token_file(&dir, addr.port(), &token) {
                    tracing::warn!(error = %e, "can't write api-token.json");
                    unwritten = true;
                    Some(handle)
                } else {
                    let mut slot = running_slot().lock().unwrap_or_else(|e| e.into_inner());
                    if slot.generation == generation {
                        slot.handle = Some(handle);
                        slot.state = ApiState::Listening;
                        None
                    } else {
                        let should_remove = slot.desired.is_none();
                        drop(slot);
                        if should_remove {
                            remove_token_file(&dir);
                        }
                        Some(handle)
                    }
                }
            };
            if unwritten {
                give_up(&dir, generation, ApiState::Failed);
            }
            if let Some(mut unused) = unused {
                if let Some(task) = unused.stop_and_take_task() {
                    let _ = task.await;
                }
                return;
            }
            state_changed();
            tracing::info!(%addr, "started local automation API");
        }
        Err(e) => {
            tracing::warn!(port, error = %e, "can't bind local automation API");
            // Windows keeps blocks of ports for Hyper-V and WSL, and says "permission denied".
            let taken = matches!(
                e.kind(),
                std::io::ErrorKind::AddrInUse
                    | std::io::ErrorKind::PermissionDenied
                    | std::io::ErrorKind::AddrNotAvailable
            );
            give_up(&dir, generation, if taken { ApiState::PortTaken } else { ApiState::Failed });
        }
    }
}

fn apply_settings(data_dir: &Path, settings: &Settings) {
    leave::set_on(settings.local_api_enabled);
    set_private(settings.local_api_enabled && settings.local_api_private);
    let port = if settings.local_api_port == 0 { DEFAULT_PORT } else { settings.local_api_port };
    if !settings.local_api_enabled {
        disable_and_remove_token(data_dir);
        return;
    }
    if let Some(generation) = begin_start(data_dir, port) {
        crate::core_host::spawn(finish_start(data_dir.to_path_buf(), port, generation));
    }
}

/// How long to wait after a connection couldn't be taken.
const ACCEPT_PAUSE: Duration = Duration::from_millis(100);

/// Starts the localhost HTTP/JSON server on `127.0.0.1:<port>` (pass `0` in
/// tests for an OS-assigned ephemeral port).
pub async fn start_on_port(port: u16, token: String) -> std::io::Result<(SocketAddr, ServerHandle)> {
    let listener = TcpListener::bind(("127.0.0.1", port)).await?;
    let addr = listener.local_addr()?;
    let actual_port = addr.port();
    let (tx, mut rx) = oneshot::channel::<()>();
    let permits = Arc::new(Semaphore::new(MAX_CONCURRENT_CONNECTIONS));
    let spare = Arc::new(Semaphore::new(MAX_TURNED_AWAY));

    let task = tokio::spawn(async move {
        loop {
            tokio::select! {
                _ = &mut rx => break,
                accepted = listener.accept() => {
                    let (stream, _peer) = match accepted {
                        Ok(accepted) => accepted,
                        // Out of file handles, say: it fails at once every time
                        // until some are free.
                        Err(e) => {
                            tracing::debug!(error = %e, "couldn't take a connection");
                            tokio::time::sleep(ACCEPT_PAUSE).await;
                            continue;
                        }
                    };
                    let Ok(permit) = permits.clone().try_acquire_owned() else {
                        turn_away(stream, &spare, json!({ "ok": false, "error": "too_many_requests" }));
                        continue;
                    };
                    let expected_token = token.clone();
                    tokio::spawn(async move {
                        let _permit = permit;
                        let _ = handle_connection(stream, &expected_token).await;
                    });
                }
            }
        }
    });

    Ok((addr, ServerHandle { port: actual_port, shutdown: Some(tx), task: Some(task) }))
}

/// The answer to an authenticated request on `port`, or why there's none.
pub(super) async fn answer(req: HttpRequest, expected_token: &str, port: u16) -> Reply {
    // 1. Reject browser cross-origin requests carrying an `Origin` header.
    if req.headers.contains_key("origin") {
        return (403, "Forbidden", json!({ "ok": false, "error": "forbidden" }));
    }

    // 2. Without its token: the widget command asks whether this is NectarLink.
    if (req.method.as_str(), req.path.as_str()) == ("GET", "/v1/hello") {
        let nonce = req.query.get("nonce").map(String::as_str).unwrap_or_default();
        let hash = nectarlink_actions::store::token_hash(expected_token);
        return match nectarlink_actions::hello::api_proof(&hash, nonce, port) {
            Some(proof) => (200, "OK", json!({ "ok": true, "proof": proof })),
            None => (400, "Bad Request", json!({ "ok": false, "error": "invalid_nonce" })),
        };
    }

    // 3. Verify `Authorization: Bearer <token>` in constant time.
    let provided = req.headers.get("authorization").map(String::as_str).and_then(bearer_token).unwrap_or("");
    if provided.is_empty() || !constant_time_eq(provided, expected_token) {
        return (401, "Unauthorized", json!({ "ok": false, "error": "unauthorized" }));
    }

    let limit = leave::time_for(&req.method, &req.path);
    tokio::time::timeout(limit, route_request(req))
        .await
        .unwrap_or_else(|_| (504, "Gateway Timeout", json!({ "ok": false, "error": "timeout" })))
}
