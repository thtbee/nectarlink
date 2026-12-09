// SPDX-License-Identifier: MPL-2.0
//! Phone control of Windows UAC consent prompts (`winsta0\Winlogon`).
//!
//! A short-lived helper running as `SYSTEM` on the PC and the enrolled phone
//! run the state machines in this module directly with each other. The PC's
//! desktop app only relays their messages: it can't read the picture, forge a
//! tap, replay one, or choose when one lands.
//!
//! - **Enrollment** ([`EnrollHost`], [`EnrollPhone`]): the phone shows a short
//!   code, the user types it into the PC's elevated setup step, and both sides
//!   run CPace (a password-authenticated key exchange over Ristretto255) with
//!   that code. Only a phone that knew the code is written to the PC's
//!   allowlist, and the phone pins the PC's host key in the same step. The code
//!   never crosses the network, so the relay can't guess it offline.
//! - **Sessions** ([`HostPending`], [`HostSession`], [`PhoneSession`]): a
//!   signed X25519 handshake per consent prompt, then AES-256-GCM records with
//!   strict sequence numbers. The phone shows nothing until the first record
//!   decrypts (so a replayed hello raises no banner), a `Grant` must name a
//!   frame the host sent recently, and every input carries the newest host
//!   record the phone had, so the host drops input the relay held back.

use std::{
    collections::{HashMap, VecDeque},
    fmt,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use curve25519_dalek::{
    ristretto::{CompressedRistretto, RistrettoPoint},
    scalar::Scalar,
    traits::IsIdentity,
};
pub use nectarlink_protocol::messages::{
    SdEnd, SdEnrollDone, SdEnrollEnd, SdEnrollHost, SdEnrollPhone, SdEnrollStart, SdHostHello, SdHostPayload,
    SdInput, SdPacket, SdPhoneHello, SdPhonePayload, secure_desktop as proto,
};
use nectarlink_protocol::{DeviceId, Envelope, messages::types};
use ring::{
    aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey},
    agreement::{self, EphemeralPrivateKey, UnparsedPublicKey, X25519},
    hkdf, hmac,
    rand::{SecureRandom, SystemRandom},
};
use sha2::{Digest, Sha256, Sha512};

use crate::{Error, NodeEvent, Result, node::Shared, session::Session};

/// Capability offered by devices that speak `sd.*`.
pub const INPUT_SECURE_DESKTOP: &str = proto::CAP;

/// Domain separators for enrollment (CPace generator, session key, confirmations, signatures).
const DOMAIN_ENROLL_GENERATOR: &[u8] = b"nectarlink-sd-v1-enroll-generator\0";
const DOMAIN_ENROLL_TRANSCRIPT: &[u8] = b"nectarlink-sd-v1-enroll-transcript\0";
const DOMAIN_ENROLL_KEY: &[u8] = b"nectarlink-sd-v1-enroll-key\0";
const DOMAIN_ENROLL_HOST_CONFIRM: &[u8] = b"nectarlink-sd-v1-enroll-host-confirm\0";
const DOMAIN_ENROLL_PHONE_CONFIRM: &[u8] = b"nectarlink-sd-v1-enroll-phone-confirm\0";
const DOMAIN_ENROLL_HOST_SIG: &[u8] = b"nectarlink-sd-v1-enroll-host-sig\0";
const DOMAIN_ENROLL_PHONE_SIG: &[u8] = b"nectarlink-sd-v1-enroll-phone-sig\0";

/// Records the host remembers for `Grant` and input freshness checks.
const SENT_LOG_LEN: usize = 256;
/// A phone-side session that hasn't decrypted a host record by then is dropped.
const PENDING_TIMEOUT: Duration = Duration::from_secs(10);
/// How often the phone checks a live session for staleness.
const WATCH_INTERVAL: Duration = Duration::from_millis(250);
/// How often the phone tells the helper it's still watching.
const PING_INTERVAL: Duration = Duration::from_secs(1);
/// A phone gives up on an enrollment the PC never finishes.
const ENROLL_TIMEOUT: Duration = Duration::from_secs(120);
/// First wait after a failed enrollment; it doubles each time, up to [`ENROLL_MAX_COOLDOWN`].
const ENROLL_COOLDOWN: Duration = Duration::from_secs(30);
const ENROLL_MAX_COOLDOWN: Duration = Duration::from_secs(3600);

/// A failure in a handshake, an enrollment or a record.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SecureDesktopError {
    #[error("cryptographic operation failed")]
    Crypto,
    #[error("invalid secure-desktop message")]
    InvalidMessage,
    #[error("host key does not match the pinned key")]
    KeyMismatch,
    #[error("phone is not enrolled for this account")]
    UntrustedPhone,
    #[error("invalid signature")]
    InvalidSignature,
    #[error("session ID mismatch")]
    SessionMismatch,
    #[error("replayed or out-of-order sequence number")]
    Replay,
    #[error("record authentication failed")]
    DecryptFailed,
    #[error("control has not been granted for this session")]
    NotGranted,
    #[error("sequence counter exhausted")]
    SequenceExhausted,
    #[error("input or grant arrived too late")]
    Stale,
    #[error("no recent authenticated picture to grant control on")]
    NoFrame,
    #[error("the code didn't match")]
    CodeMismatch,
}

type SdResult<T> = std::result::Result<T, SecureDesktopError>;

fn random<const N: usize>(rng: &SystemRandom) -> SdResult<[u8; N]> {
    let mut out = [0u8; N];
    rng.fill(&mut out).map_err(|_| SecureDesktopError::Crypto)?;
    Ok(out)
}

/// A fresh 32-byte Ed25519 seed for a PC's host key.
pub fn generate_host_seed() -> SdResult<[u8; 32]> {
    random(&SystemRandom::new())
}

/// The PC's long-lived Ed25519 host key. Its seed lives only in
/// SYSTEM-and-Administrators-only storage.
pub struct HostKeyPair {
    secret: iroh::SecretKey,
}

impl fmt::Debug for HostKeyPair {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HostKeyPair").finish_non_exhaustive()
    }
}

impl HostKeyPair {
    /// Restores the key from its 32-byte seed.
    pub fn from_seed(seed: &[u8; 32]) -> Self {
        Self { secret: iroh::SecretKey::from_bytes(seed) }
    }

    /// The raw Ed25519 public key.
    pub fn public_bytes(&self) -> [u8; 32] {
        *self.secret.public().as_bytes()
    }

    fn sign(&self, message: &[u8]) -> [u8; 64] {
        self.secret.sign(message).to_bytes()
    }
}

fn verify_sig(public: &[u8; 32], message: &[u8], sig: &[u8; 64]) -> SdResult<()> {
    let pk = iroh::PublicKey::from_bytes(public).map_err(|_| SecureDesktopError::InvalidSignature)?;
    pk.verify(message, &iroh::Signature::from_bytes(sig)).map_err(|_| SecureDesktopError::InvalidSignature)
}

fn with_domain(domain: &[u8], hash: &[u8; 32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(domain.len() + 32);
    out.extend_from_slice(domain);
    out.extend_from_slice(hash);
    out
}

fn derive_session_keys(
    shared_secret: &[u8],
    transcript_hash: &[u8; 32],
) -> SdResult<(LessSafeKey, LessSafeKey)> {
    // A low-order peer key gives an all-zero secret; refuse it.
    if shared_secret.iter().all(|b| *b == 0) {
        return Err(SecureDesktopError::Crypto);
    }
    let salt = hkdf::Salt::new(hkdf::HKDF_SHA256, transcript_hash);
    let prk = salt.extract(shared_secret);
    let mut h2p_bytes = [0u8; 32];
    let mut p2h_bytes = [0u8; 32];
    prk.expand(&[proto::INFO_H2P], hkdf::HKDF_SHA256)
        .and_then(|okm| okm.fill(&mut h2p_bytes))
        .map_err(|_| SecureDesktopError::Crypto)?;
    prk.expand(&[proto::INFO_P2H], hkdf::HKDF_SHA256)
        .and_then(|okm| okm.fill(&mut p2h_bytes))
        .map_err(|_| SecureDesktopError::Crypto)?;
    let h2p = UnboundKey::new(&AES_256_GCM, &h2p_bytes).map(LessSafeKey::new);
    let p2h = UnboundKey::new(&AES_256_GCM, &p2h_bytes).map(LessSafeKey::new);
    h2p_bytes.fill(0);
    p2h_bytes.fill(0);
    Ok((h2p.map_err(|_| SecureDesktopError::Crypto)?, p2h.map_err(|_| SecureDesktopError::Crypto)?))
}

fn normalize_max_size(max_size: u32) -> u32 {
    if max_size == 0 {
        proto::DEFAULT_FRAME_SIDE
    } else {
        max_size.clamp(proto::MIN_FRAME_SIDE, proto::MAX_FRAME_SIDE)
    }
}

/// One direction of an established session: a key and its sequence counter.
struct Sealer {
    key: LessSafeKey,
    dir: u8,
    next_seq: u64,
}

impl Sealer {
    fn seal(&mut self, session_id: &[u8; 16], mut plain: Vec<u8>) -> SdResult<SdPacket> {
        if self.next_seq == 0 {
            return Err(SecureDesktopError::SequenceExhausted);
        }
        let seq = self.next_seq;
        self.next_seq = self.next_seq.checked_add(1).unwrap_or(0);
        let nonce = Nonce::assume_unique_for_key(proto::record_nonce(self.dir, seq));
        let aad = Aad::from(proto::record_aad(self.dir, session_id, seq));
        self.key.seal_in_place_append_tag(nonce, aad, &mut plain).map_err(|_| SecureDesktopError::Crypto)?;
        Ok(SdPacket { session_id: *session_id, seq, ciphertext: plain })
    }
}

/// The other direction: a key and the last sequence number accepted.
struct Opener {
    key: LessSafeKey,
    dir: u8,
    last_seq: u64,
}

impl Opener {
    fn open(&mut self, session_id: &[u8; 16], packet: &SdPacket) -> SdResult<Vec<u8>> {
        if !packet.is_valid() {
            return Err(SecureDesktopError::InvalidMessage);
        }
        if packet.session_id != *session_id {
            return Err(SecureDesktopError::SessionMismatch);
        }
        if packet.seq <= self.last_seq {
            return Err(SecureDesktopError::Replay);
        }
        let mut buf = packet.ciphertext.clone();
        let nonce = Nonce::assume_unique_for_key(proto::record_nonce(self.dir, packet.seq));
        let aad = Aad::from(proto::record_aad(self.dir, session_id, packet.seq));
        let len = self
            .key
            .open_in_place(nonce, aad, &mut buf)
            .map_err(|_| SecureDesktopError::DecryptFailed)?
            .len();
        // Only an authenticated record moves the counter, so garbage can't
        // poison it, and a record refused before a Grant can't be replayed after.
        self.last_seq = packet.seq;
        buf.truncate(len);
        Ok(buf)
    }
}

/// The helper's half-open handshake, until the enrolled phone's `sd.join` arrives.
pub struct HostPending {
    hello: SdHostHello,
    eph_sk: EphemeralPrivateKey,
}

impl fmt::Debug for HostPending {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HostPending").field("hello", &self.hello).finish_non_exhaustive()
    }
}

impl HostPending {
    /// A fresh session ID, nonce and ephemeral X25519 key, signed by the host key.
    pub fn begin(host_key: &HostKeyPair, width: u32, height: u32) -> SdResult<(Self, SdHostHello)> {
        let rng = SystemRandom::new();
        let eph_sk = EphemeralPrivateKey::generate(&X25519, &rng).map_err(|_| SecureDesktopError::Crypto)?;
        let eph_pk = eph_sk.compute_public_key().map_err(|_| SecureDesktopError::Crypto)?;
        let mut hello = SdHostHello {
            session_id: random(&rng)?,
            width,
            height,
            host_key: host_key.public_bytes(),
            nonce_h: random(&rng)?,
            eph_pk_h: eph_pk.as_ref().try_into().map_err(|_| SecureDesktopError::Crypto)?,
            sig_h: [0u8; 64],
        };
        if !hello.is_valid() {
            return Err(SecureDesktopError::InvalidMessage);
        }
        hello.sig_h = host_key.sign(&hello.host_transcript());
        Ok((Self { hello, eph_sk }, hello))
    }

    pub fn session_id(&self) -> [u8; 16] {
        self.hello.session_id
    }

    /// Checks the phone's `sd.join` against the allowlist and its signature,
    /// and derives the session keys.
    pub fn accept_phone(self, join: &SdPhoneHello, allowed_phones: &[[u8; 32]]) -> SdResult<HostSession> {
        if !join.is_valid() {
            return Err(SecureDesktopError::InvalidMessage);
        }
        if join.session_id != self.hello.session_id {
            return Err(SecureDesktopError::SessionMismatch);
        }
        if !allowed_phones.contains(&join.phone_key) {
            return Err(SecureDesktopError::UntrustedPhone);
        }
        let t_full = proto::full_transcript_hash(
            &self.hello,
            &join.phone_key,
            &join.nonce_p,
            &join.eph_pk_p,
            join.max_size,
        );
        verify_sig(&join.phone_key, &proto::phone_signing_bytes(&t_full), &join.sig_p)?;

        let peer = UnparsedPublicKey::new(&X25519, &join.eph_pk_p);
        let (send_key, recv_key) =
            agreement::agree_ephemeral(self.eph_sk, &peer, |shared| derive_session_keys(shared, &t_full))
                .map_err(|_| SecureDesktopError::Crypto)??;
        Ok(HostSession {
            session_id: self.hello.session_id,
            phone_key: join.phone_key,
            max_size: normalize_max_size(join.max_size),
            sealer: Sealer { key: send_key, dir: proto::DIR_H2P, next_seq: 1 },
            opener: Opener { key: recv_key, dir: proto::DIR_P2H, last_seq: 0 },
            granted: false,
            sent: VecDeque::new(),
        })
    }
}

/// What an authenticated phone record asks the helper to do.
#[derive(Debug, Clone, PartialEq)]
pub enum PhoneAction {
    /// Control is now allowed (the `Grant` named a recent frame).
    Granted,
    /// Inject this; it passed the Grant and freshness checks.
    Input(SdInput),
    /// The phone is still watching.
    Ping,
    /// The user tapped Stop.
    Close,
}

#[derive(Debug, Clone, Copy)]
struct SentRecord {
    seq: u64,
    at: Instant,
    frame: bool,
}

/// The helper's established session.
pub struct HostSession {
    session_id: [u8; 16],
    phone_key: [u8; 32],
    max_size: u32,
    sealer: Sealer,
    opener: Opener,
    granted: bool,
    sent: VecDeque<SentRecord>,
}

impl fmt::Debug for HostSession {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HostSession")
            .field("granted", &self.granted)
            .field("max_size", &self.max_size)
            .field("next_send_seq", &self.sealer.next_seq)
            .field("last_recv_seq", &self.opener.last_seq)
            .finish_non_exhaustive()
    }
}

impl HostSession {
    pub fn session_id(&self) -> [u8; 16] {
        self.session_id
    }

    pub fn phone_key(&self) -> [u8; 32] {
        self.phone_key
    }

    pub fn granted(&self) -> bool {
        self.granted
    }

    /// Longest frame side the phone asked for.
    pub fn max_size(&self) -> u32 {
        self.max_size
    }

    /// Encrypts a host payload. Call [`HostSession::note_sent`] once it's on
    /// its way to the pipe, so the phone can grant on it or acknowledge it.
    pub fn seal(&mut self, payload: &SdHostPayload) -> SdResult<SdPacket> {
        if !payload.is_valid() {
            return Err(SecureDesktopError::InvalidMessage);
        }
        self.sealer.seal(&self.session_id, payload.to_cbor())
    }

    /// Records that `packet` (a `Frame` when `frame`) left at `now`.
    pub fn note_sent(&mut self, packet: &SdPacket, frame: bool, now: Instant) {
        if self.sent.len() >= SENT_LOG_LEN {
            self.sent.pop_front();
        }
        self.sent.push_back(SentRecord { seq: packet.seq, at: now, frame });
    }

    fn sent_record(&self, seq: u64) -> Option<SentRecord> {
        self.sent.iter().rev().find(|r| r.seq == seq).copied()
    }

    /// Decrypts and checks one phone record at time `now`.
    ///
    /// - `Grant` must name a `Frame` this session sent within
    ///   [`proto::GRANT_MAX_AGE_MS`], or it grants nothing ([`SecureDesktopError::NoFrame`]).
    /// - `Input` is refused before a Grant ([`SecureDesktopError::NotGranted`]) and
    ///   when the host record it acknowledges is older than
    ///   [`proto::INPUT_MAX_AGE_MS`] ([`SecureDesktopError::Stale`]): the relay held it back.
    /// - `Close` withdraws the Grant.
    pub fn open(&mut self, packet: &SdPacket, now: Instant) -> SdResult<PhoneAction> {
        let plain = self.opener.open(&self.session_id, packet)?;
        let payload = SdPhonePayload::from_cbor(&plain).map_err(|_| SecureDesktopError::InvalidMessage)?;
        if !payload.is_valid() {
            return Err(SecureDesktopError::InvalidMessage);
        }
        match payload {
            SdPhonePayload::Grant { frame_seq } => {
                let recent = self.sent_record(frame_seq).is_some_and(|r| {
                    r.frame
                        && now.saturating_duration_since(r.at)
                            <= Duration::from_millis(proto::GRANT_MAX_AGE_MS)
                });
                if !recent {
                    return Err(SecureDesktopError::NoFrame);
                }
                self.granted = true;
                Ok(PhoneAction::Granted)
            }
            SdPhonePayload::Input { input, ack } => {
                if !self.granted {
                    return Err(SecureDesktopError::NotGranted);
                }
                let fresh = self.sent_record(ack).is_some_and(|r| {
                    now.saturating_duration_since(r.at) <= Duration::from_millis(proto::INPUT_MAX_AGE_MS)
                });
                if !fresh {
                    return Err(SecureDesktopError::Stale);
                }
                Ok(PhoneAction::Input(input))
            }
            SdPhonePayload::Ping { .. } => Ok(PhoneAction::Ping),
            SdPhonePayload::Close => {
                self.granted = false;
                Ok(PhoneAction::Close)
            }
        }
    }
}

/// The phone's session with one PC's helper.
pub struct PhoneSession {
    session_id: [u8; 16],
    width: u32,
    height: u32,
    sealer: Sealer,
    opener: Opener,
    last_frame_seq: Option<u64>,
    last_host_at: Option<Instant>,
    armed: bool,
}

impl fmt::Debug for PhoneSession {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PhoneSession")
            .field("width", &self.width)
            .field("height", &self.height)
            .field("armed", &self.armed)
            .field("confirmed", &self.confirmed())
            .finish_non_exhaustive()
    }
}

impl PhoneSession {
    /// Checks `sd.hello` against the host key pinned at enrollment, agrees
    /// keys, and signs `sd.join` with the phone's identity key. The session
    /// isn't [confirmed](PhoneSession::confirmed) until a host record decrypts.
    pub fn accept_host(
        phone_secret: &iroh::SecretKey,
        pinned_host_key: &[u8; 32],
        hello: &SdHostHello,
        max_size: u32,
    ) -> SdResult<(Self, SdPhoneHello)> {
        if !hello.is_valid() {
            return Err(SecureDesktopError::InvalidMessage);
        }
        if hello.host_key != *pinned_host_key {
            return Err(SecureDesktopError::KeyMismatch);
        }
        verify_sig(&hello.host_key, &hello.host_transcript(), &hello.sig_h)?;

        let max_size = normalize_max_size(max_size);
        let rng = SystemRandom::new();
        let nonce_p = random(&rng)?;
        let eph_sk = EphemeralPrivateKey::generate(&X25519, &rng).map_err(|_| SecureDesktopError::Crypto)?;
        let eph_pk = eph_sk.compute_public_key().map_err(|_| SecureDesktopError::Crypto)?;
        let eph_pk_p: [u8; 32] = eph_pk.as_ref().try_into().map_err(|_| SecureDesktopError::Crypto)?;
        let phone_key = *phone_secret.public().as_bytes();
        let t_full = proto::full_transcript_hash(hello, &phone_key, &nonce_p, &eph_pk_p, max_size);
        let sig_p = phone_secret.sign(&proto::phone_signing_bytes(&t_full)).to_bytes();

        let peer = UnparsedPublicKey::new(&X25519, &hello.eph_pk_h);
        let (recv_key, send_key) =
            agreement::agree_ephemeral(eph_sk, &peer, |shared| derive_session_keys(shared, &t_full))
                .map_err(|_| SecureDesktopError::Crypto)??;
        let join =
            SdPhoneHello { session_id: hello.session_id, phone_key, nonce_p, eph_pk_p, max_size, sig_p };
        let session = PhoneSession {
            session_id: hello.session_id,
            width: hello.width,
            height: hello.height,
            sealer: Sealer { key: send_key, dir: proto::DIR_P2H, next_seq: 1 },
            opener: Opener { key: recv_key, dir: proto::DIR_H2P, last_seq: 0 },
            last_frame_seq: None,
            last_host_at: None,
            armed: false,
        };
        Ok((session, join))
    }

    pub fn session_id(&self) -> [u8; 16] {
        self.session_id
    }

    pub fn dimensions(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    pub fn armed(&self) -> bool {
        self.armed
    }

    /// Whether a record from the helper has decrypted: only then is the
    /// session known to be live and not a replayed hello.
    pub fn confirmed(&self) -> bool {
        self.opener.last_seq >= 1
    }

    /// Whether the helper has gone quiet for longer than [`proto::PHONE_STALE_MS`].
    pub fn is_stale(&self, now: Instant) -> bool {
        self.last_host_at
            .is_none_or(|at| now.saturating_duration_since(at) > Duration::from_millis(proto::PHONE_STALE_MS))
    }

    /// Withdraws control on the phone side, e.g. when the picture went stale.
    pub fn disarm(&mut self) {
        self.armed = false;
    }

    fn seal_payload(&mut self, payload: &SdPhonePayload) -> SdResult<SdPacket> {
        if !payload.is_valid() {
            return Err(SecureDesktopError::InvalidMessage);
        }
        self.sealer.seal(&self.session_id, payload.to_cbor())
    }

    /// The user tapped Allow control: a `Grant` naming the newest frame, only
    /// while that picture is live.
    pub fn arm(&mut self, now: Instant) -> SdResult<SdPacket> {
        let Some(frame_seq) = self.last_frame_seq else {
            return Err(SecureDesktopError::NoFrame);
        };
        if self.is_stale(now) {
            return Err(SecureDesktopError::Stale);
        }
        let packet = self.seal_payload(&SdPhonePayload::Grant { frame_seq })?;
        self.armed = true;
        Ok(packet)
    }

    /// One input action, refused unless armed and live.
    pub fn seal_input(&mut self, input: SdInput, now: Instant) -> SdResult<SdPacket> {
        if !self.armed {
            return Err(SecureDesktopError::NotGranted);
        }
        if self.is_stale(now) {
            return Err(SecureDesktopError::Stale);
        }
        let ack = self.opener.last_seq;
        self.seal_payload(&SdPhonePayload::Input { input, ack })
    }

    /// A keep-alive acknowledging the newest host record.
    pub fn seal_ping(&mut self) -> SdResult<SdPacket> {
        let ack = self.opener.last_seq;
        self.seal_payload(&SdPhonePayload::Ping { ack })
    }

    /// The user tapped Stop.
    pub fn seal_close(&mut self) -> SdResult<SdPacket> {
        self.armed = false;
        self.seal_payload(&SdPhonePayload::Close)
    }

    /// Decrypts one host record at `now`, confirming the session.
    pub fn open(&mut self, packet: &SdPacket, now: Instant) -> SdResult<SdHostPayload> {
        let plain = self.opener.open(&self.session_id, packet)?;
        let payload = SdHostPayload::from_cbor(&plain).map_err(|_| SecureDesktopError::InvalidMessage)?;
        if !payload.is_valid() {
            return Err(SecureDesktopError::InvalidMessage);
        }
        self.last_host_at = Some(now);
        if matches!(payload, SdHostPayload::Frame { .. }) {
            self.last_frame_seq = Some(packet.seq);
        }
        Ok(payload)
    }
}

// ---- Enrollment (CPace with the code the phone shows) ----

/// A uniformly random code of [`proto::ENROLL_CODE_DIGITS`] digits.
fn random_code(rng: &SystemRandom) -> SdResult<String> {
    // Largest multiple of 10^6 that fits a u32, so every code is equally likely.
    const LIMIT: u32 = 4_294_000_000;
    loop {
        let n = u32::from_be_bytes(random::<4>(rng)?);
        if n < LIMIT {
            return Ok(format!("{:06}", n % 1_000_000));
        }
    }
}

/// The digits of what the user typed, or `None` if it can't be a code.
pub fn normalize_code(typed: &str) -> Option<String> {
    let digits: String = typed.chars().filter(|c| !c.is_whitespace() && *c != '-').collect();
    (digits.len() == proto::ENROLL_CODE_DIGITS && digits.bytes().all(|b| b.is_ascii_digit()))
        .then_some(digits)
}

/// CPace generator: the code and both identities hashed onto Ristretto255.
fn generator(code: &str, session: &[u8; 16], host_key: &[u8; 32], phone_key: &[u8; 32]) -> RistrettoPoint {
    let mut h = Sha512::new();
    h.update(DOMAIN_ENROLL_GENERATOR);
    h.update([proto::VERSION]);
    h.update([code.len() as u8]);
    h.update(code.as_bytes());
    h.update(session);
    h.update(host_key);
    h.update(phone_key);
    let wide: [u8; 64] = h.finalize().into();
    RistrettoPoint::from_uniform_bytes(&wide)
}

fn random_scalar(rng: &SystemRandom) -> SdResult<Scalar> {
    loop {
        let wide = random::<64>(rng)?;
        let s = Scalar::from_bytes_mod_order_wide(&wide);
        if s != Scalar::ZERO {
            return Ok(s);
        }
    }
}

fn shared_point(secret: &Scalar, share: &[u8; 32]) -> SdResult<RistrettoPoint> {
    let point = CompressedRistretto(*share).decompress().ok_or(SecureDesktopError::InvalidMessage)?;
    if point.is_identity() {
        return Err(SecureDesktopError::InvalidMessage);
    }
    let k = secret * point;
    if k.is_identity() {
        return Err(SecureDesktopError::InvalidMessage);
    }
    Ok(k)
}

struct EnrollKeys {
    transcript: [u8; 32],
    isk: hmac::Key,
}

fn enroll_keys(
    session: &[u8; 16],
    host_key: &[u8; 32],
    phone_key: &[u8; 32],
    phone_share: &[u8; 32],
    host_share: &[u8; 32],
    k: &RistrettoPoint,
) -> EnrollKeys {
    let mut t = Sha256::new();
    t.update(DOMAIN_ENROLL_TRANSCRIPT);
    t.update([proto::VERSION]);
    t.update(session);
    t.update(host_key);
    t.update(phone_key);
    t.update(phone_share);
    t.update(host_share);
    let transcript: [u8; 32] = t.finalize().into();
    let mut i = Sha256::new();
    i.update(DOMAIN_ENROLL_KEY);
    i.update(transcript);
    i.update(k.compress().as_bytes());
    let mut isk_bytes: [u8; 32] = i.finalize().into();
    let isk = hmac::Key::new(hmac::HMAC_SHA256, &isk_bytes);
    isk_bytes.fill(0);
    EnrollKeys { transcript, isk }
}

fn confirm_tag(key: &hmac::Key, domain: &[u8], transcript: &[u8; 32]) -> [u8; 32] {
    let tag = hmac::sign(key, &with_domain(domain, transcript));
    let mut out = [0u8; 32];
    out.copy_from_slice(tag.as_ref());
    out
}

fn check_tag(key: &hmac::Key, domain: &[u8], transcript: &[u8; 32], tag: &[u8; 32]) -> SdResult<()> {
    hmac::verify(key, &with_domain(domain, transcript), tag).map_err(|_| SecureDesktopError::CodeMismatch)
}

/// The PC's elevated setup step, before the phone's share arrives.
pub struct EnrollHost {
    session: [u8; 16],
    host_key: [u8; 32],
}

impl fmt::Debug for EnrollHost {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EnrollHost").finish_non_exhaustive()
    }
}

impl EnrollHost {
    /// Starts an enrollment with a fresh session ID; `sd.enroll.start` goes to the phone.
    pub fn begin(host_key: &HostKeyPair) -> SdResult<(Self, SdEnrollStart)> {
        let session = random(&SystemRandom::new())?;
        let host_key = host_key.public_bytes();
        Ok((Self { session, host_key }, SdEnrollStart { session, host_key }))
    }

    pub fn session(&self) -> [u8; 16] {
        self.session
    }

    /// Runs the PC's half with the code the user typed. The result is
    /// `sd.enroll.host` for the phone, and what checks the phone's answer.
    /// A wrong code shows up only when the phone checks the confirmation.
    pub fn respond(
        &self,
        host_keypair: &HostKeyPair,
        phone: &SdEnrollPhone,
        typed_code: &str,
    ) -> SdResult<(EnrollAwaitDone, SdEnrollHost)> {
        if phone.session != self.session {
            return Err(SecureDesktopError::SessionMismatch);
        }
        if host_keypair.public_bytes() != self.host_key {
            return Err(SecureDesktopError::KeyMismatch);
        }
        let code = normalize_code(typed_code).ok_or(SecureDesktopError::InvalidMessage)?;
        iroh::PublicKey::from_bytes(&phone.phone_key).map_err(|_| SecureDesktopError::InvalidMessage)?;
        let rng = SystemRandom::new();
        let g = generator(&code, &self.session, &self.host_key, &phone.phone_key);
        let y = random_scalar(&rng)?;
        let host_share = (y * g).compress().to_bytes();
        let k = shared_point(&y, &phone.share)?;
        let keys =
            enroll_keys(&self.session, &self.host_key, &phone.phone_key, &phone.share, &host_share, &k);
        let reply = SdEnrollHost {
            session: self.session,
            share: host_share,
            confirm: confirm_tag(&keys.isk, DOMAIN_ENROLL_HOST_CONFIRM, &keys.transcript),
            sig: host_keypair.sign(&with_domain(DOMAIN_ENROLL_HOST_SIG, &keys.transcript)),
        };
        Ok((EnrollAwaitDone { session: self.session, phone_key: phone.phone_key, keys }, reply))
    }
}

/// The PC's setup step, waiting for the phone's `sd.enroll.done`.
pub struct EnrollAwaitDone {
    session: [u8; 16],
    phone_key: [u8; 32],
    keys: EnrollKeys,
}

impl fmt::Debug for EnrollAwaitDone {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EnrollAwaitDone").finish_non_exhaustive()
    }
}

impl EnrollAwaitDone {
    /// Checks the phone's confirmation and signature. On success, returns the
    /// phone's identity key: the one key the setup step may add to the allowlist.
    pub fn verify(self, done: &SdEnrollDone) -> SdResult<[u8; 32]> {
        if done.session != self.session {
            return Err(SecureDesktopError::SessionMismatch);
        }
        check_tag(&self.keys.isk, DOMAIN_ENROLL_PHONE_CONFIRM, &self.keys.transcript, &done.confirm)?;
        verify_sig(&self.phone_key, &with_domain(DOMAIN_ENROLL_PHONE_SIG, &self.keys.transcript), &done.sig)?;
        Ok(self.phone_key)
    }
}

/// The phone's half of an enrollment, while it shows the code.
pub struct EnrollPhone {
    session: [u8; 16],
    host_key: [u8; 32],
    phone_key: [u8; 32],
    share: [u8; 32],
    secret: Scalar,
    code: String,
}

impl fmt::Debug for EnrollPhone {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EnrollPhone").finish_non_exhaustive()
    }
}

impl EnrollPhone {
    /// Answers `sd.enroll.start` with a fresh code (for the user to type on the
    /// PC) and the phone's share (`sd.enroll.phone`).
    pub fn start(phone_secret: &iroh::SecretKey, start: &SdEnrollStart) -> SdResult<(Self, SdEnrollPhone)> {
        iroh::PublicKey::from_bytes(&start.host_key).map_err(|_| SecureDesktopError::InvalidMessage)?;
        let rng = SystemRandom::new();
        let code = random_code(&rng)?;
        let phone_key = *phone_secret.public().as_bytes();
        let g = generator(&code, &start.session, &start.host_key, &phone_key);
        let secret = random_scalar(&rng)?;
        let share = (secret * g).compress().to_bytes();
        let msg = SdEnrollPhone { session: start.session, phone_key, share };
        Ok((Self { session: start.session, host_key: start.host_key, phone_key, share, secret, code }, msg))
    }

    /// The code to show.
    pub fn code(&self) -> &str {
        &self.code
    }

    pub fn session(&self) -> [u8; 16] {
        self.session
    }

    /// Checks the PC's confirmation (only a holder of the code can make it) and
    /// its host-key signature. On success, returns the host key to pin and the
    /// phone's `sd.enroll.done`.
    pub fn finish(
        self,
        phone_secret: &iroh::SecretKey,
        host: &SdEnrollHost,
    ) -> SdResult<([u8; 32], SdEnrollDone)> {
        if host.session != self.session {
            return Err(SecureDesktopError::SessionMismatch);
        }
        let k = shared_point(&self.secret, &host.share)?;
        let keys = enroll_keys(&self.session, &self.host_key, &self.phone_key, &self.share, &host.share, &k);
        check_tag(&keys.isk, DOMAIN_ENROLL_HOST_CONFIRM, &keys.transcript, &host.confirm)?;
        verify_sig(&self.host_key, &with_domain(DOMAIN_ENROLL_HOST_SIG, &keys.transcript), &host.sig)?;
        let done = SdEnrollDone {
            session: self.session,
            confirm: confirm_tag(&keys.isk, DOMAIN_ENROLL_PHONE_CONFIRM, &keys.transcript),
            sig: phone_secret.sign(&with_domain(DOMAIN_ENROLL_PHONE_SIG, &keys.transcript)).to_bytes(),
        };
        Ok((self.host_key, done))
    }
}

impl Drop for EnrollPhone {
    fn drop(&mut self) {
        // The code is spent: don't leave it in memory.
        let mut bytes = std::mem::take(&mut self.code).into_bytes();
        bytes.fill(0);
    }
}

// ---- Phone-side runtime ----

/// Per-node state for the phone side.
#[derive(Debug, Default)]
pub(crate) struct State {
    inner: Mutex<Inner>,
}

#[derive(Debug)]
struct Pending {
    session: PhoneSession,
}

#[derive(Debug)]
struct Enrolling {
    enroll: EnrollPhone,
    started: Instant,
}

#[derive(Debug, Default)]
struct Cooldown {
    failures: u32,
    until: Option<Instant>,
}

#[derive(Debug, Default)]
struct Inner {
    /// Handshakes whose first host record hasn't arrived yet: no banner for these.
    pending: HashMap<DeviceId, Pending>,
    /// Live, confirmed sessions.
    sessions: HashMap<DeviceId, PhoneSession>,
    enrolls: HashMap<DeviceId, Enrolling>,
    cooldowns: HashMap<DeviceId, Cooldown>,
}

fn lock(state: &State) -> std::sync::MutexGuard<'_, Inner> {
    state.inner.lock().unwrap_or_else(|e| e.into_inner())
}

impl State {
    pub(crate) fn on_peer_disconnected(&self, shared: &Shared, peer: &DeviceId) {
        let (ended, enrolling) = {
            let mut inner = lock(self);
            inner.pending.remove(peer);
            (inner.sessions.remove(peer), inner.enrolls.remove(peer))
        };
        if let Some(session) = ended {
            shared.emit(NodeEvent::SecureDesktopEnded {
                device: *peer,
                session_id: session.session_id(),
                reason: proto::REASON_DISCONNECTED.to_owned(),
            });
        }
        if enrolling.is_some() {
            shared.emit(NodeEvent::SecureDesktopEnrollEnded {
                device: *peer,
                enrolled: false,
                reason: proto::REASON_DISCONNECTED.to_owned(),
            });
        }
        if !shared.is_mobile() {
            shared.platform.secure_desktop_peer_gone(peer);
        }
    }

    pub(crate) fn on_peer_forgotten(&self, shared: &Shared, peer: &DeviceId) {
        lock(self).cooldowns.remove(peer);
        self.on_peer_disconnected(shared, peer);
    }
}

/// Handles `sd.*` messages on both phones and PCs.
pub(crate) async fn handle(shared: &Arc<Shared>, session: &Arc<Session>, env: &Envelope) -> Result<bool> {
    let peer = session.peer;
    if shared.is_mobile() {
        handle_on_phone(shared, session, peer, env).await
    } else {
        Ok(handle_on_desktop(shared, peer, env))
    }
}

async fn send_end(session: &Arc<Session>, session_id: [u8; 16], reason: &str) {
    let end = SdEnd { session_id, reason: reason.into() };
    if let Ok(reply) = Envelope::new(types::SD_END, &end) {
        let _ = session.send(reply).await;
    }
}

async fn send_enroll_end(session: &Arc<Session>, id: [u8; 16], reason: &str) {
    let end = SdEnrollEnd { session: id, reason: reason.into() };
    if let Ok(reply) = Envelope::new(types::SD_ENROLL_END, &end) {
        let _ = session.send(reply).await;
    }
}

async fn handle_on_phone(
    shared: &Arc<Shared>,
    session: &Arc<Session>,
    peer: DeviceId,
    env: &Envelope,
) -> Result<bool> {
    match env.t.as_str() {
        types::SD_HELLO => {
            let Ok(hello) = env.body::<SdHostHello>() else { return Ok(true) };
            if !hello.is_valid() {
                return Ok(true);
            }
            // Only a PC this phone enrolled with, through the code, has a pinned key.
            let Some(pinned) = shared.store.peer_secure_desktop_host_key(&peer)? else {
                send_end(session, hello.session_id, proto::REASON_NOT_ALLOWED).await;
                return Ok(true);
            };
            let (phone_session, join) = match PhoneSession::accept_host(
                shared.secret(),
                &pinned,
                &hello,
                proto::DEFAULT_FRAME_SIDE,
            ) {
                Ok(pair) => pair,
                Err(e) => {
                    tracing::warn!(peer = %peer.short(), error = %e, "refusing sd.hello");
                    let reason = match e {
                        SecureDesktopError::KeyMismatch | SecureDesktopError::InvalidSignature => {
                            proto::REASON_KEY_MISMATCH
                        }
                        _ => proto::REASON_NOT_ALLOWED,
                    };
                    send_end(session, hello.session_id, reason).await;
                    return Ok(true);
                }
            };
            // Held aside until a record from the helper decrypts: a replayed
            // hello never gets that far, so it raises no banner and doesn't
            // end a live session.
            lock(&shared.secure_desktop).pending.insert(peer, Pending { session: phone_session });
            if let Ok(reply) = Envelope::new(types::SD_JOIN, &join) {
                let _ = session.send(reply).await;
            }
            let shared = Arc::clone(shared);
            let session_id = hello.session_id;
            tokio::spawn(async move {
                tokio::time::sleep(PENDING_TIMEOUT).await;
                let mut inner = lock(&shared.secure_desktop);
                if inner.pending.get(&peer).is_some_and(|p| p.session.session_id() == session_id) {
                    inner.pending.remove(&peer);
                }
            });
            Ok(true)
        }
        types::SD_PACKET => {
            let Ok(pkt) = env.body::<SdPacket>() else { return Ok(true) };
            on_phone_packet(shared, peer, &pkt);
            Ok(true)
        }
        types::SD_END => {
            let Ok(end) = env.body::<SdEnd>() else { return Ok(true) };
            if !end.is_valid() {
                return Ok(true);
            }
            let removed = {
                let mut inner = lock(&shared.secure_desktop);
                if inner.pending.get(&peer).is_some_and(|p| p.session.session_id() == end.session_id) {
                    inner.pending.remove(&peer);
                }
                if inner.sessions.get(&peer).is_some_and(|s| s.session_id() == end.session_id) {
                    inner.sessions.remove(&peer)
                } else {
                    None
                }
            };
            if removed.is_some() {
                shared.emit(NodeEvent::SecureDesktopEnded {
                    device: peer,
                    session_id: end.session_id,
                    reason: end.reason,
                });
            }
            Ok(true)
        }
        types::SD_ENROLL_START => {
            let Ok(start) = env.body::<SdEnrollStart>() else { return Ok(true) };
            on_enroll_start(shared, session, peer, &start).await;
            Ok(true)
        }
        types::SD_ENROLL_HOST => {
            let Ok(host) = env.body::<SdEnrollHost>() else { return Ok(true) };
            on_enroll_host(shared, session, peer, &host).await?;
            Ok(true)
        }
        types::SD_ENROLL_END => {
            let Ok(end) = env.body::<SdEnrollEnd>() else { return Ok(true) };
            if !end.is_valid() {
                return Ok(true);
            }
            let removed = {
                let mut inner = lock(&shared.secure_desktop);
                if inner.enrolls.get(&peer).is_some_and(|e| e.enroll.session() == end.session) {
                    inner.enrolls.remove(&peer)
                } else {
                    None
                }
            };
            if removed.is_some() {
                shared.emit(NodeEvent::SecureDesktopEnrollEnded {
                    device: peer,
                    enrolled: false,
                    reason: end.reason,
                });
            }
            Ok(true)
        }
        _ => Ok(false),
    }
}

fn on_phone_packet(shared: &Arc<Shared>, peer: DeviceId, pkt: &SdPacket) {
    let now = Instant::now();
    let mut confirmed_now = None;
    let (payload, ended_previous) = {
        let mut inner = lock(&shared.secure_desktop);
        // A pending handshake becomes live with its first good record.
        if inner.pending.get(&peer).is_some_and(|p| p.session.session_id() == pkt.session_id) {
            let Some(mut pending) = inner.pending.remove(&peer) else { return };
            match pending.session.open(pkt, now) {
                Ok(payload) => {
                    let (w, h) = pending.session.dimensions();
                    confirmed_now = Some((pending.session.session_id(), w, h));
                    let previous = inner.sessions.insert(peer, pending.session);
                    (payload, previous.map(|p| p.session_id()))
                }
                Err(e) => {
                    tracing::debug!(peer = %peer.short(), error = %e, "dropping sd.packet for a pending session");
                    inner.pending.insert(peer, pending);
                    return;
                }
            }
        } else {
            let Some(active) = inner.sessions.get_mut(&peer) else { return };
            match active.open(pkt, now) {
                Ok(payload) => (payload, None),
                Err(e) => {
                    tracing::debug!(peer = %peer.short(), error = %e, "dropping sd.packet");
                    return;
                }
            }
        }
    };
    if let Some(previous) = ended_previous {
        shared.emit(NodeEvent::SecureDesktopEnded {
            device: peer,
            session_id: previous,
            reason: proto::REASON_DESKTOP_CLOSED.into(),
        });
    }
    if let Some((session_id, width, height)) = confirmed_now {
        shared.emit(NodeEvent::SecureDesktopActive { device: peer, session_id, width, height });
        spawn_watch(Arc::clone(shared), peer, session_id);
    }
    match payload {
        SdHostPayload::Frame { width, height, jpeg } => {
            shared.emit(NodeEvent::SecureDesktopFrame {
                device: peer,
                session_id: pkt.session_id,
                width,
                height,
                jpeg,
            });
        }
        SdHostPayload::Tick => {}
        SdHostPayload::Closed { reason } => {
            let removed = {
                let mut inner = lock(&shared.secure_desktop);
                if inner.sessions.get(&peer).is_some_and(|s| s.session_id() == pkt.session_id) {
                    inner.sessions.remove(&peer)
                } else {
                    None
                }
            };
            if removed.is_some() {
                shared.emit(NodeEvent::SecureDesktopEnded {
                    device: peer,
                    session_id: pkt.session_id,
                    reason,
                });
            }
        }
    }
}

/// Watches a live session: when the helper goes quiet the phone disarms and
/// says so, and while it's live the phone pings so the helper keeps going.
fn spawn_watch(shared: Arc<Shared>, peer: DeviceId, session_id: [u8; 16]) {
    tokio::spawn(async move {
        let mut live = true;
        let mut last_ping = Instant::now();
        loop {
            tokio::time::sleep(WATCH_INTERVAL).await;
            let now = Instant::now();
            let (stale, ping) = {
                let mut inner = lock(&shared.secure_desktop);
                let Some(active) = inner.sessions.get_mut(&peer).filter(|s| s.session_id() == session_id)
                else {
                    return;
                };
                let stale = active.is_stale(now);
                if stale {
                    active.disarm();
                }
                let ping = (!stale && now.duration_since(last_ping) >= PING_INTERVAL)
                    .then(|| active.seal_ping().ok())
                    .flatten();
                (stale, ping)
            };
            if stale == live {
                live = !stale;
                shared.emit(NodeEvent::SecureDesktopLive { device: peer, session_id, live });
            }
            if let Some(pkt) = ping {
                last_ping = now;
                if let (Some(session), Ok(env)) =
                    (shared.session(&peer), Envelope::new(types::SD_PACKET, &pkt))
                {
                    let _ = session.send(env).await;
                }
            }
        }
    });
}

async fn on_enroll_start(
    shared: &Arc<Shared>,
    session: &Arc<Session>,
    peer: DeviceId,
    start: &SdEnrollStart,
) {
    let now = Instant::now();
    let refused = {
        let inner = lock(&shared.secure_desktop);
        let busy = inner.enrolls.get(&peer).is_some_and(|e| now.duration_since(e.started) < ENROLL_TIMEOUT);
        let cooling = inner.cooldowns.get(&peer).and_then(|c| c.until).is_some_and(|until| now < until);
        busy || cooling
    };
    if refused {
        send_enroll_end(session, start.session, proto::REASON_BUSY).await;
        return;
    }
    let (enroll, reply) = match EnrollPhone::start(shared.secret(), start) {
        Ok(pair) => pair,
        Err(_) => {
            send_enroll_end(session, start.session, proto::REASON_NOT_ALLOWED).await;
            return;
        }
    };
    let code = enroll.code().to_owned();
    lock(&shared.secure_desktop).enrolls.insert(peer, Enrolling { enroll, started: now });
    if let Ok(env) = Envelope::new(types::SD_ENROLL_PHONE, &reply) {
        let _ = session.send(env).await;
    }
    shared.emit(NodeEvent::SecureDesktopEnrollCode { device: peer, code });
    let shared = Arc::clone(shared);
    let id = start.session;
    tokio::spawn(async move {
        tokio::time::sleep(ENROLL_TIMEOUT).await;
        let removed = {
            let mut inner = lock(&shared.secure_desktop);
            if inner.enrolls.get(&peer).is_some_and(|e| e.enroll.session() == id) {
                inner.enrolls.remove(&peer)
            } else {
                None
            }
        };
        if removed.is_some() {
            if let Some(session) = shared.session(&peer) {
                send_enroll_end(&session, id, proto::REASON_TIMEOUT).await;
            }
            shared.emit(NodeEvent::SecureDesktopEnrollEnded {
                device: peer,
                enrolled: false,
                reason: proto::REASON_TIMEOUT.into(),
            });
        }
    });
}

fn note_enroll_failure(inner: &mut Inner, peer: DeviceId, now: Instant) {
    let cooldown = inner.cooldowns.entry(peer).or_default();
    cooldown.failures = cooldown.failures.saturating_add(1);
    let wait = ENROLL_COOLDOWN.saturating_mul(1u32 << cooldown.failures.saturating_sub(1).min(7));
    cooldown.until = Some(now + wait.min(ENROLL_MAX_COOLDOWN));
}

async fn on_enroll_host(
    shared: &Arc<Shared>,
    session: &Arc<Session>,
    peer: DeviceId,
    host: &SdEnrollHost,
) -> Result<()> {
    let enrolling = {
        let mut inner = lock(&shared.secure_desktop);
        if inner.enrolls.get(&peer).is_some_and(|e| e.enroll.session() == host.session) {
            inner.enrolls.remove(&peer)
        } else {
            None
        }
    };
    // One answer per code: whatever happens next, this code is spent.
    let Some(enrolling) = enrolling else { return Ok(()) };
    match enrolling.enroll.finish(shared.secret(), host) {
        Ok((host_key, done)) => {
            shared.store.set_peer_secure_desktop_host_key(&peer, &host_key)?;
            lock(&shared.secure_desktop).cooldowns.remove(&peer);
            if let Ok(env) = Envelope::new(types::SD_ENROLL_DONE, &done) {
                let _ = session.send(env).await;
            }
            shared.emit(NodeEvent::SecureDesktopEnrollEnded {
                device: peer,
                enrolled: true,
                reason: String::new(),
            });
        }
        Err(e) => {
            tracing::warn!(peer = %peer.short(), error = %e, "secure-desktop enrollment failed");
            note_enroll_failure(&mut lock(&shared.secure_desktop), peer, Instant::now());
            send_enroll_end(session, host.session, proto::REASON_CODE_MISMATCH).await;
            shared.emit(NodeEvent::SecureDesktopEnrollEnded {
                device: peer,
                enrolled: false,
                reason: proto::REASON_CODE_MISMATCH.into(),
            });
        }
    }
    Ok(())
}

/// Phone-to-PC `sd.*` types the PC's desktop app relays to its helper or setup step.
const FROM_PHONE: &[&str] = &[
    types::SD_JOIN,
    types::SD_PACKET,
    types::SD_END,
    types::SD_ENROLL_PHONE,
    types::SD_ENROLL_DONE,
    types::SD_ENROLL_END,
];

/// PC-to-phone `sd.*` types the PC's desktop app may relay.
const TO_PHONE: &[&str] = &[
    types::SD_HELLO,
    types::SD_PACKET,
    types::SD_END,
    types::SD_ENROLL_START,
    types::SD_ENROLL_HOST,
    types::SD_ENROLL_END,
];

fn handle_on_desktop(shared: &Arc<Shared>, peer: DeviceId, env: &Envelope) -> bool {
    if !FROM_PHONE.contains(&env.t.as_str()) {
        return false;
    }
    // Only for a phone with remote control on. The helper and the setup step
    // check everything that matters themselves; this just keeps noise out.
    if shared.toggle_on(&peer, crate::remote::TOGGLE) {
        shared.platform.secure_desktop_message(&peer, env.clone());
    }
    true
}

/// PC side: relays one `sd.*` envelope from the helper or setup step to `peer`.
pub(crate) async fn relay_to_phone(shared: &Arc<Shared>, peer: DeviceId, env: Envelope) -> Result<()> {
    if !TO_PHONE.contains(&env.t.as_str()) {
        return Err(Error::Protocol(format!("not a PC-to-phone secure-desktop message: {}", env.t)));
    }
    let session = shared.session(&peer).ok_or(Error::Offline)?;
    session.send(env).await
}

fn matching_session<'a>(
    inner: &'a mut Inner,
    pc: &DeviceId,
    session_id: &[u8; 16],
) -> Result<&'a mut PhoneSession> {
    inner.sessions.get_mut(pc).filter(|s| s.session_id() == *session_id).ok_or(Error::NotFound)
}

/// Phone side: the user tapped Allow control.
pub(crate) async fn arm(shared: &Arc<Shared>, pc: DeviceId, session_id: [u8; 16]) -> Result<()> {
    let pkt = {
        let mut inner = lock(&shared.secure_desktop);
        matching_session(&mut inner, &pc, &session_id)?.arm(Instant::now()).map_err(|e| match e {
            SecureDesktopError::NoFrame | SecureDesktopError::Stale => Error::Denied,
            other => Error::Protocol(other.to_string()),
        })?
    };
    let session = shared.session(&pc).ok_or(Error::Offline)?;
    session.send(Envelope::new(types::SD_PACKET, &pkt)?).await
}

/// Phone side: one input action on an armed session.
pub(crate) async fn send_input(
    shared: &Arc<Shared>,
    pc: DeviceId,
    session_id: [u8; 16],
    input: SdInput,
) -> Result<()> {
    if !input.is_valid() {
        return Err(Error::Protocol("input not allowed on a consent prompt".into()));
    }
    let pkt = {
        let mut inner = lock(&shared.secure_desktop);
        matching_session(&mut inner, &pc, &session_id)?.seal_input(input, Instant::now()).map_err(
            |e| match e {
                SecureDesktopError::NotGranted | SecureDesktopError::Stale => Error::Denied,
                other => Error::Protocol(other.to_string()),
            },
        )?
    };
    let session = shared.session(&pc).ok_or(Error::Offline)?;
    session.send(Envelope::new(types::SD_PACKET, &pkt)?).await
}

/// Phone side: the user tapped Stop.
pub(crate) async fn stop(shared: &Arc<Shared>, pc: DeviceId, session_id: [u8; 16]) -> Result<()> {
    let close = {
        let mut inner = lock(&shared.secure_desktop);
        if inner.sessions.get(&pc).is_none_or(|s| s.session_id() != session_id) {
            return Ok(());
        }
        inner.sessions.remove(&pc).and_then(|mut s| s.seal_close().ok())
    };
    if let Some(session) = shared.session(&pc) {
        if let Some(pkt) = close {
            let _ = session.send(Envelope::new(types::SD_PACKET, &pkt)?).await;
        }
        send_end(&session, session_id, proto::REASON_USER_STOPPED).await;
    }
    shared.emit(NodeEvent::SecureDesktopEnded {
        device: pc,
        session_id,
        reason: proto::REASON_USER_STOPPED.into(),
    });
    Ok(())
}

/// Phone side: the user cancelled the code screen.
pub(crate) async fn cancel_enroll(shared: &Arc<Shared>, pc: DeviceId) -> Result<()> {
    let removed = lock(&shared.secure_desktop).enrolls.remove(&pc);
    if let Some(enrolling) = removed {
        if let Some(session) = shared.session(&pc) {
            send_enroll_end(&session, enrolling.enroll.session(), proto::REASON_CANCELLED).await;
        }
        shared.emit(NodeEvent::SecureDesktopEnrollEnded {
            device: pc,
            enrolled: false,
            reason: proto::REASON_CANCELLED.into(),
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use nectarlink_protocol::messages::{ButtonAction, MouseButton};

    use super::*;

    fn test_jpeg() -> Vec<u8> {
        vec![0xFF, 0xD8, 0xFF, 0xC0, 0x00, 0x0B, 8, 0x00, 0x64, 0x00, 0xC8, 1, 1, 0x11, 0, 0xFF, 0xD9]
    }

    fn frame() -> SdHostPayload {
        SdHostPayload::Frame { width: 200, height: 100, jpeg: test_jpeg() }
    }

    fn keys(byte: u8) -> (HostKeyPair, iroh::SecretKey, [u8; 32]) {
        let host = HostKeyPair::from_seed(&[byte; 32]);
        let phone = iroh::SecretKey::from_bytes(&[byte.wrapping_add(1); 32]);
        let phone_pub = *phone.public().as_bytes();
        (host, phone, phone_pub)
    }

    fn establish(
        host: &HostKeyPair,
        phone: &iroh::SecretKey,
        allowed: &[[u8; 32]],
    ) -> (HostSession, PhoneSession) {
        let (pending, hello) = HostPending::begin(host, 1920, 1080).expect("begin");
        let (phone_sess, join) =
            PhoneSession::accept_host(phone, &host.public_bytes(), &hello, 1280).expect("accept_host");
        let host_sess = pending.accept_phone(&join, allowed).expect("accept_phone");
        (host_sess, phone_sess)
    }

    /// Sends a host payload to the phone at `now`, the way the helper does.
    fn deliver(
        host: &mut HostSession,
        phone: &mut PhoneSession,
        payload: &SdHostPayload,
        now: Instant,
    ) -> SdPacket {
        let pkt = host.seal(payload).expect("seal");
        host.note_sent(&pkt, matches!(payload, SdHostPayload::Frame { .. }), now);
        assert_eq!(phone.open(&pkt, now).as_ref(), Ok(payload));
        pkt
    }

    fn click() -> SdInput {
        SdInput::Button { button: MouseButton::Left, action: ButtonAction::Click }
    }

    #[test]
    fn handshake_frame_grant_and_input_round_trip() {
        let (host, phone_sk, phone_pk) = keys(0x20);
        let (mut h, mut p) = establish(&host, &phone_sk, &[phone_pk]);
        let t0 = Instant::now();
        assert!(!h.granted() && !p.armed() && !p.confirmed());
        assert_eq!(h.max_size(), 1280);

        // No picture yet: Allow can't be sent.
        assert_eq!(p.arm(t0), Err(SecureDesktopError::NoFrame));
        deliver(&mut h, &mut p, &frame(), t0);
        assert!(p.confirmed());
        assert_eq!(p.seal_input(click(), t0), Err(SecureDesktopError::NotGranted));

        let grant = p.arm(t0).expect("arm");
        assert_eq!(h.open(&grant, t0), Ok(PhoneAction::Granted));
        assert!(h.granted());

        let input = p.seal_input(SdInput::MoveAbs { x: 0.4, y: 0.6 }, t0).expect("input");
        assert_eq!(h.open(&input, t0), Ok(PhoneAction::Input(SdInput::MoveAbs { x: 0.4, y: 0.6 })));

        let close = p.seal_close().expect("close");
        assert_eq!(h.open(&close, t0), Ok(PhoneAction::Close));
        assert!(!h.granted() && !p.armed());
    }

    #[test]
    fn grant_must_name_a_recent_frame_the_host_sent() {
        let (host, phone_sk, phone_pk) = keys(0x21);
        let (mut h, mut p) = establish(&host, &phone_sk, &[phone_pk]);
        let t0 = Instant::now();

        // Only ticks: the phone has no picture to grant on.
        deliver(&mut h, &mut p, &SdHostPayload::Tick, t0);
        assert_eq!(p.arm(t0), Err(SecureDesktopError::NoFrame));

        // A frame sealed but never sent (dropped before the pipe) can't be granted on.
        let unsent = h.seal(&frame()).unwrap();
        p.open(&unsent, t0).unwrap();
        let grant = p.arm(t0).unwrap();
        assert_eq!(h.open(&grant, t0), Err(SecureDesktopError::NoFrame));
        assert!(!h.granted());

        // A frame sent long ago: a Grant the relay held back grants nothing.
        deliver(&mut h, &mut p, &frame(), t0);
        let late = t0 + Duration::from_millis(proto::GRANT_MAX_AGE_MS + 1);
        let grant = p.arm(t0).unwrap();
        assert_eq!(h.open(&grant, late), Err(SecureDesktopError::NoFrame));
        assert!(!h.granted());

        // Granting on a tick's sequence number doesn't count as a frame.
        let tick = deliver(&mut h, &mut p, &SdHostPayload::Tick, t0);
        let forged = p.seal_payload(&SdPhonePayload::Grant { frame_seq: tick.seq }).unwrap();
        assert_eq!(h.open(&forged, t0), Err(SecureDesktopError::NoFrame));
        assert!(!h.granted());
    }

    #[test]
    fn input_held_back_by_the_relay_is_dropped() {
        let (host, phone_sk, phone_pk) = keys(0x22);
        let (mut h, mut p) = establish(&host, &phone_sk, &[phone_pk]);
        let t0 = Instant::now();
        deliver(&mut h, &mut p, &frame(), t0);
        assert_eq!(h.open(&p.arm(t0).unwrap(), t0), Ok(PhoneAction::Granted));

        let tap = p.seal_input(click(), t0).unwrap();
        // The relay sits on it while the host keeps ticking, then delivers it.
        let mut now = t0;
        for _ in 0..4 {
            now += Duration::from_millis(proto::TICK_INTERVAL_MS);
            let pkt = h.seal(&SdHostPayload::Tick).unwrap();
            h.note_sent(&pkt, false, now);
        }
        assert_eq!(h.open(&tap, now), Err(SecureDesktopError::Stale));

        // Fresh input after that still works.
        let pkt = deliver(&mut h, &mut p, &SdHostPayload::Tick, now);
        assert!(pkt.seq > 1);
        let tap = p.seal_input(click(), now).unwrap();
        assert_eq!(h.open(&tap, now), Ok(PhoneAction::Input(click())));
    }

    #[test]
    fn the_phone_disarms_when_the_helper_goes_quiet() {
        let (host, phone_sk, phone_pk) = keys(0x23);
        let (mut h, mut p) = establish(&host, &phone_sk, &[phone_pk]);
        let t0 = Instant::now();
        deliver(&mut h, &mut p, &frame(), t0);
        p.arm(t0).unwrap();
        let quiet = t0 + Duration::from_millis(proto::PHONE_STALE_MS + 1);
        assert!(p.is_stale(quiet));
        assert_eq!(p.seal_input(click(), quiet), Err(SecureDesktopError::Stale));
        assert_eq!(p.arm(quiet), Err(SecureDesktopError::Stale));
        p.disarm();
        assert!(!p.armed());
    }

    #[test]
    fn input_before_grant_is_refused_and_cant_be_replayed_after() {
        let (host, phone_sk, phone_pk) = keys(0x30);
        let (mut h, mut p) = establish(&host, &phone_sk, &[phone_pk]);
        let t0 = Instant::now();
        let tick = deliver(&mut h, &mut p, &frame(), t0);
        let early = p.seal_payload(&SdPhonePayload::Input { input: click(), ack: tick.seq }).unwrap();
        assert_eq!(h.open(&early, t0), Err(SecureDesktopError::NotGranted));
        assert_eq!(h.open(&p.arm(t0).unwrap(), t0), Ok(PhoneAction::Granted));
        assert_eq!(h.open(&early, t0), Err(SecureDesktopError::Replay));
    }

    #[test]
    fn only_an_enrolled_phone_with_a_good_signature_joins() {
        let (host, phone_a_sk, phone_a_pk) = keys(0x40);
        let phone_b_sk = iroh::SecretKey::from_bytes(&[0x77; 32]);

        let (pending, hello) = HostPending::begin(&host, 1280, 720).unwrap();
        let (_, join_a) = PhoneSession::accept_host(&phone_a_sk, &host.public_bytes(), &hello, 0).unwrap();
        assert_eq!(pending.accept_phone(&join_a, &[]).unwrap_err(), SecureDesktopError::UntrustedPhone);

        let (pending, hello) = HostPending::begin(&host, 1280, 720).unwrap();
        let (_, join_b) = PhoneSession::accept_host(&phone_b_sk, &host.public_bytes(), &hello, 0).unwrap();
        assert_eq!(
            pending.accept_phone(&join_b, &[phone_a_pk]).unwrap_err(),
            SecureDesktopError::UntrustedPhone
        );

        // The relay changing the asked-for size breaks the phone's signature.
        let (pending, hello) = HostPending::begin(&host, 1280, 720).unwrap();
        let (_, mut join) =
            PhoneSession::accept_host(&phone_a_sk, &host.public_bytes(), &hello, 640).unwrap();
        join.max_size = 1600;
        assert_eq!(
            pending.accept_phone(&join, &[phone_a_pk]).unwrap_err(),
            SecureDesktopError::InvalidSignature
        );
    }

    #[test]
    fn the_phone_refuses_another_host_key_and_tampered_hellos() {
        let (host, phone_sk, _) = keys(0x50);
        let other = HostKeyPair::from_seed(&[0x55; 32]);
        let (_, hello) = HostPending::begin(&host, 1920, 1080).unwrap();
        assert_eq!(
            PhoneSession::accept_host(&phone_sk, &other.public_bytes(), &hello, 1280).unwrap_err(),
            SecureDesktopError::KeyMismatch
        );
        let bad = SdHostHello { width: 1921, ..hello };
        assert_eq!(
            PhoneSession::accept_host(&phone_sk, &host.public_bytes(), &bad, 1280).unwrap_err(),
            SecureDesktopError::InvalidSignature
        );
        // Signed by a key the relay made, claiming to be the pinned one.
        let (_, mut forged) = HostPending::begin(&other, 1920, 1080).unwrap();
        forged.host_key = host.public_bytes();
        assert_eq!(
            PhoneSession::accept_host(&phone_sk, &host.public_bytes(), &forged, 1280).unwrap_err(),
            SecureDesktopError::InvalidSignature
        );
    }

    #[test]
    fn a_replayed_hello_never_confirms() {
        let (host, phone_sk, phone_pk) = keys(0x51);
        let (mut h, mut p) = establish(&host, &phone_sk, &[phone_pk]);
        let t0 = Instant::now();
        // The relay recorded an old hello and a record from that session.
        let (_, old_hello) = HostPending::begin(&host, 1920, 1080).unwrap();
        let old_record = h.seal(&frame()).unwrap();
        // Answering the replayed hello gives the phone fresh keys the relay can't know,
        // so nothing it holds decrypts and the session stays unconfirmed.
        let (mut replayed, _) =
            PhoneSession::accept_host(&phone_sk, &host.public_bytes(), &old_hello, 1280).unwrap();
        let mut retagged = old_record.clone();
        retagged.session_id = old_hello.session_id;
        assert_eq!(replayed.open(&retagged, t0), Err(SecureDesktopError::DecryptFailed));
        assert!(!replayed.confirmed());
        // The live session is untouched.
        assert!(p.open(&old_record, t0).is_ok());
        assert!(p.confirmed());
    }

    #[test]
    fn replays_reflections_and_cross_session_records_are_refused() {
        let (host, phone_sk, phone_pk) = keys(0x60);
        let (mut h, mut p) = establish(&host, &phone_sk, &[phone_pk]);
        let t0 = Instant::now();
        deliver(&mut h, &mut p, &frame(), t0);
        let grant = p.arm(t0).unwrap();
        assert_eq!(h.open(&grant, t0), Ok(PhoneAction::Granted));
        assert_eq!(h.open(&grant, t0), Err(SecureDesktopError::Replay));
        let zero = SdPacket { seq: 0, ..grant.clone() };
        assert_eq!(h.open(&zero, t0), Err(SecureDesktopError::InvalidMessage));

        let a = p.seal_input(SdInput::MoveRel { dx: 5.0, dy: -2.0 }, t0).unwrap();
        let b = p.seal_input(SdInput::MoveRel { dx: 1.0, dy: 1.0 }, t0).unwrap();
        assert!(h.open(&b, t0).is_ok());
        assert_eq!(h.open(&a, t0), Err(SecureDesktopError::Replay));

        // A forged record doesn't move the counter.
        let c = p.seal_input(SdInput::Key { key: "tab".into() }, t0).unwrap();
        let mut forged = c.clone();
        forged.seq = 99;
        forged.ciphertext[0] ^= 0xFF;
        assert_eq!(h.open(&forged, t0), Err(SecureDesktopError::DecryptFailed));
        assert!(h.open(&c, t0).is_ok());

        // A host record reflected back fails authentication.
        let mut reflected = h.seal(&SdHostPayload::Tick).unwrap();
        reflected.seq = 500;
        assert_eq!(h.open(&reflected, t0), Err(SecureDesktopError::DecryptFailed));

        let (mut h2, _) = establish(&host, &phone_sk, &[phone_pk]);
        assert_eq!(h2.open(&grant, t0), Err(SecureDesktopError::SessionMismatch));
        let retagged = SdPacket { session_id: h2.session_id(), ..grant };
        assert_eq!(h2.open(&retagged, t0), Err(SecureDesktopError::DecryptFailed));
    }

    #[test]
    fn keys_outside_the_consent_set_cant_be_sent() {
        let (host, phone_sk, phone_pk) = keys(0x70);
        let (mut h, mut p) = establish(&host, &phone_sk, &[phone_pk]);
        let t0 = Instant::now();
        deliver(&mut h, &mut p, &frame(), t0);
        p.arm(t0).unwrap();
        for key in ["win", "y", "delete", "f4", "lock"] {
            assert_eq!(
                p.seal_input(SdInput::Key { key: key.into() }, t0),
                Err(SecureDesktopError::InvalidMessage)
            );
        }
        assert!(p.seal_input(SdInput::Key { key: "enter".into() }, t0).is_ok());
    }

    /// A whole enrollment where the user types the phone's code.
    struct Enrolled {
        phone_result: SdResult<([u8; 32], SdEnrollDone)>,
        await_done: EnrollAwaitDone,
        host_pk: [u8; 32],
        phone_pk: [u8; 32],
    }

    fn enroll_with_the_right_code() -> Enrolled {
        let (host, phone_sk, phone_pk) = keys(0x80);
        let (pc, start) = EnrollHost::begin(&host).unwrap();
        let (phone, share) = EnrollPhone::start(&phone_sk, &start).unwrap();
        let typed = phone.code().to_owned();
        let (await_done, reply) = pc.respond(&host, &share, &typed).unwrap();
        Enrolled {
            phone_result: phone.finish(&phone_sk, &reply),
            await_done,
            host_pk: host.public_bytes(),
            phone_pk,
        }
    }

    #[test]
    fn enrollment_with_the_right_code_pins_both_keys() {
        let enrolled = enroll_with_the_right_code();
        let (pinned, done) = enrolled.phone_result.expect("phone accepts");
        assert_eq!(pinned, enrolled.host_pk);
        assert_eq!(enrolled.await_done.verify(&done), Ok(enrolled.phone_pk));
    }

    #[test]
    fn enrollment_with_a_wrong_code_pins_and_enrolls_nothing() {
        let (host, phone_sk, _) = keys(0x81);
        let (pc, start) = EnrollHost::begin(&host).unwrap();
        let (phone, share) = EnrollPhone::start(&phone_sk, &start).unwrap();
        let wrong = format!("{:06}", (phone.code().parse::<u32>().unwrap() + 1) % 1_000_000);
        let (await_done, reply) = pc.respond(&host, &share, &wrong).unwrap();
        assert_eq!(phone.finish(&phone_sk, &reply).unwrap_err(), SecureDesktopError::CodeMismatch);
        // Nor can anything the relay makes up get the PC to enroll a key.
        let fake = SdEnrollDone { session: start.session, confirm: [0; 32], sig: [0; 64] };
        assert_eq!(await_done.verify(&fake), Err(SecureDesktopError::CodeMismatch));
    }

    #[test]
    fn a_relay_swapping_keys_in_enrollment_is_caught() {
        let (host, phone_sk, _) = keys(0x82);
        let attacker = iroh::SecretKey::from_bytes(&[0x99; 32]);
        let attacker_host = HostKeyPair::from_seed(&[0x98; 32]);

        // The relay tells the PC its own key is the phone's, but doesn't know the code.
        let (pc, start) = EnrollHost::begin(&host).unwrap();
        let (phone, _) = EnrollPhone::start(&phone_sk, &start).unwrap();
        let (fake_phone, fake_share) = EnrollPhone::start(&attacker, &start).unwrap();
        let (await_done, reply) = pc.respond(&host, &fake_share, phone.code()).unwrap();
        // The PC's confirmation, made with the code the user typed, doesn't verify
        // for the relay's guess, so it can't produce the phone's half either.
        assert_eq!(fake_phone.finish(&attacker, &reply).unwrap_err(), SecureDesktopError::CodeMismatch);
        let fake = SdEnrollDone { session: start.session, confirm: [7; 32], sig: [7; 64] };
        assert!(await_done.verify(&fake).is_err());

        // The relay tells the phone its own key is the PC's: the phone's code is
        // bound to that key, so the real PC's answer fails on the phone.
        let (pc, start) = EnrollHost::begin(&host).unwrap();
        let swapped = SdEnrollStart { host_key: attacker_host.public_bytes(), ..start };
        let (phone, share) = EnrollPhone::start(&phone_sk, &swapped).unwrap();
        let (_, reply) = pc.respond(&host, &share, phone.code()).unwrap();
        assert_eq!(phone.finish(&phone_sk, &reply).unwrap_err(), SecureDesktopError::CodeMismatch);
    }

    #[test]
    fn enrollment_refuses_bad_shares_and_mismatched_sessions() {
        let (host, phone_sk, _) = keys(0x83);
        let (pc, start) = EnrollHost::begin(&host).unwrap();
        let (phone, share) = EnrollPhone::start(&phone_sk, &start).unwrap();
        let identity = SdEnrollPhone { share: [0; 32], ..share };
        assert_eq!(
            pc.respond(&host, &identity, phone.code()).unwrap_err(),
            SecureDesktopError::InvalidMessage
        );
        let other_session = SdEnrollPhone { session: [9; 16], ..share };
        assert_eq!(
            pc.respond(&host, &other_session, phone.code()).unwrap_err(),
            SecureDesktopError::SessionMismatch
        );
        assert_eq!(pc.respond(&host, &share, "12345").unwrap_err(), SecureDesktopError::InvalidMessage);
    }

    #[test]
    fn codes_are_six_digits_and_typing_is_forgiving() {
        let rng = SystemRandom::new();
        for _ in 0..200 {
            let code = random_code(&rng).unwrap();
            assert_eq!(code.len(), 6);
            assert!(code.bytes().all(|b| b.is_ascii_digit()));
        }
        assert_eq!(normalize_code("123 456").as_deref(), Some("123456"));
        assert_eq!(normalize_code("123-456").as_deref(), Some("123456"));
        assert_eq!(normalize_code("12345"), None);
        assert_eq!(normalize_code("12345a"), None);
        assert_eq!(normalize_code("1234567"), None);
    }

    #[test]
    fn failed_enrollments_back_off() {
        let mut inner = Inner::default();
        let peer = DeviceId([1; 32]);
        let t0 = Instant::now();
        note_enroll_failure(&mut inner, peer, t0);
        assert_eq!(inner.cooldowns[&peer].until, Some(t0 + ENROLL_COOLDOWN));
        note_enroll_failure(&mut inner, peer, t0);
        assert_eq!(inner.cooldowns[&peer].until, Some(t0 + ENROLL_COOLDOWN * 2));
        for _ in 0..20 {
            note_enroll_failure(&mut inner, peer, t0);
        }
        assert_eq!(inner.cooldowns[&peer].until, Some(t0 + ENROLL_MAX_COOLDOWN));
    }
}
