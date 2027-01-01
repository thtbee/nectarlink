// SPDX-License-Identifier: MPL-2.0
//! Biometric signing for Linux session unlock (docs/protocol/linux-unlock.md).

use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex, Weak,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use iroh::{
    TransportAddr,
    endpoint::{PathEvent, PathEventStream},
};
use n0_future::StreamExt;
use nectarlink_protocol::{
    DeviceId, Envelope, ErrorCode, LinuxUnlockChallenge, ProtocolError,
    messages::{
        LinuxUnlockEnroll, LinuxUnlockEnrolled, LinuxUnlockForget, LinuxUnlockSigned, linux_unlock, types,
    },
};

use crate::{
    Error, Result,
    node::Shared,
    session::Session,
    unlock::{self, KeyRefusal, PcUnlockRefusal, Requests},
};

pub const PC: &str = linux_unlock::CAP_PC;
pub const KEY: &str = linux_unlock::CAP_KEY;
/// Capability a PC offers only while its lock screen waits for the phone's tap.
pub const FROM_PHONE: &str = linux_unlock::CAP_FROM_PHONE;
pub const REQUEST_TTL: Duration = Duration::from_secs(30);
const ENROLL_TTL: Duration = unlock::ENROLL_TTL;
/// How long a check of the path waits for a local one on a connection that just began.
const PATH_SETTLE: Duration = Duration::from_secs(2);
/// The same on a PC whose phone just woke: it can be back over a relay first and
/// find the direct path right after.
const WOKEN_PATH_SETTLE: Duration = Duration::from_secs(5);
/// How long a phone that's back may turn an unlock down only because it isn't ready for it
/// ([`Unsigned::NotYet`]), and how long after each time it's asked again.
const READY_WITHIN: Duration = Duration::from_secs(5);
const ASK_AGAIN: Duration = Duration::from_millis(500);
/// How long after its system closed a prompt a phone's connection may still end because
/// the app left the screen.
const LEFT_WITHIN: Duration = Duration::from_secs(2);
/// What this phone says, with `DENIED`, when its connection to the PC isn't direct (any
/// more). Nobody refused anything then.
const NOT_LOCAL: &str = "the connection is not local";
/// The same when its system closed the prompt before its owner answered.
const CLOSED: &str = "closed without an answer";
pub type Attempt = tokio_util::sync::CancellationToken;

/// The names confirmed during enrollment and retained on the phone.
#[derive(Clone, PartialEq, Eq)]
pub struct Ask {
    pub pc_name: String,
    pub user_name: String,
    pub uid: u32,
    pub timeout: Duration,
}

impl std::fmt::Debug for Ask {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Ask").finish_non_exhaustive()
    }
}

pub(crate) struct ActivePrompt {
    request: Option<(usize, u64)>,
    cancellation: Attempt,
    started: AtomicBool,
}

pub(crate) enum Incoming {
    Prompt { current: Arc<ActivePrompt>, paths: PathEventStream },
    Forget { uid: Option<u32>, cleanup: Arc<()> },
}

#[derive(Default)]
struct ActivityState {
    /// Phone side: the prompt each PC asked for, one per PC.
    incoming: HashMap<DeviceId, Weak<ActivePrompt>>,
    /// PC side: what this PC asks each phone.
    outgoing: HashMap<DeviceId, Weak<ActivePrompt>>,
    cleanup: HashMap<DeviceId, Weak<()>>,
}

#[derive(Default)]
pub(crate) struct Activity {
    state: Mutex<ActivityState>,
    /// Phone side: each PC's declined or unanswered prompts. Kept when it's unpaired: a PC
    /// can end the pairing by itself, and paired again it would ask anew at once.
    failures: Mutex<HashMap<DeviceId, Requests>>,
}

impl Activity {
    fn try_begin(&self, peer: DeviceId, request: Option<(usize, u64)>) -> Option<Arc<ActivePrompt>> {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if state.cleanup.get(&peer).is_some_and(|cleanup| cleanup.strong_count() != 0) {
            return None;
        }
        let slots = if request.is_some() { &mut state.incoming } else { &mut state.outgoing };
        slots.retain(|_, prompt| prompt.strong_count() != 0);
        let slot = slots.entry(peer).or_default();
        if slot.strong_count() != 0 {
            return None;
        }
        let current =
            Arc::new(ActivePrompt { request, cancellation: Attempt::new(), started: AtomicBool::new(false) });
        *slot = Arc::downgrade(&current);
        Some(current)
    }

    pub(crate) fn cancel_request(&self, session: &Session, id: u64) {
        let state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(active) = state.incoming.get(&session.peer).and_then(Weak::upgrade)
            && active.request == Some((session.conn.stable_id(), id))
        {
            active.cancellation.cancel();
        }
    }

    /// End an in-flight request and keep new requests out until all old key deletions finish.
    pub(crate) fn begin_cleanup(&self, peer: DeviceId) -> Arc<()> {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        for slots in [&state.incoming, &state.outgoing] {
            if let Some(prompt) = slots.get(&peer).and_then(Weak::upgrade) {
                prompt.cancellation.cancel();
            }
        }
        state.cleanup.retain(|_, cleanup| cleanup.strong_count() != 0);
        if let Some(cleanup) = state.cleanup.get(&peer).and_then(Weak::upgrade) {
            return cleanup;
        }
        let cleanup = Arc::new(());
        state.cleanup.insert(peer, Arc::downgrade(&cleanup));
        cleanup
    }
}

fn has_local_path(shared: &Shared, session: &Session) -> bool {
    session
        .selected_ip_path()
        .is_some_and(|(addr, usb)| usb || shared.is_unlock_local_ip(&session.peer, addr.ip()))
}

/// Whether `session` is over, or is within `max`.
async fn ended_within(session: &Session, max: Duration) -> bool {
    !session.is_alive() || tokio::time::timeout(max, session.cancel.cancelled()).await.is_ok()
}

/// Waits up to `max` for a local path. Whoever calls it checks again.
async fn wait_for_local_path(shared: &Shared, session: &Session, max: Duration) {
    let mut paths = session.path_events();
    let settled = async {
        shared.prefer_hotspot(session).await;
        loop {
            // A reading from before a network change counts for nothing here.
            shared.local_nets.settled_for_unlock().await;
            if has_local_path(shared, session) {
                return;
            }
            // A path can also become local without an event of its own, once this
            // device's own networks or the other one's announcement are known.
            tokio::select! {
                event = paths.next() => if event.is_none() { return },
                () = tokio::time::sleep(Duration::from_millis(250)) => {}
            }
        }
    };
    let _ = tokio::time::timeout(max, settled).await;
}

async fn local_path_lost(shared: &Shared, session: &Session, mut events: PathEventStream) {
    while let Some(event) = events.next().await {
        match event {
            PathEvent::Selected { remote_addr, .. } => {
                shared.local_nets.settled_for_unlock().await;
                if !matches!(remote_addr, TransportAddr::Ip(addr)
                    if session.is_usb_addr(&addr) || shared.is_unlock_local_ip(&session.peer, addr.ip()))
                {
                    return;
                }
            }
            PathEvent::Closed { .. } => {
                shared.local_nets.settled_for_unlock().await;
                if !has_local_path(shared, session) {
                    return;
                }
            }
            PathEvent::Lagged { .. } => return,
            _ => {}
        }
    }
}

/// Which of this device's own checks refuses a Linux phone unlock with the
/// other device. Both reach the other device as the same `DENIED`, so the
/// protocol is unchanged; this is for logs and for explaining
/// [`Error::Denied`] (#808).
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Refusal {
    /// The unlock switch for the other device is off here.
    #[error("the unlock switch for this device is off here")]
    Off,
    /// The connection isn't direct: not the same local network, nor a USB cable.
    #[error("the connection isn't direct (same network or USB cable)")]
    NotDirect,
}

impl From<Refusal> for PcUnlockRefusal {
    fn from(refusal: Refusal) -> Self {
        match refusal {
            Refusal::Off => PcUnlockRefusal::Off,
            Refusal::NotDirect => PcUnlockRefusal::Away,
        }
    }
}

/// Why this device would refuse a Linux phone unlock over `session` right
/// now, if it would.
pub(crate) fn refusal(shared: &Shared, session: &Session) -> Option<Refusal> {
    if !shared.toggle_on(&session.peer, unlock::TOGGLE) {
        Some(Refusal::Off)
    } else if !has_local_path(shared, session) {
        Some(Refusal::NotDirect)
    } else {
        None
    }
}

/// What has to be true besides [`refusal`].
fn check_offers(shared: &Shared, session: &Session, local_cap: &str, peer_cap: &str) -> Result<()> {
    if !session.is_alive() {
        return Err(Error::Offline);
    }
    if !shared.store.is_paired(&session.peer)? {
        return Err(Error::NotPaired);
    }
    if !shared.we_offer(local_cap) || !shared.offers(&session.peer, peer_cap)? {
        return Err(Error::Unsupported);
    }
    Ok(())
}

/// Whether this phone may answer `session`'s PC now, and if not what it hears.
fn check_asked(shared: &Shared, session: &Session) -> Result<(), Envelope> {
    check_offers(shared, session, KEY, PC).map_err(gate_reply)?;
    let Some(refusal) = refusal(shared, session) else { return Ok(()) };
    tracing::info!(peer = %session.peer.short(), %refusal, "Linux phone unlock refused");
    Err(match refusal {
        Refusal::Off => gate_reply(Error::Denied),
        Refusal::NotDirect => Envelope::error(ErrorCode::Denied, NOT_LOCAL),
    })
}

async fn prompt(
    shared: &Shared,
    session: &Session,
    current: Arc<ActivePrompt>,
    paths: PathEventStream,
    timeout: Duration,
    run: impl FnOnce(&Attempt) -> Result<Vec<u8>, KeyRefusal> + Send + 'static,
) -> Result<Vec<u8>, Envelope> {
    let prompts = &shared.linux_unlock_activity;
    let cancel_on_exit = current.cancellation.clone().drop_guard();
    shared.local_nets.settled_for_unlock().await;
    check_asked(shared, session)?;
    if prompts
        .failures
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&session.peer)
        .is_some_and(|attempts| attempts.locked_out(Instant::now()).is_some())
    {
        return Err(Envelope::error(ErrorCode::Denied, "too many tries"));
    }

    // The platform owns the slot until it finishes, including after a timeout.
    let platform_current = current.clone();
    let platform_answer = async {
        tokio::time::timeout(
            timeout,
            tokio::task::spawn_blocking(move || {
                if platform_current.cancellation.is_cancelled() {
                    return Err(KeyRefusal::Declined);
                }
                platform_current.started.store(true, Ordering::Release);
                run(&platform_current.cancellation)
            }),
        )
        .await
    };
    let answer = tokio::select! {
        biased;
        _ = current.cancellation.cancelled() => None,
        _ = session.cancel.cancelled() => None,
        _ = local_path_lost(shared, session, paths) => None,
        answer = platform_answer => Some(answer),
    };
    if answer.is_none() || current.cancellation.is_cancelled() {
        // The owner left the app with the question open, and its system stops it: that's no
        // try. A PC that takes its request back, or goes away, goes on counting, or it could
        // ask without end.
        let app_left = !current.cancellation.is_cancelled() && shared.takes_no_sessions();
        current.cancellation.cancel();
        if current.started.load(Ordering::Acquire) && !app_left {
            prompts
                .failures
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .entry(session.peer)
                .or_default()
                .failed(Instant::now());
        }
        // Its path or its PC went away, or the PC took it back: not the owner's answer.
        return Err(Envelope::error(ErrorCode::Denied, NOT_LOCAL));
    }
    shared.local_nets.settled_for_unlock().await;
    check_asked(shared, session)?;

    let mut failures = prompts.failures.lock().unwrap_or_else(|e| e.into_inner());
    match answer {
        Some(Ok(Ok(Ok(bytes)))) => {
            failures.remove(&session.peer);
            cancel_on_exit.disarm();
            Ok(bytes)
        }
        Some(Ok(Ok(Err(refusal @ (KeyRefusal::Unsupported | KeyRefusal::KeyGone))))) => Err(refusal.reply()),
        // The prompt closed without the owner's answer (the phone's system cancelled it,
        // #929): not a refusal, so it isn't counted. A PC from before hears a decline.
        Some(Ok(Ok(Err(KeyRefusal::Dismissed)))) => Err(Envelope::error(ErrorCode::Denied, CLOSED)),
        _ => {
            failures.entry(session.peer).or_default().failed(Instant::now());
            Err(KeyRefusal::Declined.reply())
        }
    }
}

fn gate_reply(error: Error) -> Envelope {
    match error {
        Error::Unsupported => Envelope::error(ErrorCode::Unsupported, "Linux phone unlock unavailable"),
        Error::NotPaired => Envelope::error(ErrorCode::Unpaired, "device is no longer paired"),
        _ => Envelope::error(ErrorCode::Denied, "Linux phone unlock is off or the connection is not local"),
    }
}

/// Whether a request's path may only be a moment away: this app was opened just now for this
/// very request, or the two are on a hotspot and the PC, which dialed, is further with moving the
/// session there.
fn waits_for_path(shared: &Shared, session: &Session) -> bool {
    shared.sleeps_here() || shared.seems_on_hotspot(&session.peer)
}

pub(crate) fn prepare_background(
    shared: &Shared,
    session: &Session,
    env: &Envelope,
) -> Result<Option<Incoming>, Envelope> {
    let Some(id) = env.id.filter(|_| env.re.is_none()) else { return Ok(None) };
    let peer = session.peer;
    if env.t == types::LINUX_UNLOCK_FORGET {
        if !shared.store.is_paired(&peer).unwrap_or(false) || !shared.offers(&peer, PC).unwrap_or(false) {
            return Err(gate_reply(Error::Denied));
        }
        let uid = match env.body() {
            Ok(LinuxUnlockForget::User { uid }) => Some(uid),
            Ok(LinuxUnlockForget::All) => None,
            Err(_) => return Err(Envelope::error(ErrorCode::BadMessage, "invalid Linux key removal")),
        };
        let cleanup = shared.linux_unlock_activity.begin_cleanup(peer);
        return Ok(Some(Incoming::Forget { uid, cleanup }));
    }
    if matches!(env.t.as_str(), types::LINUX_UNLOCK_ENROLL | types::LINUX_UNLOCK_SIGN) {
        let paths = session.path_events();
        if waits_for_path(shared, session) && refusal(shared, session) == Some(Refusal::NotDirect) {
            // `respond` waits for the path and checks everything then.
            check_offers(shared, session, KEY, PC).map_err(gate_reply)?;
        } else {
            check_asked(shared, session)?;
        }
        // Reserve this slot before the reader can see a following cancel message.
        let current = shared
            .linux_unlock_activity
            .try_begin(peer, Some((session.conn.stable_id(), id)))
            .ok_or_else(|| Envelope::error(ErrorCode::Busy, "phone unlock prompt in progress"))?;
        return Ok(Some(Incoming::Prompt { current, paths }));
    }
    Ok(None)
}

async fn respond(
    shared: &Shared,
    session: &Session,
    env: &Envelope,
    incoming: Incoming,
) -> Result<Envelope, Envelope> {
    let (platform, peer) = (shared.platform.clone(), session.peer);
    let (current, mut paths) = match incoming {
        Incoming::Prompt { current, paths } => (current, paths),
        Incoming::Forget { uid, cleanup } => {
            tokio::task::spawn_blocking(move || {
                let _cleanup = cleanup;
                platform.linux_unlock_forget(&peer, uid);
            })
            .await
            .map_err(|_| Envelope::error(ErrorCode::Internal, "Linux key removal failed"))?;
            return Ok(Envelope::empty(types::OK));
        }
    };

    if waits_for_path(shared, session) {
        wait_for_local_path(shared, session, PATH_SETTLE).await;
        // From here on: what the path was on the way there isn't a path that was lost.
        paths = session.path_events();
    }
    shared.local_nets.settled_for_unlock().await;
    check_asked(shared, session)?;
    let invalid = || Envelope::error(ErrorCode::BadMessage, "invalid Linux phone unlock request");
    let encode_error = |_| Envelope::error(ErrorCode::Internal, "failed to encode Linux phone unlock reply");
    match env.t.as_str() {
        types::LINUX_UNLOCK_ENROLL => {
            let req: LinuxUnlockEnroll = env.body().map_err(|_| invalid())?;
            if !req.is_valid() || req.pc != peer || req.phone != shared.id {
                return Err(invalid());
            }
            let pc_name = unlock::shown_name(&shared.peer_name(&peer));
            let deadline = Instant::now() + ENROLL_TTL;
            let public_key = prompt(shared, session, current, paths, ENROLL_TTL, move |attempt| {
                let timeout = deadline.saturating_duration_since(Instant::now());
                // Leave time to return the result after Android finishes committing the key.
                let timeout = timeout.checked_sub(Duration::from_secs(1)).ok_or(KeyRefusal::Declined)?;
                let ask = Ask {
                    pc_name: if pc_name.trim().is_empty() { peer.short() } else { pc_name },
                    user_name: req.user_name,
                    uid: req.uid,
                    timeout,
                };
                platform.linux_unlock_enroll(&peer, &ask, attempt)
            })
            .await?;
            let enrolled = LinuxUnlockEnrolled { public_key };
            if !enrolled.is_valid() {
                return Err(Envelope::error(ErrorCode::Internal, "invalid Linux public key"));
            }
            Envelope::new(types::LINUX_UNLOCK_ENROLLED, &enrolled).map_err(encode_error)
        }
        types::LINUX_UNLOCK_SIGN => {
            let req: LinuxUnlockChallenge = env.body().map_err(|_| invalid())?;
            if req.uid == 0 || req.pc != peer || req.phone != shared.id {
                return Err(invalid());
            }
            let signature = prompt(shared, session, current, paths, REQUEST_TTL, move |attempt| {
                platform.linux_unlock_sign(&peer, req.uid, &req.signing_bytes(), attempt)
            })
            .await?;
            let signed = LinuxUnlockSigned { signature };
            if !signed.is_valid() {
                return Err(Envelope::error(ErrorCode::Internal, "invalid Linux signature"));
            }
            Envelope::new(types::LINUX_UNLOCK_SIGNED, &signed).map_err(encode_error)
        }
        _ => unreachable!("Linux phone unlock message was already matched"),
    }
}

/// PC side: a phone asks this PC to start an unlock (`unlock.linux.v1.from-phone`).
/// It carries nothing and grants nothing: the lock screen that waits for it then
/// begins an ordinary attempt, with its own challenge and the phone's biometric.
async fn start_from_phone(shared: &Shared, session: &Session, env: &Envelope) -> Envelope {
    if env.has_body() {
        return Envelope::error(ErrorCode::BadMessage, "invalid unlock.linux.v1.from-phone");
    }
    if shared.toggle_on(&session.peer, unlock::TOGGLE) {
        wait_for_local_path(shared, session, PATH_SETTLE).await;
    }
    let started = match refusal(shared, session) {
        Some(refusal) => Err(refusal.into()),
        None if !shared.we_offer(PC) => Err(PcUnlockRefusal::NotReady),
        None => shared.platform.linux_unlock_from_phone(session.peer).map_err(PcUnlockRefusal::from),
    };
    match started {
        Ok(()) => Envelope::empty(types::LINUX_UNLOCK_FROM_PHONE),
        Err(refusal) => {
            tracing::info!(
                peer = %session.peer.short(),
                reason = refusal.wire(),
                "refused a Linux unlock the phone asked for"
            );
            Envelope::error(ErrorCode::Denied, refusal.wire())
        }
    }
}

/// Phone side: asks the PC's lock screen, which waits for it, to start an unlock.
/// The PC's challenge follows as for one started on the PC.
pub(crate) async fn request_from_phone(shared: &Shared, session: &Session) -> Result<()> {
    if shared.toggle_on(&session.peer, unlock::TOGGLE) {
        wait_for_local_path(shared, session, PATH_SETTLE).await;
    }
    if let Some(refusal) = refusal(shared, session) {
        return Err(Error::PcUnlockRefused(refusal.into()));
    }
    if !shared.offers(&session.peer, FROM_PHONE)? {
        // Also what a PC says on which unlocking is off for this phone.
        let off = shared.allows_us(&session.peer, unlock::TOGGLE) == Some(false);
        return Err(if off { Error::PcUnlockRefused(PcUnlockRefusal::Off) } else { Error::Unsupported });
    }
    let ask = Envelope::empty(types::LINUX_UNLOCK_FROM_PHONE);
    let reply = session.request(ask, crate::session::REQUEST_TIMEOUT).await?;
    reply.expect(types::LINUX_UNLOCK_FROM_PHONE).map_err(unlock::from_phone_refusal)
}

pub(crate) async fn handle(
    shared: &Shared,
    session: &Session,
    env: &Envelope,
    incoming: Option<Incoming>,
) -> Result<bool> {
    if env.t == types::LINUX_UNLOCK_CANCEL {
        if env.id.is_none()
            && env.re.is_none()
            && let Ok(id) = env.body::<u64>()
        {
            shared.linux_unlock_activity.cancel_request(session, id);
        }
        return Ok(true);
    }
    if env.t == types::LINUX_UNLOCK_FROM_PHONE {
        let reply = start_from_phone(shared, session, env).await;
        if env.id.is_some() {
            session.send(reply.reply_to(env.id)).await?;
        }
        return Ok(true);
    }
    if !matches!(
        env.t.as_str(),
        types::LINUX_UNLOCK_ENROLL | types::LINUX_UNLOCK_SIGN | types::LINUX_UNLOCK_FORGET
    ) {
        return Ok(false);
    }
    if let Some(incoming) = incoming {
        let reply = match respond(shared, session, env, incoming).await {
            Ok(reply) | Err(reply) => reply,
        };
        session.send(reply.reply_to(env.id)).await?;
    }
    Ok(true)
}

/// Why a phone didn't sign.
#[derive(Debug)]
enum Unsigned {
    /// Someone's answer, a switch or an error: asking again would change nothing.
    Final(Error),
    /// The connection just isn't direct, is ending, or an older prompt isn't gone yet:
    /// nobody was asked, or nobody answered.
    NotYet(Error),
    /// The phone's system closed the prompt before it was answered. It does so when the app
    /// leaves the screen: then the connection ends too, and the phone is asked once it's back.
    Closed,
}

impl From<Unsigned> for Error {
    fn from(unsigned: Unsigned) -> Self {
        match unsigned {
            Unsigned::Final(error) | Unsigned::NotYet(error) => error,
            Unsigned::Closed => Error::Denied,
        }
    }
}

impl From<Error> for Unsigned {
    fn from(error: Error) -> Self {
        match error {
            Error::Offline => Unsigned::NotYet(error),
            error => Unsigned::Final(error),
        }
    }
}

/// What a phone's answer that isn't `expected` means.
fn unsigned(reply: &Envelope, expected: &'static str) -> Result<(), Unsigned> {
    match reply.expect(expected) {
        Ok(()) => Ok(()),
        Err(ProtocolError::Remote { code, msg })
            if code == ErrorCode::Busy || (code == ErrorCode::Denied && msg == NOT_LOCAL) =>
        {
            Err(Unsigned::NotYet(Error::Denied))
        }
        Err(ProtocolError::Remote { code: ErrorCode::Denied, msg }) if msg == CLOSED => Err(Unsigned::Closed),
        Err(e) => Err(Unsigned::Final(e.into())),
    }
}

/// Whether this PC may ask `session`'s phone now.
fn check_asking(shared: &Shared, session: &Session) -> Result<(), Unsigned> {
    check_offers(shared, session, PC, KEY)?;
    let Some(refusal) = refusal(shared, session) else { return Ok(()) };
    tracing::info!(peer = %session.peer.short(), %refusal, "Linux phone unlock refused");
    Err(match refusal {
        Refusal::Off => Unsigned::Final(Error::Denied),
        Refusal::NotDirect => Unsigned::NotYet(Error::Denied),
    })
}

async fn request(
    shared: &Shared,
    session: &Session,
    env: Envelope,
    timeout: Duration,
) -> Result<Envelope, Unsigned> {
    shared.prefer_hotspot(session).await;
    let current =
        shared.linux_unlock_activity.try_begin(session.peer, None).ok_or(Unsigned::Final(Error::Denied))?;
    let paths = session.path_events();
    shared.local_nets.settled_for_unlock().await;
    check_asking(shared, session)?;
    let reply = tokio::select! {
        biased;
        _ = current.cancellation.cancelled() => return Err(Unsigned::Final(Error::Denied)),
        _ = local_path_lost(shared, session, paths) => return Err(Unsigned::NotYet(Error::Denied)),
        reply = session.request(env, timeout) => reply?,
    };
    if current.cancellation.is_cancelled() {
        return Err(Unsigned::Final(Error::Denied));
    }
    shared.local_nets.settled_for_unlock().await;
    check_asking(shared, session)?;
    Ok(reply)
}

pub(crate) async fn enroll(shared: &Shared, session: &Session, uid: u32, user_name: &str) -> Result<Vec<u8>> {
    let req = LinuxUnlockEnroll { pc: shared.id, phone: session.peer, uid, user_name: user_name.to_owned() };
    if !req.is_valid() {
        return Err(Error::Protocol("invalid Linux account label".into()));
    }
    let timeout = ENROLL_TTL + Duration::from_secs(5);
    let reply = request(shared, session, Envelope::new(types::LINUX_UNLOCK_ENROLL, &req)?, timeout).await?;
    let enrolled: LinuxUnlockEnrolled = reply.expect_body(types::LINUX_UNLOCK_ENROLLED)?;
    if !enrolled.is_valid() {
        return Err(Error::Protocol("invalid Linux public key".into()));
    }
    // A forget still owed to the phone would drop the key it just made.
    unlock::enrolled(shared, &session.peer, unlock::FORGET_LINUX, &uid.to_string());
    Ok(enrolled.public_key)
}

pub(crate) async fn sign(
    shared: &Shared,
    session: &Session,
    challenge: LinuxUnlockChallenge,
) -> Result<Vec<u8>> {
    Ok(ask_to_sign(shared, session, challenge).await?)
}

async fn ask_to_sign(
    shared: &Shared,
    session: &Session,
    challenge: LinuxUnlockChallenge,
) -> Result<Vec<u8>, Unsigned> {
    if challenge.uid == 0 {
        return Err(Unsigned::Final(Error::Denied));
    }
    let env = Envelope::new(types::LINUX_UNLOCK_SIGN, &challenge).map_err(Error::from)?;
    let reply = request(shared, session, env, REQUEST_TTL).await?;
    unsigned(&reply, types::LINUX_UNLOCK_SIGNED)?;
    let signed: LinuxUnlockSigned = reply.body().map_err(Error::from)?;
    if !signed.is_valid() {
        return Err(Unsigned::Final(Error::Protocol("invalid Linux signature".into())));
    }
    Ok(signed.signature)
}

/// [`sign`] for a lock screen that also waits for a phone whose app its system
/// stopped: until [`REQUEST_TTL`] is over, the phone may come back (its user opens
/// the app) and is asked then. Any other phone that isn't connected is
/// [`Error::Offline`] at once, as with [`sign`].
///
/// The challenge stays the one the caller's PAM transaction made, so waiting
/// accepts nothing it wouldn't have accepted before.
pub(crate) async fn sign_when_awake(shared: &Shared, challenge: LinuxUnlockChallenge) -> Result<Vec<u8>> {
    let phone = challenge.phone;
    let give_up = tokio::time::sleep(REQUEST_TTL);
    tokio::pin!(give_up);
    let mut events = shared.subscribe();
    // The connection that isn't ready, and since when.
    let mut not_ready: Option<(usize, Instant)> = None;
    let rung = shared.session(&phone).is_none() && shared.call_for_unlock(&phone, REQUEST_TTL);
    if shared.session(&phone).is_none() && !rung && !shared.is_asleep(&phone) {
        return Err(Error::Offline);
    }
    loop {
        if let Some(session) = shared.session(&phone) {
            let asked = async {
                if shared.sleeps(&phone) {
                    wait_for_local_path(shared, &session, WOKEN_PATH_SETTLE).await;
                }
                ask_to_sign(shared, &session, challenge).await
            };
            let answer = tokio::select! {
                answer = asked => answer,
                () = &mut give_up => return Err(Error::Timeout),
            };
            // Its app was stopped before it answered, its old connection was already dead,
            // or it isn't ready so soon after it was opened (its direct path is still
            // being found, the prompt from before is still closing): it's asked again.
            // An answer of its owner's never is.
            match answer {
                Ok(signature) => return Ok(signature),
                Err(Unsigned::Final(error)) => return Err(error),
                Err(Unsigned::NotYet(error)) if !shared.sleeps(&phone) => return Err(error),
                Err(Unsigned::Closed) => {
                    if !shared.sleeps(&phone) || !ended_within(&session, LEFT_WITHIN).await {
                        return Err(Error::Denied);
                    }
                }
                Err(Unsigned::NotYet(error)) => {
                    let id = session.conn.stable_id();
                    let since = match not_ready {
                        Some((known, since)) if known == id => since,
                        _ => Instant::now(),
                    };
                    not_ready = Some((id, since));
                    tracing::info!(peer = %phone.short(), "a phone that just woke can't sign yet");
                    if !ended_within(&session, ASK_AGAIN).await {
                        if since.elapsed() >= READY_WITHIN {
                            return Err(error);
                        }
                        continue;
                    }
                }
            }
        } else if !shared.toggle_on(&phone, unlock::TOGGLE) {
            // Turned off, or unpaired, while it waited.
            return Err(Error::Denied);
        } else if rung && !shared.doorbell_wants(&phone).unlock && !shared.is_asleep(&phone) {
            // The ring didn't go out after all.
            return Err(Error::Offline);
        }
        tokio::select! {
            // Whatever changed, look again; and once a second in case events were missed.
            _ = events.recv() => {}
            () = tokio::time::sleep(Duration::from_secs(1)) => {}
            () = &mut give_up => return Err(Error::Timeout),
            () = shared.cancel.cancelled() => return Err(Error::Offline),
        }
    }
}

pub(crate) async fn forget(session: &Session, uid: Option<u32>) -> Result<()> {
    let req = uid.map_or(LinuxUnlockForget::All, |uid| LinuxUnlockForget::User { uid });
    let reply = session
        .request(Envelope::new(types::LINUX_UNLOCK_FORGET, &req)?, crate::session::REQUEST_TIMEOUT)
        .await?;
    Ok(reply.expect(types::OK)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a lock screen may ask a phone again after, and what it mustn't.
    #[test]
    fn only_what_nobody_answered_is_asked_again() {
        let not_yet = |reply: Envelope| {
            matches!(unsigned(&reply, types::LINUX_UNLOCK_SIGNED), Err(Unsigned::NotYet(Error::Denied)))
        };
        assert!(not_yet(Envelope::error(ErrorCode::Busy, "phone unlock prompt in progress")));
        assert!(not_yet(Envelope::error(ErrorCode::Denied, NOT_LOCAL)));
        for answered in [
            KeyRefusal::Declined.reply(),
            Envelope::error(ErrorCode::Denied, CLOSED),
            KeyRefusal::KeyGone.reply(),
            KeyRefusal::Unsupported.reply(),
            Envelope::error(ErrorCode::Denied, "too many tries"),
            gate_reply(Error::Denied),
            gate_reply(Error::NotPaired),
        ] {
            assert!(!not_yet(answered));
        }
        assert!(unsigned(&Envelope::empty(types::LINUX_UNLOCK_SIGNED), types::LINUX_UNLOCK_SIGNED).is_ok());
    }

    #[test]
    fn outgoing_attempts_only_serialize_against_the_same_phone() {
        let activity = Activity::default();
        let first = DeviceId([1; 32]);
        let second = DeviceId([2; 32]);
        let first_attempt = activity.try_begin(first, None).unwrap();
        assert!(activity.try_begin(first, None).is_none());
        let second_attempt = activity.try_begin(second, None).unwrap();
        let _cleanup = activity.begin_cleanup(first);
        assert!(first_attempt.cancellation.is_cancelled());
        assert!(!second_attempt.cancellation.is_cancelled());
    }

    #[test]
    fn one_pcs_prompt_doesnt_keep_another_pc_from_asking() {
        let activity = Activity::default();
        let (first, second) = (DeviceId([1; 32]), DeviceId([2; 32]));
        let one = activity.try_begin(first, Some((1, 1))).unwrap();
        assert!(activity.try_begin(first, Some((1, 2))).is_none(), "one at a time from a PC");
        let two = activity.try_begin(second, Some((2, 1))).expect("another PC may ask meanwhile");
        let _cleanup = activity.begin_cleanup(second);
        assert!(two.cancellation.is_cancelled() && !one.cancellation.is_cancelled());
        drop(one);
        assert!(activity.try_begin(first, Some((1, 3))).is_some(), "again once the first is over");
    }
}
