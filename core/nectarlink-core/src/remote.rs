// SPDX-License-Identifier: MPL-2.0
//! Phone as touchpad, keyboard and presentation remote (`docs/protocol/remote.md`).

use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU32, Ordering},
    },
    time::{Duration, Instant},
};

use bytes::Bytes;
use iroh::endpoint::{RecvStream, SendStream};
pub use nectarlink_protocol::messages::{
    ButtonAction, KeyMod, MagnifyAction, MouseButton, PadRumble, PadState, RemoteInput, SlideAction,
    TouchGesture, held_keys, key_positions, remote_keys,
};
use nectarlink_protocol::{
    DeviceId, Envelope, ErrorCode, ProtocolError,
    messages::{StreamHeader, remote, types},
    read_frame, write_frame,
};

use crate::{Error, NodeEvent, Result, input_drops, node::Shared, session::Session};

/// Capability ID announced by a desktop that can inject mouse, keyboard and
/// presentation input (`docs/protocol/remote.md` §1).
pub const INPUT_INJECT: &str = "input.inject";

/// Capability ID announced by a desktop that can also plug in a game
/// controller for a phone (`docs/protocol/remote.md` §3.1). Offered with
/// [`INPUT_INJECT`], under the same per-device toggle.
pub const INPUT_GAMEPAD: &str = "input.gamepad";
/// A phone that vibrates as a game on the PC asks its controller to
/// (`docs/protocol/remote.md` §3.1).
pub const INPUT_RUMBLE: &str = "input.rumble";
/// A PC that does touchpad gestures (three and four fingers, pinch) the
/// way its own touchpad would.
pub const INPUT_GESTURES: &str = "input.gestures";
/// A PC that zooms its screen with its magnifier for a phone's `magnify`
/// input (`docs/protocol/remote.md` §3.3), under the same per-device toggle.
pub const INPUT_MAGNIFIER: &str = "input.magnifier";
/// A PC that types a key by where it is on the keyboard (`press` input), in
/// its own keyboard language (`docs/protocol/remote.md` §3.4), under the same
/// per-device toggle.
pub const INPUT_POSITIONS: &str = "input.positions";
/// A PC that keeps keys and mouse buttons down for a phone (`hold` input) and
/// takes the keys that came with it (`docs/protocol/remote.md` §3.5), under the
/// same per-device toggle.
pub const INPUT_HOLD: &str = "input.hold";

/// Everything a phone has down on this PC, as its last `hold` said.
#[derive(Clone, PartialEq, Eq)]
pub struct RemoteHold {
    /// The session it came through. A later one has a higher number.
    pub session: u64,
    /// Counts up within the session: an older one must not change anything.
    pub n: u32,
    /// Names of [`held_keys`], without those this version doesn't know.
    pub keys: Vec<&'static str>,
    pub buttons: Vec<MouseButton>,
}

/// Never prints the keys: they're what was typed (protocol v0 §11).
impl std::fmt::Debug for RemoteHold {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "RemoteHold({} keys, {} buttons)", self.keys.len(), self.buttons.len())
    }
}

/// The `hold` messages this device sent in one session.
#[derive(Debug, Default)]
pub(crate) struct HoldSent {
    n: AtomicU32,
    /// Why the PC refused one, until the next [`hold`] tells.
    refused: Mutex<Option<(ErrorCode, String)>>,
}

/// What a PC's platform answers (and the PC sends back as `unsupported`)
/// when its magnifier can't be used right now: on a Mac whose zoom
/// shortcuts are off, or a Linux desktop without one NectarLink drives.
pub const MAGNIFIER_UNAVAILABLE: &str = "screen magnifier unavailable";

/// What a PC's platform answers (and the PC sends back as `unsupported`)
/// when it can't plug in a controller yet: on Windows, the driver for it
/// isn't installed.
pub const PAD_DRIVER_MISSING: &str = "gamepad driver missing";

/// What a Mac answers when Accessibility permission hasn't been granted yet,
/// so it cannot move the pointer or inject keys from another device.
pub const ACCESSIBILITY_REQUIRED: &str = "accessibility permission required";

/// Wire error code sent alongside [`ACCESSIBILITY_REQUIRED`] so the sender
/// keeps its mouse and gets the specific reason.
pub const ERR_ACCESSIBILITY_REQUIRED: &str = "ACCESSIBILITY_REQUIRED";

fn is_pad(event: &RemoteInput) -> bool {
    matches!(event, RemoteInput::Pad { .. } | RemoteInput::PadOff)
}

/// Per-device toggle name on the PC (off by default).
pub(crate) const TOGGLE: &str = "remote_input";

const TIMEOUT: Duration = Duration::from_secs(5);

/// What a PC answers when a phone sends input faster than [`CONTROL_RATE_PER_SEC`].
const RATE_LIMITED: &str = "rate limit exceeded";
/// How long a phone keeps resending an input the PC turned away as too fast
/// (older PCs allowed only 30 at once, then 60 a second), and how long it
/// waits between tries. Inputs go one at a time, so their order is kept.
const RATE_LIMIT_RETRY_FOR: Duration = Duration::from_secs(3);
const RATE_LIMIT_RETRY_AFTER: Duration = Duration::from_millis(25);

/// Maximum rate of incoming datagrams (`move`, `scroll`, `laser`) per peer.
const DATAGRAM_RATE_PER_SEC: f64 = 240.0;
const DATAGRAM_BURST: f64 = 60.0;

/// Maximum rate of incoming control-stream `remote.input` requests per peer.
/// Typing sends one request per key: when voice typing rewrites a sentence,
/// the phone sends a backspace for each character it replaces, one after the
/// other as each is answered (several hundred a second over USB). The limit
/// only stops a runaway flood.
const CONTROL_RATE_PER_SEC: f64 = 500.0;
const CONTROL_BURST: f64 = 500.0;

/// Simple token bucket for per-peer input rate limiting.
#[derive(Debug, Clone)]
pub(crate) struct TokenBucket {
    tokens: f64,
    capacity: f64,
    rate_per_sec: f64,
    last: Instant,
}

impl TokenBucket {
    pub fn new(capacity: f64, rate_per_sec: f64, now: Instant) -> Self {
        Self { tokens: capacity, capacity, rate_per_sec, last: now }
    }

    pub fn take(&mut self, now: Instant) -> bool {
        let elapsed = now.saturating_duration_since(self.last).as_secs_f64();
        self.last = now;
        self.tokens = (self.tokens + elapsed * self.rate_per_sec).min(self.capacity);
        if self.tokens >= 1.0 {
            self.tokens -= 1.0;
            true
        } else {
            false
        }
    }
}

#[derive(Debug)]
struct PeerLimiter {
    datagram: TokenBucket,
    control: TokenBucket,
}

impl PeerLimiter {
    fn new(now: Instant) -> Self {
        Self {
            datagram: TokenBucket::new(DATAGRAM_BURST, DATAGRAM_RATE_PER_SEC, now),
            control: TokenBucket::new(CONTROL_BURST, CONTROL_RATE_PER_SEC, now),
        }
    }
}

/// Per-node state for remote input: rate limiters and one-time prompt tracking.
#[derive(Debug, Default)]
pub(crate) struct RemoteState {
    peers: HashMap<DeviceId, PeerLimiter>,
    /// Peers that already triggered the one-time prompt while `remote_input`
    /// was off.
    prompted: HashMap<DeviceId, Prompted>,
    /// How often each peer may still make this device do something its user notices.
    noticed: HashMap<(DeviceId, Noticed), TokenBucket>,
    /// Tests only: any number of links may open ([`crate::Node::lift_link_limit`]).
    #[cfg(feature = "test-support")]
    pub(crate) any_number_of_links: bool,
}

/// A peer whose prompt was emitted.
#[derive(Debug)]
struct Prompted {
    /// When it last tried to control this device.
    last_try: Instant,
    /// Its connection ended after that.
    reconnected: bool,
    again: PromptAgain,
}

/// Whether a peer's prompt comes again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PromptAgain {
    /// It's up, or the user answered it.
    No,
    /// Nobody answered it: once the peer starts anew, so a remote left open
    /// there doesn't bring it up over and over.
    AfterPause,
    /// The user never saw it: with the next try.
    Now,
}

/// Without a try for this long, the next one is a new start. A phone whose
/// remote is open tries every 1.5 seconds until it's allowed.
const NEW_START_AFTER: Duration = Duration::from_secs(4);
/// The same when the connection was lost in between: a remote that's still
/// open goes on trying once it's back.
const NEW_START_AFTER_RECONNECT: Duration = Duration::from_secs(10 * 60);

/// Things a peer asks for that the user notices each time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Noticed {
    /// A link opened in the browser.
    Link,
    /// A ring at full volume.
    Ring,
    /// A chat note.
    Note,
}

impl Noticed {
    /// How many at once, and how many a second after that. Far above what a person or a
    /// send queue that was waiting asks for.
    fn limit(self) -> (f64, f64) {
        match self {
            Noticed::Link => (30.0, 1.0),
            Noticed::Ring => (10.0, 0.1),
            Noticed::Note => (60.0, 1.0),
        }
    }
}

impl RemoteState {
    /// Whether `peer` may ask for `what` once more now.
    pub fn allow_noticed(&mut self, peer: DeviceId, what: Noticed, now: Instant) -> bool {
        #[cfg(feature = "test-support")]
        if self.any_number_of_links && what == Noticed::Link {
            return true;
        }
        let (burst, rate) = what.limit();
        self.noticed.entry((peer, what)).or_insert_with(|| TokenBucket::new(burst, rate, now)).take(now)
    }

    pub fn allow_datagram(&mut self, peer: DeviceId, now: Instant) -> bool {
        self.peers.entry(peer).or_insert_with(|| PeerLimiter::new(now)).datagram.take(now)
    }

    pub fn allow_control(&mut self, peer: DeviceId, now: Instant) -> bool {
        self.peers.entry(peer).or_insert_with(|| PeerLimiter::new(now)).control.take(now)
    }

    /// Records that `peer` asked for remote input while the toggle was off.
    /// Returns `true` when the user is to be asked: the first time for that
    /// peer, and again as [`Self::prompt_unanswered`] says.
    pub fn mark_prompted(&mut self, peer: DeviceId) -> bool {
        self.mark_prompted_at(peer, Instant::now())
    }

    fn mark_prompted_at(&mut self, peer: DeviceId, now: Instant) -> bool {
        let Some(prompted) = self.prompted.get_mut(&peer) else {
            let first = Prompted { last_try: now, reconnected: false, again: PromptAgain::No };
            self.prompted.insert(peer, first);
            return true;
        };
        let pause = now.saturating_duration_since(prompted.last_try);
        let new_start = if prompted.reconnected { NEW_START_AFTER_RECONNECT } else { NEW_START_AFTER };
        prompted.last_try = now;
        prompted.reconnected = false;
        let ask = match prompted.again {
            PromptAgain::No => false,
            PromptAgain::AfterPause => pause >= new_start,
            PromptAgain::Now => true,
        };
        if ask {
            prompted.again = PromptAgain::No;
        }
        ask
    }

    /// `peer`'s prompt went away without an answer, or was never shown (`seen`
    /// is false): it may come again.
    pub fn prompt_unanswered(&mut self, peer: &DeviceId, seen: bool) {
        if let Some(prompted) = self.prompted.get_mut(peer) {
            prompted.again = if seen { PromptAgain::AfterPause } else { PromptAgain::Now };
        }
    }

    /// The connection with `peer` is over.
    pub fn session_over(&mut self, peer: &DeviceId) {
        if let Some(prompted) = self.prompted.get_mut(peer) {
            prompted.reconnected = true;
        }
    }

    pub fn remove_peer(&mut self, peer: &DeviceId) {
        self.peers.remove(peer);
        self.prompted.remove(peer);
        self.noticed.retain(|(p, _), _| p != peer);
    }
}

fn peer_offers(shared: &Shared, peer: &DeviceId, cap: &str) -> Result<bool> {
    shared.store.peer_has_cap(peer, cap)
}

fn is_local_desktop(shared: &Shared) -> bool {
    let local = shared.local.read().unwrap_or_else(|e| e.into_inner());
    matches!(crate::features::role_of(&local.device), Some(crate::features::Role::Desktop))
}

/// Whether `peer` may use this device's mouse and keyboard: by its
/// `remote_input` toggle, or on a PC, for the view of its screen another PC
/// was allowed once.
pub(crate) fn allowed(shared: &Shared, peer: &DeviceId) -> bool {
    shared.toggle_on(peer, TOGGLE)
        || shared.pc_control_sessions.lock().unwrap_or_else(|e| e.into_inner()).contains(peer)
}

/// Checks the per-device `remote_input` toggle for `peer`. When it is off
/// and `ask` is true, emits [`NodeEvent::RemoteInputRequested`] once per peer
/// (again if nobody answered: [`RemoteState::prompt_unanswered`]).
pub(crate) fn check_toggle(
    shared: &Shared,
    peer: &DeviceId,
    ask: bool,
) -> std::result::Result<(), (ErrorCode, &'static str)> {
    if !shared.toggle_on(peer, TOGGLE) {
        if ask {
            let first_time = shared.remote.lock().unwrap_or_else(|e| e.into_inner()).mark_prompted(*peer);
            if first_time {
                shared.emit(NodeEvent::RemoteInputRequested { device: *peer });
            }
        }
        return Err((ErrorCode::Denied, "remote input is turned off for this device"));
    }
    Ok(())
}

fn check_allowed_with(
    shared: &Shared,
    peer: &DeviceId,
    allow_deck: bool,
) -> std::result::Result<(), (ErrorCode, &'static str)> {
    let supported = shared.we_offer(INPUT_INJECT)
        || (allow_deck
            && (shared.we_offer(crate::deck::DECK_ACTIONS)
                || (is_local_desktop(shared) && shared.we_offer(crate::MIRROR_POINTER))));
    if !supported {
        return Err((ErrorCode::Unsupported, "remote input is not supported here"));
    }
    if allowed(shared, peer) {
        return Ok(());
    }
    check_toggle(shared, peer, true)
}

pub(crate) fn check_allowed(
    shared: &Shared,
    peer: &DeviceId,
) -> std::result::Result<(), (ErrorCode, &'static str)> {
    check_allowed_with(shared, peer, false)
}

/// What [`input_drops`] calls the touchpad, keys and remote's input.
const DROP_KIND: &str = "control";

/// Why [`check_allowed`] refused, as [`input_drops`] logs it.
fn refusal(code: &ErrorCode) -> &'static str {
    match code {
        ErrorCode::Unsupported => "input_not_offered",
        _ => "remote_input_off",
    }
}

/// Whether this PC takes `event`: a controller only where it offers one.
fn takes(shared: &Shared, event: &RemoteInput) -> bool {
    (!is_pad(event) || shared.we_offer(INPUT_GAMEPAD))
        && (!matches!(event, RemoteInput::Gesture { .. }) || shared.we_offer(INPUT_GESTURES))
        && (!matches!(event, RemoteInput::Magnify { .. }) || shared.we_offer(INPUT_MAGNIFIER))
        && (!matches!(event, RemoteInput::Press { .. }) || shared.we_offer(INPUT_POSITIONS))
        && (!came_with_hold(event) || shared.we_offer(INPUT_HOLD))
}

/// Whether only a PC that offers [`INPUT_HOLD`] takes `event`.
fn came_with_hold(event: &RemoteInput) -> bool {
    match event {
        RemoteInput::Hold { .. } => true,
        RemoteInput::Key { key, mods } => remote_keys::needs_hold(key, mods),
        _ => false,
    }
}

/// Hands `event` to the platform. `session` is the number of the session a
/// reliable request came through, and `None` for a datagram.
fn inject(
    shared: &Shared,
    peer: &DeviceId,
    event: RemoteInput,
    session: Option<u64>,
) -> std::result::Result<(), String> {
    // Its own question waits for an answer here, which it could tap itself.
    if shared.phone_screen_waits_for(peer) {
        input_drops::dropped(peer, DROP_KIND, "asks_for_screen");
        return Ok(());
    }
    let wait = session.is_some();
    match event {
        RemoteInput::Hold { n, keys, buttons } => {
            let keys = keys.iter().filter_map(|key| held_keys::known(key)).collect();
            let session = session.unwrap_or_default();
            shared.platform.remote_hold(peer, RemoteHold { session, n, keys, buttons })
        }
        RemoteInput::Pad { pad } => shared.platform.remote_pad(peer, Some(pad), wait),
        RemoteInput::PadOff => shared.platform.remote_pad(peer, None, wait),
        event => shared.platform.remote_input(peer, event),
    }
}

/// Checks whether `peer` (a PC) currently accepts remote input from this phone.
pub(crate) async fn check(shared: &Arc<Shared>, session: &Arc<Session>) -> Result<()> {
    if !peer_offers(shared, &session.peer, INPUT_INJECT)?
        && !peer_offers(shared, &session.peer, crate::deck::DECK_ACTIONS)?
        && !(shared.is_desktop(&session.peer) && peer_offers(shared, &session.peer, crate::MIRROR_POINTER)?)
    {
        return Err(Error::Unsupported);
    }
    session.request(Envelope::empty(types::REMOTE_CHECK), TIMEOUT).await?.expect(types::OK)?;
    Ok(())
}

/// Sends a remote input event to `peer` (a PC).
///
/// Discrete actions travel on the control stream. If `input` is
/// [`RemoteInput::Move`], permission is checked first and the motion itself is
/// sent as a QUIC datagram, never on the control stream.
///
/// `typed`: when it was pressed, for what's only worth it soon ([`crate::typed_late`]).
pub(crate) async fn input(
    shared: &Arc<Shared>,
    session: &Arc<Session>,
    event: RemoteInput,
    typed: Option<Instant>,
) -> Result<()> {
    if !event.is_valid() {
        return Err(Error::Protocol("invalid remote input".into()));
    }
    let peer = shared.store.peer(&session.peer)?;
    let offers = |cap: &str| peer.as_ref().is_some_and(|peer| peer.caps.contains(cap));
    if !offers(INPUT_INJECT)
        || (is_pad(&event) && !offers(INPUT_GAMEPAD))
        || (matches!(event, RemoteInput::Gesture { .. }) && !offers(INPUT_GESTURES))
        || (matches!(event, RemoteInput::Magnify { .. }) && !offers(INPUT_MAGNIFIER))
        || (matches!(event, RemoteInput::Press { .. }) && !offers(INPUT_POSITIONS))
        || (came_with_hold(&event) && !offers(INPUT_HOLD))
    {
        return Err(Error::Unsupported);
    }
    if let RemoteInput::Move { dx, dy } = event {
        check(shared, session).await?;
        return move_pointer(shared, session, dx, dy).await;
    }
    let give_up = Instant::now() + RATE_LIMIT_RETRY_FOR;
    loop {
        let mut env = Envelope::new(types::REMOTE_INPUT, &event)?;
        if let Some(typed) = typed {
            crate::typed_late::stamp(&mut env, typed);
        }
        let reply = session.request(env, TIMEOUT).await?;
        match reply.expect(types::OK) {
            Err(nectarlink_protocol::ProtocolError::Remote { code: ErrorCode::Denied, msg })
                if msg == RATE_LIMITED && Instant::now() < give_up =>
            {
                tokio::time::sleep(RATE_LIMIT_RETRY_AFTER).await;
            }
            done => return Ok(done?),
        }
    }
}

/// Tells `peer` (a PC) everything this device has down on it now. The caller
/// repeats it every 100 ms while anything is down; the PC lets go of it all a
/// second after the last one.
///
/// Returns once it's queued, in the order of the calls: waiting for each answer
/// would hold up the pointer's moves behind it. So an error can be the PC's
/// answer to the one before.
pub(crate) fn hold(
    shared: &Arc<Shared>,
    session: &Arc<Session>,
    keys: Vec<String>,
    buttons: Vec<MouseButton>,
) -> Result<()> {
    let offers = shared
        .store
        .peer(&session.peer)?
        .is_some_and(|peer| peer.caps.contains(INPUT_HOLD) && peer.caps.contains(INPUT_INJECT));
    if !offers {
        return Err(Error::Unsupported);
    }
    let n = session.hold.n.fetch_add(1, Ordering::Relaxed) + 1;
    let event = RemoteInput::Hold { n, keys, buttons };
    if !event.is_valid() {
        return Err(Error::Protocol("too much is held at once".into()));
    }
    let answer = session.ask(Envelope::new(types::REMOTE_INPUT, &event)?, TIMEOUT)?;
    let refused = session.hold.refused.lock().unwrap_or_else(|e| e.into_inner()).take();
    let asked = session.clone();
    tokio::spawn(async move {
        let Ok(reply) = answer.await else { return };
        if let Err(ProtocolError::Remote { code, msg }) = reply.expect(types::OK)
            && msg != RATE_LIMITED
        {
            *asked.hold.refused.lock().unwrap_or_else(|e| e.into_inner()) = Some((code, msg));
        }
    });
    match refused {
        Some((code, msg)) => Err(ProtocolError::Remote { code, msg }.into()),
        None => Ok(()),
    }
}

/// Sends relative pointer motion `(dx, dy)` in a QUIC datagram (or a dedicated
/// `remote/motion` stream if datagrams are unavailable), never on the control
/// stream.
pub(crate) async fn move_pointer(
    shared: &Arc<Shared>,
    session: &Arc<Session>,
    dx: f32,
    dy: f32,
) -> Result<()> {
    let event = RemoteInput::Move { dx, dy };
    if !event.is_valid() {
        return Err(Error::Protocol("pointer motion out of bounds".into()));
    }
    send_datagram(shared, session, &event).await
}

/// Sends smooth scroll `(dx, dy)` in a QUIC datagram.
pub(crate) async fn scroll_fast(
    shared: &Arc<Shared>,
    session: &Arc<Session>,
    dx: f32,
    dy: f32,
) -> Result<()> {
    let event = RemoteInput::Scroll { dx, dy };
    if !event.is_valid() {
        return Err(Error::Protocol("scroll delta out of bounds".into()));
    }
    send_datagram(shared, session, &event).await
}

/// Sends the phone's controller as it is now in a QUIC datagram. The phone
/// repeats it while the controller is open; [`input`] with the same state
/// sends it reliably and tells whether the PC could plug a controller in.
pub(crate) async fn pad(shared: &Arc<Shared>, session: &Arc<Session>, pad: PadState) -> Result<()> {
    let event = RemoteInput::Pad { pad };
    if !event.is_valid() {
        return Err(Error::Protocol("invalid controller state".into()));
    }
    // One look at the PC for both: this runs for every controller packet.
    let offers = shared
        .store
        .peer(&session.peer)?
        .is_some_and(|peer| peer.caps.contains(INPUT_GAMEPAD) && peer.caps.contains(INPUT_INJECT));
    if !offers {
        return Err(Error::Unsupported);
    }
    send_offered_datagram(session, &event).await
}

/// Tells `peer` (a phone) how its controller on this PC vibrates now. Never waits: on a link
/// that's busy one can be left out, so the caller repeats it while anything vibrates.
pub(crate) fn rumble(shared: &Shared, session: &Session, rumble: PadRumble) -> Result<()> {
    if !peer_offers(shared, &session.peer, INPUT_RUMBLE)? {
        return Err(Error::Unsupported);
    }
    session.try_send_realtime(Envelope::new(types::REMOTE_RUMBLE, &rumble)?)
}

/// Sends a laser pointer update. While `on` is `true`, positions travel in
/// QUIC datagrams; when `on` is `false`, a datagram and a control-stream
/// `remote.input` are both sent so the dot reliably hides.
pub(crate) async fn laser(
    shared: &Arc<Shared>,
    session: &Arc<Session>,
    on: bool,
    x: f32,
    y: f32,
) -> Result<()> {
    let event = RemoteInput::Laser { on, x, y };
    if !event.is_valid() {
        return Err(Error::Protocol("laser coordinates out of bounds".into()));
    }
    if on {
        send_datagram(shared, session, &event).await
    } else {
        let _ = send_datagram(shared, session, &event).await;
        input(shared, session, event, None).await
    }
}

async fn send_datagram(shared: &Arc<Shared>, session: &Arc<Session>, event: &RemoteInput) -> Result<()> {
    if !peer_offers(shared, &session.peer, INPUT_INJECT)? {
        return Err(Error::Unsupported);
    }
    send_offered_datagram(session, event).await
}

/// [`send_datagram`] once the PC is known to offer `INPUT_INJECT`.
async fn send_offered_datagram(session: &Arc<Session>, event: &RemoteInput) -> Result<()> {
    let bytes = Bytes::from(event.to_datagram());
    if session.send_datagram(bytes).is_ok() {
        return Ok(());
    }
    // Fallback if QUIC datagrams are disabled on this transport: open a
    // dedicated stream (still never the control stream).
    let (mut send, _recv) = session.open_bi().await?;
    let header =
        StreamHeader { svc: remote::SERVICE.into(), op: remote::OP_MOTION.into(), v: remote::VERSION };
    let header = Envelope::new(types::STREAM, &header)?;
    write_frame(&mut send, &header.to_cbor()).await?;
    let frame = Envelope::new(types::REMOTE_INPUT, event)?;
    write_frame(&mut send, &frame.to_cbor()).await?;
    let _ = send.finish();
    Ok(())
}

/// Handles incoming `remote.*` requests on the control stream.
pub(crate) async fn handle(shared: &Arc<Shared>, session: &Arc<Session>, env: &Envelope) -> Result<bool> {
    if env.t == types::REMOTE_RUMBLE {
        // From a PC only (`features::roles`). The app plays it while its Gamepad for that PC is open.
        if shared.we_offer(INPUT_RUMBLE)
            && let Ok(rumble) = env.body::<PadRumble>()
        {
            shared.emit(NodeEvent::PadRumble {
                device: session.peer,
                strong: rumble.strong,
                weak: rumble.weak,
            });
        }
        return Ok(true);
    }
    let reply = match env.t.as_str() {
        types::REMOTE_CHECK => match check_allowed_with(shared, &session.peer, true) {
            Ok(()) => {
                shared.platform.remote_checked(&session.peer);
                Envelope::empty(types::OK)
            }
            Err((code, msg)) => Envelope::error(code, msg),
        },
        types::REMOTE_INPUT => match check_allowed(shared, &session.peer) {
            Err((code, msg)) => {
                input_drops::dropped(&session.peer, DROP_KIND, refusal(&code));
                Envelope::error(code, msg)
            }
            Ok(()) => match env.body::<RemoteInput>() {
                Ok(event) if !takes(shared, &event) => {
                    input_drops::dropped(&session.peer, DROP_KIND, "kind_not_offered");
                    Envelope::error(
                        ErrorCode::Unsupported,
                        match event {
                            RemoteInput::Magnify { .. } => MAGNIFIER_UNAVAILABLE,
                            RemoteInput::Press { .. } => "keys by position aren't taken here",
                            RemoteInput::Hold { .. } => "held keys aren't taken here",
                            RemoteInput::Key { .. } => "that key isn't taken here",
                            _ => "no game controller here",
                        },
                    )
                }
                // Done, as far as the sender goes: what comes after it isn't late.
                Ok(event)
                    if matches!(
                        event,
                        RemoteInput::Text { .. } | RemoteInput::Key { .. } | RemoteInput::Press { .. }
                    ) && event.is_valid()
                        && crate::typed_late::is_too_late(env, &session.typed) =>
                {
                    input_drops::dropped(&session.peer, DROP_KIND, "late");
                    Envelope::empty(types::OK)
                }
                Ok(event) if event.is_control_allowed() && event.is_valid() => {
                    let allowed = shared
                        .remote
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .allow_control(session.peer, Instant::now());
                    if !allowed {
                        input_drops::dropped(&session.peer, DROP_KIND, "rate_limited");
                        Envelope::error(ErrorCode::Denied, RATE_LIMITED)
                    } else {
                        let shared = shared.clone();
                        let (peer, from) = (session.peer, Some(session.epoch));
                        match tokio::task::spawn_blocking(move || inject(&shared, &peer, event, from)).await {
                            Ok(Ok(())) => Envelope::empty(types::OK),
                            Ok(Err(e)) if e == PAD_DRIVER_MISSING || e == MAGNIFIER_UNAVAILABLE => {
                                Envelope::error(ErrorCode::Unsupported, e)
                            }
                            Ok(Err(e)) if e == ACCESSIBILITY_REQUIRED => {
                                Envelope::error(ErrorCode::Other(ERR_ACCESSIBILITY_REQUIRED.into()), e)
                            }
                            Ok(Err(e)) => Envelope::error(ErrorCode::Internal, e),
                            Err(_) => Envelope::error(ErrorCode::Internal, "input task failed"),
                        }
                    }
                }
                _ => {
                    input_drops::dropped(&session.peer, DROP_KIND, "invalid");
                    Envelope::error(ErrorCode::BadMessage, "invalid remote input")
                }
            },
        },
        _ => return Ok(false),
    };
    session.send(reply.reply_to(env.id)).await?;
    Ok(true)
}

/// Handles an incoming QUIC datagram from `peer`.
pub(crate) fn handle_datagram(shared: &Arc<Shared>, peer: DeviceId, bytes: &[u8]) {
    if let Err((code, _)) = check_allowed(shared, &peer) {
        input_drops::dropped(&peer, DROP_KIND, refusal(&code));
        return;
    }
    let Ok(event) = RemoteInput::from_datagram(bytes) else {
        input_drops::dropped(&peer, DROP_KIND, "invalid");
        return;
    };
    if !takes(shared, &event) {
        input_drops::dropped(&peer, DROP_KIND, "kind_not_offered");
        return;
    }
    let allowed =
        shared.remote.lock().unwrap_or_else(|e| e.into_inner()).allow_datagram(peer, Instant::now());
    if !allowed {
        input_drops::dropped(&peer, DROP_KIND, "rate_limited");
        return;
    }
    let _ = inject(shared, &peer, event, None);
}

/// Handles a fallback `remote/motion` stream when QUIC datagrams aren't used.
pub(crate) async fn receive_motion(
    shared: Arc<Shared>,
    peer: DeviceId,
    mut send: SendStream,
    mut recv: RecvStream,
) {
    while let Ok(Some(bytes)) = read_frame(&mut recv).await {
        if let Err((code, _)) = check_allowed(&shared, &peer) {
            input_drops::dropped(&peer, DROP_KIND, refusal(&code));
            break;
        }
        let Ok(env) = Envelope::from_cbor(&bytes) else { break };
        let Ok(event) = env.expect_body::<RemoteInput>(types::REMOTE_INPUT) else { break };
        if !event.is_datagram_allowed() || !event.is_valid() || !takes(&shared, &event) {
            input_drops::dropped(&peer, DROP_KIND, "invalid");
            break;
        }
        let allowed =
            shared.remote.lock().unwrap_or_else(|e| e.into_inner()).allow_datagram(peer, Instant::now());
        if !allowed {
            input_drops::dropped(&peer, DROP_KIND, "rate_limited");
        } else if shared.secure_desktop.holds_input() {
            // As for the datagrams it stands in for.
            input_drops::dropped(&peer, DROP_KIND, "secure_desktop");
        } else {
            let _ = inject(&shared, &peer, event, None);
        }
    }
    let _ = send.finish();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_bucket_enforces_burst_and_refills() {
        let start = Instant::now();
        let mut b = TokenBucket::new(3.0, 10.0, start);
        assert!(b.take(start));
        assert!(b.take(start));
        assert!(b.take(start));
        assert!(!b.take(start), "burst exhausted");

        // 100 ms later at 10/s refills 1 token.
        let later = start + Duration::from_millis(100);
        assert!(b.take(later));
        assert!(!b.take(later));
    }

    #[test]
    fn each_kind_of_ask_has_its_own_limit_for_each_peer() {
        let start = Instant::now();
        let (a, b) = (DeviceId([1; 32]), DeviceId([2; 32]));
        let mut state = RemoteState::default();
        let mut links =
            |peer, now| (0..100).filter(|_| state.allow_noticed(peer, Noticed::Link, now)).count();
        assert_eq!(links(a, start), 30);
        assert_eq!(links(a, start + Duration::from_secs(4)), 4, "one a second after that");
        assert_eq!(links(b, start), 30);
        assert!(state.allow_noticed(a, Noticed::Ring, start));
    }

    #[test]
    fn refused_input_is_logged_by_why() {
        assert_eq!(refusal(&ErrorCode::Unsupported), "input_not_offered");
        assert_eq!(refusal(&ErrorCode::Denied), "remote_input_off");
    }

    #[test]
    fn prompt_is_emitted_once_per_peer() {
        let mut state = RemoteState::default();
        let a = DeviceId([1; 32]);
        let b = DeviceId([2; 32]);
        assert!(state.mark_prompted(a));
        assert!(!state.mark_prompted(a), "second ask from same peer does not re-prompt");
        assert!(state.mark_prompted(b));
        state.remove_peer(&a);
        assert!(state.mark_prompted(a), "unpairing resets prompt state");
    }

    #[test]
    fn a_prompt_nobody_answered_comes_again_when_the_peer_starts_anew() {
        let mut state = RemoteState::default();
        let phone = DeviceId([1; 32]);
        let mut now = Instant::now();
        let mut tries = |state: &mut RemoteState, after: Duration| {
            now += after;
            state.mark_prompted_at(phone, now)
        };
        // How often a phone tries while its remote is open.
        let poll = Duration::from_millis(1_500);
        assert!(tries(&mut state, poll));
        assert!(!tries(&mut state, NEW_START_AFTER), "it's still up, or was answered");

        state.prompt_unanswered(&phone, true);
        for _ in 0..1_000 {
            assert!(!tries(&mut state, poll), "a remote left open doesn't bring it back");
        }
        // Nor does one that's still open after the connection was lost for a moment.
        state.session_over(&phone);
        assert!(!tries(&mut state, Duration::from_secs(60)));
        assert!(!tries(&mut state, poll));
        // Closed and opened again.
        assert!(tries(&mut state, NEW_START_AFTER));
        assert!(!tries(&mut state, NEW_START_AFTER), "once");

        state.prompt_unanswered(&phone, true);
        state.session_over(&phone);
        assert!(tries(&mut state, NEW_START_AFTER_RECONNECT), "another day");

        // One the user never saw doesn't wait for a new start.
        state.prompt_unanswered(&phone, false);
        assert!(tries(&mut state, poll));
        assert!(!tries(&mut state, poll));
    }
}
