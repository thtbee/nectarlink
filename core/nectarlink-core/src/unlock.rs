// SPDX-License-Identifier: MPL-2.0
//! Unlock the PC with the phone (docs/adr/0009-unlock-with-phone.md,
//! docs/protocol/unlock.md). The user's Windows password is kept only sealed
//! under a key `K` the PC doesn't keep: the phone holds `K`, wrapped by a
//! Keystore key that needs the owner's fingerprint for every use, and returns
//! it for one unlock at a time.
//!
//! Here: sealing and opening the password (AES-256-GCM, bound to the PC, the
//! phone and the Windows user), the rules for unlock requests (single use, a
//! short expiry, only the enrolled phone may answer, a lockout after repeated
//! failures), and the messages on both sides. Only on a direct local path,
//! and only with the `unlock` toggle on at both ends.

use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, Weak},
    time::{Duration, Instant},
};

use nectarlink_protocol::{
    DeviceId, Envelope, ErrorCode, ProtocolError,
    messages::{UnlockEnroll, UnlockForget, UnlockRelease, UnlockRequest, UnlockWrapped, types, unlock},
};
use ring::{
    aead::{AES_256_GCM, Aad, LessSafeKey, NONCE_LEN, Nonce, UnboundKey},
    rand::{SecureRandom, SystemRandom},
};
use serde::{Deserialize, Serialize};

use crate::{Error, Result, node::Shared, session::Session};

/// Bytes in `K`.
pub const KEY_LEN: usize = 32;
/// How long the phone has to answer a request.
pub const REQUEST_TTL: Duration = Duration::from_secs(30);
/// How long the phone's owner has to agree to enrolling.
pub const ENROLL_TTL: Duration = Duration::from_secs(90);
/// How long a check of the connection's path waits for iroh to select one when
/// none is selected ([`Session::wait_for_selected_path`]).
const PATH_SETTLE: Duration = Duration::from_secs(2);
/// Capability a phone offers when it can hold a key behind a biometric.
pub const KEY: &str = unlock::CAP_KEY;
/// Capability a PC offers when it can unlock its locked session with a phone.
pub const PC: &str = unlock::CAP_PC;
pub const FROM_PHONE: &str = unlock::CAP_FROM_PHONE;
/// The per-device toggle, off by default on both sides.
pub const TOGGLE: &str = unlock::TOGGLE;
/// Failed unlocks allowed within [`FAILURE_WINDOW`] before a lockout.
pub const MAX_FAILURES: usize = 5;
pub const FAILURE_WINDOW: Duration = Duration::from_secs(15 * 60);
pub const LOCKOUT: Duration = Duration::from_secs(15 * 60);
/// Separates this use of the key from any other.
const DOMAIN: &[u8] = b"nectarlink-unlock-v1\0";
/// A pending forget of Windows unlock keys (`unlock.forget`).
pub const FORGET_UNLOCK: &str = crate::store::FORGET_UNLOCK;
/// A pending forget of Linux unlock keys (`unlock.linux.v1.forget`).
pub const FORGET_LINUX: &str = crate::store::FORGET_LINUX;
/// What a phone answers when unlocking is off for the PC. Phones before 0.1.7
/// sent it with `DENIED`, also when the connection wasn't local.
const OFF: &str = "unlocking is off";
/// What a phone before 0.1.7 answered with `DENIED` after too many unconfirmed prompts.
const RESTING: &str = "too many tries";

/// Secret bytes (`K`, or the password): overwritten when dropped, never printed.
pub struct Secret(zeroize::Zeroizing<Vec<u8>>);

impl Secret {
    pub fn new(bytes: Vec<u8>) -> Secret {
        Secret(bytes.into())
    }

    pub fn expose(&self) -> &[u8] {
        &self.0
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Secret({} bytes)", self.0.len())
    }
}

/// What a sealed password belongs to: opening it for any other PC, phone or
/// user fails, even with the right key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Binding {
    pub pc: DeviceId,
    pub phone: DeviceId,
    /// The Windows user's security identifier (`S-1-5-21-…`).
    pub user: String,
}

impl Binding {
    fn aad(&self) -> Vec<u8> {
        let user = self.user.as_bytes();
        let mut aad = Vec::with_capacity(DOMAIN.len() + 64 + 4 + user.len());
        aad.extend_from_slice(DOMAIN);
        aad.extend_from_slice(&self.pc.0);
        aad.extend_from_slice(&self.phone.0);
        aad.extend_from_slice(&(user.len() as u32).to_be_bytes());
        aad.extend_from_slice(user);
        aad
    }
}

/// The password, sealed under `K`: what the PC keeps on disk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sealed {
    pub nonce: [u8; NONCE_LEN],
    pub ciphertext: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum VaultError {
    #[error("no secure random numbers")]
    Random,
    #[error("the key isn't 32 bytes")]
    KeyLength,
    /// The key is wrong, or the sealed password was changed, or it belongs
    /// to another PC, phone or user.
    #[error("can't open the sealed password")]
    Open,
}

/// A new random `K`, for enrolling.
pub fn new_key() -> Result<Secret, VaultError> {
    let mut key = vec![0u8; KEY_LEN];
    SystemRandom::new().fill(&mut key).map_err(|_| VaultError::Random)?;
    Ok(Secret::new(key))
}

fn aead_key(key: &Secret) -> Result<LessSafeKey, VaultError> {
    if key.expose().len() != KEY_LEN {
        return Err(VaultError::KeyLength);
    }
    let unbound = UnboundKey::new(&AES_256_GCM, key.expose()).map_err(|_| VaultError::KeyLength)?;
    Ok(LessSafeKey::new(unbound))
}

/// Seals `password` under `key` for `binding`, with a fresh random nonce.
pub fn seal(password: &Secret, key: &Secret, binding: &Binding) -> Result<Sealed, VaultError> {
    let aead = aead_key(key)?;
    let mut nonce = [0u8; NONCE_LEN];
    SystemRandom::new().fill(&mut nonce).map_err(|_| VaultError::Random)?;
    let mut buffer = password.expose().to_vec();
    let sealed = aead.seal_in_place_append_tag(
        Nonce::assume_unique_for_key(nonce),
        Aad::from(binding.aad()),
        &mut buffer,
    );
    if sealed.is_err() {
        // Don't leave the plaintext copy behind.
        drop(Secret::new(buffer));
        return Err(VaultError::Open);
    }
    Ok(Sealed { nonce, ciphertext: buffer })
}

/// Opens `sealed` with `key` for `binding`.
pub fn open(sealed: &Sealed, key: &Secret, binding: &Binding) -> Result<Secret, VaultError> {
    let aead = aead_key(key)?;
    let mut buffer = sealed.ciphertext.clone();
    let opened =
        aead.open_in_place(Nonce::assume_unique_for_key(sealed.nonce), Aad::from(binding.aad()), &mut buffer);
    match opened {
        Ok(plain) => {
            let len = plain.len();
            buffer.truncate(len);
            Ok(Secret::new(buffer))
        }
        Err(_) => {
            drop(Secret::new(buffer));
            Err(VaultError::Open)
        }
    }
}

// ---- Requests ----

/// One unlock request's ID: random, so it can't be guessed.
pub type RequestId = [u8; 16];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    pub phone: DeviceId,
    pub user: String,
    pub expires: Instant,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refused {
    /// Too many failures; unlocking with the phone works again at `until`.
    LockedOut {
        until: Instant,
    },
    /// Not a request this PC made, or one already answered.
    Unknown,
    Expired,
    /// An answer from a device other than the one asked.
    WrongDevice,
    Random,
}

/// The PC's unlock requests and its record of failures.
#[derive(Debug, Default)]
pub struct Requests {
    pending: HashMap<RequestId, Request>,
    failures: VecDeque<Instant>,
    locked_until: Option<Instant>,
    in_flight: Weak<()>,
}

impl Requests {
    pub fn new() -> Requests {
        Requests::default()
    }

    /// Whether unlocking with the phone is locked out at `now`, and until when.
    pub fn locked_out(&self, now: Instant) -> Option<Instant> {
        self.locked_until.filter(|until| now < *until)
    }

    /// Starts a request to `phone` for `user`, unless locked out.
    pub fn begin(&mut self, phone: DeviceId, user: &str, now: Instant) -> Result<RequestId, Refused> {
        if let Some(until) = self.locked_out(now) {
            return Err(Refused::LockedOut { until });
        }
        self.pending.retain(|_, r| now < r.expires);
        let mut id = [0u8; 16];
        SystemRandom::new().fill(&mut id).map_err(|_| Refused::Random)?;
        self.pending.insert(id, Request { phone, user: user.to_owned(), expires: now + REQUEST_TTL });
        Ok(id)
    }

    /// Takes the answer to `id`, from `from`: each request can be answered
    /// once, before it expires, and only by the phone it was sent to. What it
    /// returns is then opened with the vault; report how that went with
    /// [`succeeded`](Self::succeeded) or [`failed`](Self::failed).
    pub fn answer(&mut self, id: &RequestId, from: DeviceId, now: Instant) -> Result<Request, Refused> {
        if let Some(until) = self.locked_out(now) {
            self.pending.remove(id);
            return Err(Refused::LockedOut { until });
        }
        let request = self.pending.remove(id).ok_or(Refused::Unknown)?;
        if now >= request.expires {
            return Err(Refused::Expired);
        }
        if request.phone != from {
            self.failed(now);
            return Err(Refused::WrongDevice);
        }
        Ok(request)
    }

    /// An unlock failed (the key didn't open the password, or a wrong device
    /// answered). Too many within the window lock it out for a while.
    pub fn failed(&mut self, now: Instant) {
        while self.failures.front().is_some_and(|at| now.duration_since(*at) >= FAILURE_WINDOW) {
            self.failures.pop_front();
        }
        self.failures.push_back(now);
        if self.failures.len() >= MAX_FAILURES {
            self.locked_until = Some(now + LOCKOUT);
            self.failures.clear();
            self.pending.clear();
        }
    }

    /// An unlock worked: earlier failures no longer count.
    pub fn succeeded(&mut self) {
        self.failures.clear();
    }

    /// Reserves the single in-flight prompt slot for this peer, returning a
    /// guard whose drop releases it. Returns `None` while another prompt is
    /// already in progress.
    pub(crate) fn try_begin_prompt(&mut self) -> Option<Arc<()>> {
        if self.in_flight.strong_count() != 0 {
            return None;
        }
        let guard = Arc::new(());
        self.in_flight = Arc::downgrade(&guard);
        Some(guard)
    }
}

enum PromptSlot {
    Ready(Arc<()>),
    LockedOut,
    Busy,
}

fn try_begin_prompt(
    prompts: &std::sync::Mutex<HashMap<DeviceId, Requests>>,
    peer: DeviceId,
    check_lockout: bool,
    now: Instant,
) -> PromptSlot {
    let mut map = lock(prompts);
    let entry = map.entry(peer).or_default();
    if check_lockout && entry.locked_out(now).is_some() {
        return PromptSlot::LockedOut;
    }
    match entry.try_begin_prompt() {
        Some(guard) => PromptSlot::Ready(guard),
        None => PromptSlot::Busy,
    }
}

// ---- On the wire ----

/// What the phone shows its owner before using its key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ask {
    pub pc_name: String,
    pub user_name: String,
    /// The Windows user's security identifier.
    pub user: String,
}

/// Why the phone didn't wrap or unwrap a key.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum KeyRefusal {
    /// The owner said no, or didn't answer in time.
    #[error("declined on the phone")]
    Declined,
    /// No strong biometric set up, or no secure key storage.
    #[error("this phone can't keep the key behind a fingerprint")]
    Unsupported,
    /// The key is gone (a fingerprint was added, or the app's data was
    /// cleared): the PC must enroll again.
    #[error("the phone's key is gone; turn unlocking on again")]
    KeyGone,
    /// The prompt closed without the owner's answer: the phone's system
    /// cancelled it, or its screen went away. Not a no, so not counted (#929).
    #[error("the phone's prompt closed without an answer")]
    Dismissed,
}

impl KeyRefusal {
    pub(crate) fn reply(&self) -> Envelope {
        match self {
            KeyRefusal::Declined => Envelope::error(ErrorCode::Denied, "declined"),
            KeyRefusal::Unsupported => Envelope::error(ErrorCode::Unsupported, "no strong biometric"),
            KeyRefusal::KeyGone => Envelope::error(ErrorCode::NotFound, "key gone"),
            KeyRefusal::Dismissed => {
                Envelope::error(ErrorCode::Other(unlock::ERR_DISMISSED.into()), "closed without an answer")
            }
        }
    }
}

/// PC side: why the platform won't start an unlock a phone asked for
/// (`unlock.from-phone`). Each is only reported; none loosens a check.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum FromPhoneRefusal {
    /// This PC can't unlock with a phone right now: its unlock service isn't
    /// running, or it can't tell which session is its own.
    #[error("not ready")]
    NotReady,
    /// The session isn't locked, so there's nothing to unlock.
    #[error("not locked")]
    NotLocked,
    /// Nobody has typed the password since NectarLink started here (ADR 0009:
    /// a restart always asks for the real password first).
    #[error("password first")]
    PasswordFirst,
    /// The signed-in user isn't set up to unlock with this phone.
    #[error("not enrolled")]
    NotEnrolled,
    /// A request from a phone is already waiting on the lock screen.
    #[error("busy")]
    Busy,
    /// Phones asked too often: none is taken for some minutes.
    #[error("too often")]
    TooOften,
}

/// Phone side: why a PC won't start an unlock this phone asked for, or why
/// this phone didn't ask. Carried by [`Error::PcUnlockRefused`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PcUnlockRefusal {
    /// Unlocking is off for the other device, here or on the PC.
    #[error("unlocking is off")]
    Off,
    /// Not on the same network (or the USB cable) as the PC.
    #[error("not on the same network")]
    Away,
    /// The PC's session isn't locked.
    #[error("the PC isn't locked")]
    NotLocked,
    /// The PC needs its password typed once since NectarLink started there.
    #[error("the PC needs its password first")]
    PasswordFirst,
    /// The account on the PC isn't set up to unlock with this phone.
    #[error("not set up for this phone")]
    NotEnrolled,
    /// The PC can't unlock with a phone right now.
    #[error("the PC isn't ready to unlock")]
    NotReady,
    /// The PC is already waiting on an unlock from a phone.
    #[error("the PC is already unlocking")]
    Busy,
    /// The PC was asked too often, and takes no more for some minutes.
    #[error("asked to unlock too often")]
    TooOften,
}

impl PcUnlockRefusal {
    /// The message a PC sends with `DENIED` for this refusal.
    pub fn wire(self) -> &'static str {
        match self {
            PcUnlockRefusal::Off => unlock::FROM_PHONE_OFF,
            PcUnlockRefusal::Away => unlock::FROM_PHONE_AWAY,
            PcUnlockRefusal::NotLocked => unlock::FROM_PHONE_NOT_LOCKED,
            PcUnlockRefusal::PasswordFirst => unlock::FROM_PHONE_PASSWORD_FIRST,
            PcUnlockRefusal::NotEnrolled => unlock::FROM_PHONE_NOT_ENROLLED,
            PcUnlockRefusal::NotReady => unlock::FROM_PHONE_NOT_READY,
            PcUnlockRefusal::Busy => unlock::FROM_PHONE_BUSY,
            PcUnlockRefusal::TooOften => unlock::FROM_PHONE_TOO_OFTEN,
        }
    }

    /// The refusal a PC's `DENIED` message names, if it's one of ours. Exact
    /// match only: anything else (a PC before 0.1.7) stays a plain denial.
    pub fn from_wire(msg: &str) -> Option<PcUnlockRefusal> {
        [
            PcUnlockRefusal::Off,
            PcUnlockRefusal::Away,
            PcUnlockRefusal::NotLocked,
            PcUnlockRefusal::PasswordFirst,
            PcUnlockRefusal::NotEnrolled,
            PcUnlockRefusal::NotReady,
            PcUnlockRefusal::Busy,
            PcUnlockRefusal::TooOften,
        ]
        .into_iter()
        .find(|r| r.wire() == msg)
    }
}

impl From<FromPhoneRefusal> for PcUnlockRefusal {
    fn from(refusal: FromPhoneRefusal) -> Self {
        match refusal {
            FromPhoneRefusal::NotReady => PcUnlockRefusal::NotReady,
            FromPhoneRefusal::NotLocked => PcUnlockRefusal::NotLocked,
            FromPhoneRefusal::PasswordFirst => PcUnlockRefusal::PasswordFirst,
            FromPhoneRefusal::NotEnrolled => PcUnlockRefusal::NotEnrolled,
            FromPhoneRefusal::Busy => PcUnlockRefusal::Busy,
            FromPhoneRefusal::TooOften => PcUnlockRefusal::TooOften,
        }
    }
}

/// Why unlocking may not happen over `session` right now, if it may not: the
/// toggle is off here for the other device ([`PcUnlockRefusal::Off`]), or the
/// two aren't on the same network ([`PcUnlockRefusal::Away`]).
fn not_allowed_because(shared: &Shared, session: &Session) -> Option<PcUnlockRefusal> {
    if !shared.toggle_on(&session.peer, TOGGLE) {
        Some(PcUnlockRefusal::Off)
    } else if !on_local_network(shared, session) {
        Some(PcUnlockRefusal::Away)
    } else {
        None
    }
}

/// Phone side: what the PC's error answer to `unlock.from-phone` means here.
/// `DENIED` with one of our messages says why; any other `DENIED` (a PC before
/// 0.1.7) stays [`Error::Denied`].
pub(crate) fn from_phone_refusal(error: ProtocolError) -> Error {
    if let ProtocolError::Remote { code: ErrorCode::Denied, msg } = &error
        && let Some(refusal) = PcUnlockRefusal::from_wire(msg)
    {
        return Error::PcUnlockRefused(refusal);
    }
    error.into()
}

/// Whether unlocking may happen over `session`: the toggle is on here for the
/// other device, and the two are on the same network right now.
fn allowed(shared: &Shared, session: &Session) -> bool {
    shared.toggle_on(&session.peer, TOGGLE) && on_local_network(shared, session)
}

/// Phone side: the answer to an unlock request while it isn't [`allowed`]: off
/// for this PC, or not on its network. Neither is the owner's no, so neither is
/// `DENIED`, which the PC counts toward its lockout.
fn not_allowed(shared: &Shared, session: &Session) -> Envelope {
    if on_local_network(shared, session) || !shared.toggle_on(&session.peer, TOGGLE) {
        Envelope::error(ErrorCode::Unsupported, OFF)
    } else {
        Envelope::error(ErrorCode::Other(unlock::ERR_AWAY.into()), "not on this network")
    }
}

/// Whether `session` runs over the USB cable (adb's tunnel or the phone's USB
/// tethering) or a direct path to an address on this network
/// (`Shared::is_unlock_local_ip`). Never a relay, a tailnet or an internet
/// address, even with away mode on, and not while no path is selected.
pub(crate) fn on_local_network(shared: &Shared, session: &Session) -> bool {
    if session.path().is_cable() {
        return true;
    }
    session.selected_direct_addr().is_some_and(|addr| shared.is_unlock_local_ip(&session.peer, addr.ip()))
}

/// [`on_local_network`] by the networks as last read, for judging how near the other
/// device is: a network change doesn't make it look away until they're read again.
pub(crate) fn seems_on_local_network(shared: &Shared, session: &Session) -> bool {
    if session.path().is_cable() {
        return true;
    }
    session.selected_direct_addr().is_some_and(|addr| shared.seems_local_ip(&session.peer, addr.ip()))
}

fn binding(pc: DeviceId, phone: DeviceId, user: &str) -> Binding {
    Binding { pc, phone, user: user.to_owned() }
}

/// The PC's own name, as the phone shows it.
fn pc_name(shared: &Shared) -> String {
    shown_name(&shared.local.read().unwrap_or_else(|e| e.into_inner()).device.name)
}

/// `name` without control characters, short enough for a prompt.
pub(crate) fn shown_name(name: &str) -> String {
    name.chars().filter(|c| !c.is_control()).take(unlock::MAX_NAME / 4).collect()
}

/// Handles `unlock.*` messages. Returns whether the message was one of them.
pub(crate) async fn handle(shared: &Arc<Shared>, session: &Arc<Session>, env: &Envelope) -> Result<bool> {
    let reply = match env.t.as_str() {
        // Phone side: wrap a key for this PC.
        types::UNLOCK_ENROLL => match env.body::<UnlockEnroll>() {
            Ok(enroll) if enroll.is_valid() => {
                session.wait_for_selected_path(PATH_SETTLE).await;
                shared.prefer_hotspot(session).await;
                // Unsupported, not Denied: the PC then says to turn it on here,
                // rather than that the phone's owner said no (#579).
                if !shared.toggle_on(&session.peer, TOGGLE) {
                    Envelope::error(ErrorCode::Unsupported, "unlocking is off")
                } else if !on_local_network(shared, session) {
                    Envelope::error(ErrorCode::Denied, "not on this network")
                } else {
                    match try_begin_prompt(&shared.unlock_prompts, session.peer, false, Instant::now()) {
                        PromptSlot::Busy | PromptSlot::LockedOut => {
                            Envelope::error(ErrorCode::Busy, "unlock prompt in progress")
                        }
                        PromptSlot::Ready(_prompt_guard) => {
                            let user = enroll.user.clone();
                            let ask = Ask {
                                pc_name: shown_name(&shared.peer_name(&session.peer)),
                                user_name: enroll.user_name,
                                user: enroll.user,
                            };
                            let key = Secret::new(enroll.key);
                            let (platform, pc) = (shared.platform.clone(), session.peer);
                            let platform_guard = Arc::clone(&_prompt_guard);
                            let wrapped = tokio::time::timeout(
                                ENROLL_TTL,
                                tokio::task::spawn_blocking(move || {
                                    let _guard = platform_guard;
                                    platform.unlock_wrap(&pc, &ask, key.expose())
                                }),
                            )
                            .await;
                            match wrapped {
                                Ok(Ok(Ok(wrapped)))
                                    if !wrapped.is_empty() && wrapped.len() <= unlock::MAX_WRAPPED =>
                                {
                                    // A forget this phone still owes the PC would drop the new key.
                                    enrolled(shared, &session.peer, FORGET_UNLOCK, &user);
                                    Envelope::new(types::UNLOCK_WRAPPED, &UnlockWrapped { wrapped })?
                                }
                                // Nothing counts enrollments: a closed prompt reads as not agreed,
                                // to PCs of every version alike.
                                Ok(Ok(Err(KeyRefusal::Dismissed))) => KeyRefusal::Declined.reply(),
                                Ok(Ok(Err(refusal))) => refusal.reply(),
                                _ => KeyRefusal::Declined.reply(),
                            }
                        }
                    }
                }
            }
            _ => Envelope::error(ErrorCode::BadMessage, "invalid unlock.enroll"),
        },
        // Phone side: release the key for one unlock.
        types::UNLOCK_REQUEST => match env.body::<UnlockRequest>() {
            Ok(request) if request.is_valid() => {
                session.wait_for_selected_path(PATH_SETTLE).await;
                shared.prefer_hotspot(session).await;
                if !allowed(shared, session) {
                    not_allowed(shared, session)
                } else {
                    match try_begin_prompt(&shared.unlock_prompts, session.peer, true, Instant::now()) {
                        PromptSlot::LockedOut => {
                            // Too many prompts from this PC went unconfirmed: don't ask again for now.
                            Envelope::error(ErrorCode::Other(unlock::ERR_RESTING.into()), RESTING)
                        }
                        PromptSlot::Busy => Envelope::error(ErrorCode::Busy, "unlock prompt in progress"),
                        PromptSlot::Ready(_prompt_guard) => {
                            // The phone names the PC as it knows it, not as the PC says.
                            let ask = Ask {
                                pc_name: shown_name(&shared.peer_name(&session.peer)),
                                user_name: request.user_name,
                                user: request.user,
                            };
                            let (platform, pc, wrapped) =
                                (shared.platform.clone(), session.peer, request.wrapped);
                            let platform_guard = Arc::clone(&_prompt_guard);
                            let key = tokio::time::timeout(
                                REQUEST_TTL,
                                tokio::task::spawn_blocking(move || {
                                    let _guard = platform_guard;
                                    platform.unlock_unwrap(&pc, &ask, &wrapped).map(Secret::new)
                                }),
                            )
                            .await;
                            session.wait_for_selected_path(PATH_SETTLE).await;
                            let mut prompts = lock(&shared.unlock_prompts);
                            let counted = prompts.entry(session.peer).or_default();
                            match key {
                                // Turned off, or off the network, while the owner was asked: the key
                                // stays here.
                                Ok(Ok(Ok(_))) if !allowed(shared, session) => not_allowed(shared, session),
                                Ok(Ok(Ok(key))) if key.expose().len() == unlock::KEY_LEN => {
                                    counted.succeeded();
                                    Envelope::new(
                                        types::UNLOCK_RELEASE,
                                        &UnlockRelease {
                                            request: request.request,
                                            key: key.expose().to_vec(),
                                        },
                                    )?
                                }
                                Ok(Ok(Err(KeyRefusal::Declined))) | Err(_) => {
                                    counted.failed(Instant::now());
                                    KeyRefusal::Declined.reply()
                                }
                                // Closed without the owner's answer (#929), unsupported or gone: no
                                // prompt the owner turned down, so not counted here or on the PC.
                                Ok(Ok(Err(refusal))) => refusal.reply(),
                                _ => KeyRefusal::Declined.reply(),
                            }
                        }
                    }
                }
            }
            _ => Envelope::error(ErrorCode::BadMessage, "invalid unlock.request"),
        },
        types::UNLOCK_FROM_PHONE => {
            if env.has_body() {
                Envelope::error(ErrorCode::BadMessage, "invalid unlock.from-phone")
            } else {
                // Still DENIED, so phones before 0.1.7 show what they always did;
                // the message says which check failed.
                session.wait_for_selected_path(PATH_SETTLE).await;
                shared.prefer_hotspot(session).await;
                let started = match not_allowed_because(shared, session) {
                    Some(refusal) => Err(refusal),
                    None => shared.platform.unlock_from_phone(session.peer).map_err(PcUnlockRefusal::from),
                };
                match started {
                    Ok(()) => Envelope::empty(types::UNLOCK_FROM_PHONE),
                    Err(refusal) => {
                        tracing::info!(
                            peer = %session.peer.short(),
                            reason = refusal.wire(),
                            "refused an unlock the phone asked for"
                        );
                        Envelope::error(ErrorCode::Denied, refusal.wire())
                    }
                }
            }
        }
        // Either side: the other one turned it off.
        types::UNLOCK_FORGET => {
            // No user means every user; a body that doesn't parse, or names a user
            // that isn't valid, means nothing.
            let Ok(forget) = env.body::<UnlockForget>() else {
                tracing::warn!(peer = %session.peer.short(), "ignored an unlock.forget that doesn't parse");
                return Ok(true);
            };
            if forget.user.as_deref().is_some_and(|u| !unlock::user_ok_pub(u)) {
                tracing::warn!(peer = %session.peer.short(), "ignored an unlock.forget for an invalid user");
                return Ok(true);
            }
            let user = forget.user.as_deref();
            let _ = shared.store.remove_unlock(&session.peer, user);
            let (platform, pc, user) = (shared.platform.clone(), session.peer, user.map(str::to_owned));
            let _ = tokio::task::spawn_blocking(move || platform.unlock_forget(&pc, user.as_deref())).await;
            return Ok(true);
        }
        _ => return Ok(false),
    };
    session.send(reply.reply_to(env.id)).await?;
    Ok(true)
}

/// Phone side: asks the PC to start a fresh biometric prompt. A refusal, here
/// or on a PC from 0.1.7, says why ([`Error::PcUnlockRefused`]); an older PC's
/// refusal is [`Error::Denied`].
pub(crate) async fn request_from_phone(shared: &Shared, session: &Session) -> Result<()> {
    session.wait_for_selected_path(PATH_SETTLE).await;
    shared.prefer_hotspot(session).await;
    if let Some(refusal) = not_allowed_because(shared, session) {
        return Err(Error::PcUnlockRefused(refusal));
    }
    if !shared.offers(&session.peer, FROM_PHONE).unwrap_or(false) {
        return Err(Error::Unsupported);
    }
    let reply =
        session.request(Envelope::empty(types::UNLOCK_FROM_PHONE), crate::session::REQUEST_TIMEOUT).await?;
    reply.expect(types::UNLOCK_FROM_PHONE).map_err(from_phone_refusal)
}

/// PC side: enrolls `user` to unlock with `phone`. The phone's owner agrees
/// and confirms with a strong biometric; the password is then kept only
/// sealed under a key the phone holds.
pub(crate) async fn enroll(
    shared: &Arc<Shared>,
    session: &Arc<Session>,
    user: &str,
    user_name: &str,
    password: &Secret,
) -> Result<()> {
    if !shared.offers(&session.peer, KEY)? || !shared.we_offer(PC) {
        return Err(Error::Unsupported);
    }
    if !shared.toggle_on(&session.peer, TOGGLE) {
        return Err(Error::Denied);
    }
    session.wait_for_selected_path(PATH_SETTLE).await;
    shared.prefer_hotspot(session).await;
    if !on_local_network(shared, session) {
        return Err(Error::Offline);
    }
    let key = new_key().map_err(|e| Error::Internal(e.to_string()))?;
    let enroll = UnlockEnroll {
        pc_name: pc_name(shared),
        user_name: user_name.to_owned(),
        user: user.to_owned(),
        key: key.expose().to_vec(),
    };
    if !enroll.is_valid() {
        return Err(Error::Protocol("invalid user for unlocking".into()));
    }
    let env = Envelope::new(types::UNLOCK_ENROLL, &enroll)?;
    drop(Secret::new(enroll.key));
    let reply = session.request(env, ENROLL_TTL + Duration::from_secs(5)).await?;
    let wrapped: UnlockWrapped = reply.expect_body(types::UNLOCK_WRAPPED)?;
    if !wrapped.is_valid() {
        return Err(Error::Protocol("invalid unlock.wrapped".into()));
    }
    // Before saving: a forget still owed to the phone would drop the key it just made.
    enrolled(shared, &session.peer, FORGET_UNLOCK, user);
    let sealed = seal(password, &key, &binding(shared.id, session.peer, user))
        .map_err(|e| Error::Internal(e.to_string()))?;
    shared.store.save_unlock(
        &session.peer,
        &crate::store::UnlockEntry {
            user: user.to_owned(),
            user_name: user_name.to_owned(),
            sealed,
            wrapped: wrapped.wrapped,
            enrolled_at: crate::now_unix(),
        },
    )?;
    Ok(())
}

/// PC side: asks `phone` for the key to `user`'s password and opens it. The
/// phone's owner confirms with their biometric.
pub(crate) async fn password(shared: &Arc<Shared>, session: &Arc<Session>, user: &str) -> Result<Secret> {
    if !shared.offers(&session.peer, KEY)? || !shared.we_offer(PC) {
        return Err(Error::Unsupported);
    }
    // Not a no from the phone's owner, so the PC can go on to another phone
    // (#535): one with unlocking off can't, one away from this network is away.
    if !shared.toggle_on(&session.peer, TOGGLE) {
        return Err(Error::Unsupported);
    }
    session.wait_for_selected_path(PATH_SETTLE).await;
    shared.prefer_hotspot(session).await;
    if !on_local_network(shared, session) {
        return Err(Error::Offline);
    }
    let entry = shared.store.unlock_entry(&session.peer, user)?.ok_or(Error::NotFound)?;
    let id = lock(&shared.unlock_requests).begin(session.peer, user, Instant::now()).map_err(refused)?;
    let request = UnlockRequest {
        request: id.to_vec(),
        pc_name: pc_name(shared),
        user_name: entry.user_name.clone(),
        user: user.to_owned(),
        wrapped: entry.wrapped.clone(),
    };
    let reply = session.request(Envelope::new(types::UNLOCK_REQUEST, &request)?, REQUEST_TTL).await;
    let release = reply.and_then(|r| r.expect_body::<UnlockRelease>(types::UNLOCK_RELEASE).map_err(refusal));
    let release = match release {
        Ok(release) => release,
        Err(e) => {
            // The request is used up; a key that's gone means enrolling again. A
            // declined or unanswered prompt counts toward the lockout, so the lock
            // screen can't keep asking the phone's owner. A phone with unlocking
            // off, away or resting, or whose prompt closed without an answer, said
            // nothing about the owner: not counted.
            let now = Instant::now();
            let mut requests = lock(&shared.unlock_requests);
            let _ = requests.answer(&id, session.peer, now);
            if matches!(e, Error::Denied | Error::Timeout) {
                requests.failed(now);
            }
            return Err(e);
        }
    };
    let key = Secret::new(release.key);
    // Unlocking may have been turned off, the phone forgotten, or the network left
    // while the phone asked its owner: then the key opens nothing.
    let still_enrolled = shared
        .store
        .unlock_entry(&session.peer, user)?
        .is_some_and(|now| now.enrolled_at == entry.enrolled_at && now.wrapped == entry.wrapped);
    session.wait_for_selected_path(PATH_SETTLE).await;
    // Not counted, and not a decline either: say what changed.
    let changed = if !still_enrolled {
        Some(Error::NotFound)
    } else if !shared.toggle_on(&session.peer, TOGGLE) {
        Some(Error::Unsupported)
    } else if !on_local_network(shared, session) {
        Some(Error::Offline)
    } else {
        None
    };
    if let Some(changed) = changed {
        let _ = lock(&shared.unlock_requests).answer(&id, session.peer, Instant::now());
        return Err(changed);
    }
    let now = Instant::now();
    let mut requests = lock(&shared.unlock_requests);
    if release.request.as_slice() != id.as_slice() || key.expose().len() != KEY_LEN {
        requests.failed(now);
        return Err(Error::Protocol("invalid unlock.release".into()));
    }
    requests.answer(&id, session.peer, now).map_err(refused)?;
    match open(&entry.sealed, &key, &binding(shared.id, session.peer, user)) {
        Ok(password) => {
            requests.succeeded();
            Ok(password)
        }
        Err(_) => {
            requests.failed(now);
            Err(Error::Denied)
        }
    }
}

/// What a phone's error answer to `unlock.request` means here. Only the owner's
/// no stays [`Error::Denied`], which counts toward the lockout; unlocking off
/// on the phone and the phone resting are [`Error::Unsupported`], a phone
/// that doesn't see the connection as local is [`Error::Offline`], and a
/// prompt that closed without the owner's answer, or a phone still showing
/// another one, is [`Error::Declined`]. Then
/// the PC goes on to its other phones.
fn refusal(error: ProtocolError) -> Error {
    if let ProtocolError::Remote { code, msg } = &error {
        match code {
            // Phones before 0.1.7 said these with DENIED. The texts are frozen in
            // those releases; drop this once they're gone.
            ErrorCode::Denied if msg == OFF || msg == RESTING => return Error::Unsupported,
            ErrorCode::Other(code) if code == unlock::ERR_AWAY => return Error::Offline,
            ErrorCode::Other(code) if code == unlock::ERR_RESTING => return Error::Unsupported,
            ErrorCode::Other(code) if code == unlock::ERR_DISMISSED => return Error::Declined,
            // Another prompt is still open there: the owner didn't say no to this one.
            ErrorCode::Busy => return Error::Declined,
            _ => {}
        }
    }
    error.into()
}

/// Forgets `user` (or everyone) for `peer`: on a PC its sealed passwords, and
/// either side tells the other to drop its part, now if connected, else at the
/// next connection.
pub(crate) async fn forget(shared: &Arc<Shared>, peer: &DeviceId, user: Option<&str>) -> Result<()> {
    record_forget(shared, peer, FORGET_UNLOCK, user)?;
    let _ = deliver_now(shared, peer).await;
    Ok(())
}

/// The part of a forget that happens at once: a PC's sealed passwords go, and
/// what the other side must be told is noted before anything is sent, so
/// quitting, a lost send or turning unlocking straight back on can't drop or
/// reorder it.
pub(crate) fn record_forget(shared: &Shared, peer: &DeviceId, kind: &str, user: Option<&str>) -> Result<()> {
    if kind == FORGET_UNLOCK {
        shared.store.remove_unlock(peer, user)?;
    }
    shared.store.add_unlock_forget_pending(peer, kind, user)
}

/// Tells `peer` what it's owed if it's connected. Ok when it isn't.
pub(crate) async fn deliver_now(shared: &Arc<Shared>, peer: &DeviceId) -> Result<()> {
    match shared.session(peer) {
        Some(session) => send_owed_forgets(shared.clone(), session).await,
        None => Ok(()),
    }
}

async fn send_forget(session: &Session, user: Option<&str>) -> Result<()> {
    let forget = UnlockForget { user: user.map(str::to_owned) };
    // A send that fails leaves it owed: the connection is going.
    session.send(Envelope::new(types::UNLOCK_FORGET, &forget)?).await.map_err(|_| Error::Offline)
}

/// `user` just enrolled with `peer`: a forget still owed for that user, or for
/// everyone, is older than the new key and would drop it, so it goes.
pub(crate) fn enrolled(shared: &Shared, peer: &DeviceId, kind: &str, user: &str) {
    if let Err(error) = shared.store.clear_unlock_forget_pending_for(peer, kind, user) {
        tracing::warn!(peer = %peer.short(), %error, "couldn't drop an owed unlock forget");
    }
}

/// Whether a forget that failed with `error` is worth sending again later: the
/// other side didn't get it, rather than refused it.
pub(crate) fn retry_later(error: &Error) -> bool {
    matches!(error, Error::Offline | Error::Network(_) | Error::Timeout)
}

/// Sends `session`'s peer the forgets it's owed, at a new connection or right
/// after one is noted. Each stays noted until it's delivered, or refused for
/// good, and only then is removed, by its id: one noted again meanwhile stays,
/// and one dropped meanwhile (that user enrolled again, or unlocking turned
/// back on) isn't sent. One that doesn't get through stays for the next
/// connection. Returns the first error.
///
/// At a new connection the peer is already online, so a lock-screen request
/// can come first; a phone with unlocking off answers it `UNSUPPORTED`, which
/// the PC doesn't count.
pub(crate) async fn send_owed_forgets(shared: Arc<Shared>, session: Arc<Session>) -> Result<()> {
    let mut first = Ok(());
    for owed in shared.store.unlock_forget_pending(&session.peer)? {
        if !shared.store.unlock_forget_pending_has(owed.id)? {
            continue;
        }
        let sent = match owed.kind.as_str() {
            FORGET_UNLOCK => send_forget(&session, owed.user.as_deref()).await,
            FORGET_LINUX => match owed.user.as_deref().map(str::parse::<u32>) {
                None => crate::linux_unlock::forget(&session, None).await,
                Some(Ok(uid)) => crate::linux_unlock::forget(&session, Some(uid)).await,
                Some(Err(_)) => Err(Error::Protocol("invalid Linux account".into())),
            },
            other => Err(Error::Protocol(format!("unknown unlock forget {other}"))),
        };
        if let Err(error) = &sent
            && retry_later(error)
        {
            return first.and(sent);
        }
        shared.store.remove_unlock_forget_pending(owed.id)?;
        if first.is_ok() {
            first = sent;
        }
    }
    first
}

fn refused(refused: Refused) -> Error {
    match refused {
        Refused::LockedOut { .. } | Refused::WrongDevice => Error::Denied,
        Refused::Expired => Error::Timeout,
        Refused::Unknown => Error::Protocol("unknown unlock request".into()),
        Refused::Random => Error::Internal("no secure random numbers".into()),
    }
}

fn lock<T>(m: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn binding() -> Binding {
        Binding { pc: DeviceId([1; 32]), phone: DeviceId([2; 32]), user: "S-1-5-21-1-2-3-1001".into() }
    }

    fn password() -> Secret {
        Secret::new(b"correct horse battery staple".to_vec())
    }

    #[test]
    fn a_sealed_password_opens_only_with_its_key_and_binding() {
        let key = new_key().unwrap();
        let sealed = seal(&password(), &key, &binding()).unwrap();
        assert_ne!(sealed.ciphertext.as_slice(), password().expose(), "not stored in the clear");
        assert_eq!(open(&sealed, &key, &binding()).unwrap().expose(), password().expose());

        let other_key = new_key().unwrap();
        assert_eq!(open(&sealed, &other_key, &binding()).unwrap_err(), VaultError::Open);
        for other in [
            Binding { pc: DeviceId([9; 32]), ..binding() },
            Binding { phone: DeviceId([9; 32]), ..binding() },
            Binding { user: "S-1-5-21-1-2-3-1002".into(), ..binding() },
        ] {
            assert_eq!(open(&sealed, &key, &other).unwrap_err(), VaultError::Open, "{other:?}");
        }
    }

    #[test]
    fn a_changed_sealed_password_doesnt_open() {
        let key = new_key().unwrap();
        let mut sealed = seal(&password(), &key, &binding()).unwrap();
        sealed.ciphertext[0] ^= 1;
        assert_eq!(open(&sealed, &key, &binding()).unwrap_err(), VaultError::Open);
        let mut sealed = seal(&password(), &key, &binding()).unwrap();
        sealed.nonce[0] ^= 1;
        assert_eq!(open(&sealed, &key, &binding()).unwrap_err(), VaultError::Open);
    }

    #[test]
    fn each_seal_uses_a_new_nonce_and_keys_must_be_32_bytes() {
        let key = new_key().unwrap();
        let a = seal(&password(), &key, &binding()).unwrap();
        let b = seal(&password(), &key, &binding()).unwrap();
        assert_ne!(a.nonce, b.nonce);
        assert_ne!(a.ciphertext, b.ciphertext);
        assert_eq!(
            seal(&password(), &Secret::new(vec![0; 16]), &binding()).unwrap_err(),
            VaultError::KeyLength
        );
    }

    #[test]
    fn secrets_are_never_printed() {
        assert_eq!(format!("{:?}", password()), "Secret(28 bytes)");
    }

    #[test]
    fn a_request_is_answered_once_in_time_by_its_phone() {
        let now = Instant::now();
        let phone = DeviceId([2; 32]);
        let mut requests = Requests::new();
        let id = requests.begin(phone, "S-1", now).unwrap();
        let request = requests.answer(&id, phone, now + Duration::from_secs(5)).unwrap();
        assert_eq!((request.phone, request.user.as_str()), (phone, "S-1"));
        assert_eq!(requests.answer(&id, phone, now).unwrap_err(), Refused::Unknown, "only once");

        let late = requests.begin(phone, "S-1", now).unwrap();
        assert_eq!(requests.answer(&late, phone, now + REQUEST_TTL).unwrap_err(), Refused::Expired);

        let stolen = requests.begin(phone, "S-1", now).unwrap();
        assert_eq!(requests.answer(&stolen, DeviceId([7; 32]), now).unwrap_err(), Refused::WrongDevice);
        assert_eq!(
            requests.answer(&stolen, phone, now).unwrap_err(),
            Refused::Unknown,
            "used up by the wrong device"
        );

        assert_eq!(requests.answer(&[0; 16], phone, now).unwrap_err(), Refused::Unknown);
    }

    fn remote(code: ErrorCode, msg: &str) -> ProtocolError {
        ProtocolError::Remote { code, msg: msg.into() }
    }

    #[test]
    fn only_the_owners_no_counts_as_a_decline() {
        let counted = |e: &Error| matches!(e, Error::Denied | Error::Timeout);
        let declined = refusal(remote(ErrorCode::Denied, "declined"));
        assert!(matches!(declined, Error::Denied) && counted(&declined));
        let busy = refusal(remote(ErrorCode::Busy, "busy"));
        assert!(matches!(busy, Error::Declined) && !counted(&busy), "it has another prompt open");

        let off = refusal(remote(ErrorCode::Unsupported, OFF));
        assert!(matches!(off, Error::Unsupported) && !counted(&off));
        let away = refusal(remote(ErrorCode::Other(unlock::ERR_AWAY.into()), "not on this network"));
        assert!(matches!(away, Error::Offline) && !counted(&away));
        let resting = refusal(remote(ErrorCode::Other(unlock::ERR_RESTING.into()), RESTING));
        assert!(matches!(resting, Error::Unsupported) && !counted(&resting));
        // The phone's system closed the prompt before its owner answered (#929).
        let dismissed = refusal(remote(ErrorCode::Other(unlock::ERR_DISMISSED.into()), "closed"));
        assert!(matches!(dismissed, Error::Declined) && !counted(&dismissed));
        assert!(matches!(refusal(remote(ErrorCode::NotFound, "key gone")), Error::NotFound));

        // An unknown code isn't counted.
        let unknown = refusal(remote(ErrorCode::Other("UNLOCK_SOMETHING_NEW".into()), "?"));
        assert!(matches!(unknown, Error::Protocol(_)) && !counted(&unknown));
    }

    #[test]
    fn a_0_1_6_phone_off_or_away_and_resting_isnt_counted() {
        // 0.1.6 phones sent these exact texts with DENIED; "unlocking is off"
        // there also meant "not on this network". Either way it's not a no.
        assert_eq!(OFF, "unlocking is off");
        assert_eq!(RESTING, "too many tries");
        assert!(matches!(refusal(remote(ErrorCode::Denied, "unlocking is off")), Error::Unsupported));
        assert!(matches!(refusal(remote(ErrorCode::Denied, "too many tries")), Error::Unsupported));
        // Only exactly those.
        assert!(matches!(refusal(remote(ErrorCode::Denied, "unlocking is off ")), Error::Denied));
        assert!(matches!(refusal(remote(ErrorCode::Denied, "Too many tries")), Error::Denied));
    }

    #[test]
    fn the_new_codes_keep_their_wire_names() {
        assert_eq!(unlock::ERR_AWAY.parse::<ErrorCode>().unwrap(), ErrorCode::Other("UNLOCK_AWAY".into()));
        assert_eq!(
            unlock::ERR_RESTING.parse::<ErrorCode>().unwrap(),
            ErrorCode::Other("UNLOCK_RESTING".into())
        );
        assert_eq!(
            unlock::ERR_DISMISSED.parse::<ErrorCode>().unwrap(),
            ErrorCode::Other("UNLOCK_DISMISSED".into())
        );
    }

    #[test]
    fn a_dismissed_prompt_goes_out_as_its_own_code_and_reads_back_uncounted() {
        let reply = KeyRefusal::Dismissed.reply();
        let Err(error) = reply.expect(types::UNLOCK_RELEASE) else { panic!("an error reply") };
        let ProtocolError::Remote { code, .. } = &error else { panic!("a remote error: {error:?}") };
        assert_eq!(*code, ErrorCode::Other(unlock::ERR_DISMISSED.into()));
        assert!(matches!(refusal(error), Error::Declined));
        // A real no keeps its code, which the PC counts.
        let Err(error) = KeyRefusal::Declined.reply().expect(types::UNLOCK_RELEASE) else {
            panic!("an error reply")
        };
        assert!(matches!(refusal(error), Error::Denied));
    }

    const PC_REFUSALS: [PcUnlockRefusal; 8] = [
        PcUnlockRefusal::Off,
        PcUnlockRefusal::Away,
        PcUnlockRefusal::NotLocked,
        PcUnlockRefusal::PasswordFirst,
        PcUnlockRefusal::NotEnrolled,
        PcUnlockRefusal::NotReady,
        PcUnlockRefusal::Busy,
        PcUnlockRefusal::TooOften,
    ];

    #[test]
    fn a_from_phone_refusal_round_trips_through_its_message() {
        for refusal in PC_REFUSALS {
            assert_eq!(PcUnlockRefusal::from_wire(refusal.wire()), Some(refusal), "{refusal:?}");
            let error = from_phone_refusal(remote(ErrorCode::Denied, refusal.wire()));
            assert!(matches!(error, Error::PcUnlockRefused(r) if r == refusal), "{error:?}");
        }
        let messages: std::collections::HashSet<_> = PC_REFUSALS.iter().map(|r| r.wire()).collect();
        assert_eq!(messages.len(), PC_REFUSALS.len(), "each reason has its own message");
    }

    #[test]
    fn the_from_phone_messages_are_frozen() {
        // Phones match these exactly; changing one turns its reason back into
        // a plain denial on every phone already out there.
        assert_eq!(PcUnlockRefusal::Off.wire(), "from-phone: off");
        assert_eq!(PcUnlockRefusal::Away.wire(), "from-phone: away");
        assert_eq!(PcUnlockRefusal::NotLocked.wire(), "from-phone: not locked");
        assert_eq!(PcUnlockRefusal::PasswordFirst.wire(), "from-phone: password first");
        assert_eq!(PcUnlockRefusal::NotEnrolled.wire(), "from-phone: not enrolled");
        assert_eq!(PcUnlockRefusal::NotReady.wire(), "from-phone: not ready");
        assert_eq!(PcUnlockRefusal::Busy.wire(), "from-phone: busy");
        assert_eq!(PcUnlockRefusal::TooOften.wire(), "from-phone: too often");
    }

    #[test]
    fn an_older_pcs_or_unknown_from_phone_refusal_stays_denied() {
        // What PCs before 0.1.7 send.
        let old = from_phone_refusal(remote(
            ErrorCode::Denied,
            "unlock needs an enrolled phone and a locked session",
        ));
        assert!(matches!(old, Error::Denied), "{old:?}");
        for msg in ["", "from-phone: something new", "from-phone: busy ", "From-phone: busy", OFF] {
            assert!(matches!(from_phone_refusal(remote(ErrorCode::Denied, msg)), Error::Denied), "{msg:?}");
        }
        // Only with DENIED: the same message under another code means what that code means.
        assert!(matches!(
            from_phone_refusal(remote(ErrorCode::Unsupported, unlock::FROM_PHONE_BUSY)),
            Error::Unsupported
        ));
        assert!(matches!(
            from_phone_refusal(remote(ErrorCode::BadMessage, unlock::FROM_PHONE_OFF)),
            Error::Protocol(_)
        ));
    }

    #[test]
    fn each_platform_refusal_keeps_its_reason() {
        let pairs = [
            (FromPhoneRefusal::NotReady, PcUnlockRefusal::NotReady),
            (FromPhoneRefusal::NotLocked, PcUnlockRefusal::NotLocked),
            (FromPhoneRefusal::PasswordFirst, PcUnlockRefusal::PasswordFirst),
            (FromPhoneRefusal::NotEnrolled, PcUnlockRefusal::NotEnrolled),
            (FromPhoneRefusal::Busy, PcUnlockRefusal::Busy),
            (FromPhoneRefusal::TooOften, PcUnlockRefusal::TooOften),
        ];
        for (platform, phone) in pairs {
            assert_eq!(PcUnlockRefusal::from(platform), phone);
        }
    }

    #[test]
    fn a_forget_that_wasnt_delivered_is_kept_only_when_it_didnt_arrive() {
        assert!(retry_later(&Error::Offline));
        assert!(retry_later(&Error::Timeout));
        assert!(retry_later(&Error::Network("reset".into())));
        assert!(!retry_later(&Error::Denied));
        assert!(!retry_later(&Error::Unsupported));
        assert!(!retry_later(&Error::Protocol("bad".into())));
    }

    #[test]
    fn repeated_failures_lock_it_out_for_a_while() {
        let start = Instant::now();
        let phone = DeviceId([2; 32]);
        let mut requests = Requests::new();
        for i in 0..MAX_FAILURES - 1 {
            requests.failed(start + Duration::from_secs(i as u64));
        }
        assert!(requests.begin(phone, "S-1", start).is_ok(), "not yet");
        let pending = requests.begin(phone, "S-1", start).unwrap();
        requests.failed(start + Duration::from_secs(10));
        let at = start + Duration::from_secs(11);
        assert!(matches!(requests.begin(phone, "S-1", at), Err(Refused::LockedOut { .. })));
        assert!(
            matches!(requests.answer(&pending, phone, at), Err(Refused::LockedOut { .. })),
            "pending requests are dropped too"
        );
        let after = start + Duration::from_secs(10) + LOCKOUT;
        assert!(requests.begin(phone, "S-1", after).is_ok(), "works again after the lockout");
    }

    #[test]
    fn old_failures_and_a_success_dont_count() {
        let start = Instant::now();
        let phone = DeviceId([2; 32]);
        let mut requests = Requests::new();
        for i in 0..MAX_FAILURES - 1 {
            requests.failed(start + Duration::from_secs(i as u64));
        }
        // Long after: the earlier ones fell out of the window.
        requests.failed(start + FAILURE_WINDOW + Duration::from_secs(60));
        assert!(requests.begin(phone, "S-1", start + FAILURE_WINDOW + Duration::from_secs(61)).is_ok());

        let mut requests = Requests::new();
        for i in 0..MAX_FAILURES - 1 {
            requests.failed(start + Duration::from_secs(i as u64));
        }
        requests.succeeded();
        requests.failed(start + Duration::from_secs(10));
        assert!(requests.begin(phone, "S-1", start + Duration::from_secs(11)).is_ok());
    }

    #[test]
    fn only_one_prompt_per_pc_is_allowed_at_a_time() {
        let prompts = std::sync::Mutex::new(HashMap::new());
        let pc_a = DeviceId([1; 32]);
        let pc_b = DeviceId([2; 32]);
        let now = Instant::now();

        let PromptSlot::Ready(guard_a) = try_begin_prompt(&prompts, pc_a, true, now) else {
            panic!("first prompt for pc_a should start");
        };
        assert!(matches!(try_begin_prompt(&prompts, pc_a, true, now), PromptSlot::Busy));
        assert!(matches!(try_begin_prompt(&prompts, pc_a, false, now), PromptSlot::Busy));

        // Another PC is tracked independently.
        let PromptSlot::Ready(guard_b) = try_begin_prompt(&prompts, pc_b, false, now) else {
            panic!("prompt for pc_b should start while pc_a is busy");
        };
        assert!(matches!(try_begin_prompt(&prompts, pc_b, true, now), PromptSlot::Busy));

        // Dropping the guard frees the slot for the next prompt.
        drop(guard_a);
        let PromptSlot::Ready(second_a) = try_begin_prompt(&prompts, pc_a, true, now) else {
            panic!("slot for pc_a should reopen after guard drops");
        };
        drop(second_a);
        drop(guard_b);

        // Lockout is reported before reserving the slot when checked.
        {
            let mut map = lock(&prompts);
            let entry = map.entry(pc_a).or_default();
            for i in 0..MAX_FAILURES {
                entry.failed(now + Duration::from_secs(i as u64));
            }
        }
        assert!(matches!(
            try_begin_prompt(&prompts, pc_a, true, now + Duration::from_secs(MAX_FAILURES as u64)),
            PromptSlot::LockedOut
        ));
    }
}
