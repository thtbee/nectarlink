// SPDX-License-Identifier: MPL-2.0
//! Phone control of Windows UAC consent prompts (`winsta0\Winlogon`).
//!
//! A short-lived helper running as `SYSTEM` on the PC and the enrolled phone
//! run the state machines in this module directly with each other. The PC's
//! desktop app only relays their messages: it can't read the picture, forge a
//! tap, replay one, or choose when one lands.
//!
//! - **Enrollment** ([`EnrollHost`], [`EnrollWithShare`], [`EnrollPhone`]): the
//!   PC's elevated setup step shows a short code on its own private desktop,
//!   the user types it on the phone, and both sides run CPace (a
//!   password-authenticated key exchange over Ristretto255) with it. The setup
//!   step takes one share per code, from the device it was started for, and
//!   only a phone that knew the code is written to the PC's allowlist; the
//!   phone pins the PC's host key in the same step. The code never crosses
//!   the network, and nothing a program on the PC shows is worth typing.
//! - **Sessions** ([`HostPending`], [`HostSession`], [`PhoneSession`]): a
//!   signed X25519 handshake per consent prompt, then AES-256-GCM records
//!   numbered without gaps: a missing record ends the session. The phone shows
//!   nothing until the first record decrypts (so a replayed hello raises no
//!   banner), and every answer carries the newest host record the phone had, so
//!   the host drops one the relay held back.
//! - **Answers** ([`SdPhonePayload`]): Yes and No, nothing else. Yes is signed by
//!   a key in the phone's keystore that works only for one touch of the owner's
//!   finger at a time, over this prompt's own random numbers, both devices and
//!   the button. The PC took that key's public half together with the code. So
//!   neither a tap on the phone from elsewhere nor the phone's normal key is
//!   enough for a Yes, and one Yes counts for one prompt.
//! - **The phone itself** ([`State::refuses`]): while a prompt or its code box
//!   is up here, this phone takes no taps, keys or pointer from any device. The
//!   code box only comes up once its owner opened it here: a PC can ask, no more.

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
    SdPacket, SdPhoneHello, SdPhonePayload, secure_desktop as proto,
};
use nectarlink_protocol::{
    DeviceId, Envelope,
    messages::{ButtonAction, MirrorInput, PointerMove, RemoteInput, TouchAction, types},
};
use ring::{
    aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey},
    agreement::{self, EphemeralPrivateKey, UnparsedPublicKey, X25519},
    hkdf, hmac,
    rand::{SecureRandom, SystemRandom},
};
use sha2::{Digest, Sha256, Sha512};
use zeroize::Zeroize;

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

/// Records the host remembers to tell a fresh answer from a late one.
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
/// Asks in a row that may go away unanswered (the PC took one back, or its connection went)
/// before they count as a failed enrollment.
const ENROLL_TAKEN_BACK: u32 = 3;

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
    #[error("this prompt already has its answer")]
    AlreadyAnswered,
    #[error("sequence counter exhausted")]
    SequenceExhausted,
    #[error("the answer came too late")]
    Stale,
    #[error("no authenticated picture to answer yet")]
    NoFrame,
    #[error("the code didn't match")]
    CodeMismatch,
    #[error("a record is missing: the session has to end")]
    Gap,
    #[error("this enrollment already has the phone's share")]
    ShareTaken,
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

/// Whether `sig` is `key`'s own for `message` (ECDSA P-256 with SHA-256, in DER, as Android's
/// keystore makes it).
fn verify_answer(key: &[u8; proto::ANSWER_KEY_BYTES], message: &[u8], sig: &[u8]) -> SdResult<()> {
    ring::signature::UnparsedPublicKey::new(&ring::signature::ECDSA_P256_SHA256_ASN1, key)
        .verify(message, sig)
        .map_err(|_| SecureDesktopError::InvalidSignature)
}

/// A phone the user let in with the code, as the PC keeps it where only administrators can write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EnrolledPhone {
    /// Its identity key, which is its device ID.
    pub key: [u8; 32],
    /// The key that signs its Yes, in its keystore behind the owner's finger.
    pub answer_key: [u8; proto::ANSWER_KEY_BYTES],
}

impl EnrolledPhone {
    pub const BYTES: usize = 32 + proto::ANSWER_KEY_BYTES;

    pub fn to_bytes(self) -> [u8; Self::BYTES] {
        let mut out = [0u8; Self::BYTES];
        out[..32].copy_from_slice(&self.key);
        out[32..].copy_from_slice(&self.answer_key);
        out
    }

    /// `None` for anything else than both keys.
    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        let (key, answer_key) = bytes.split_at_checked(32)?;
        let phone = Self { key: key.try_into().ok()?, answer_key: answer_key.try_into().ok()? };
        is_answer_key(&phone.answer_key).then_some(phone)
    }
}

/// Whether `key` has the form of an uncompressed P-256 point. Whether it is one shows when it's used.
fn is_answer_key(key: &[u8; proto::ANSWER_KEY_BYTES]) -> bool {
    key[0] == 0x04 && key[1..].iter().any(|b| *b != 0)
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
    h2p_bytes.zeroize();
    p2h_bytes.zeroize();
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
/// Records must arrive with every number in order: the transport is ordered
/// and reliable, so a missing number means someone dropped a record, and the
/// session ends ([`SecureDesktopError::Gap`]).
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
        // Only an authenticated record counts, so garbage can't poison the
        // counter or end the session. An authentic one that skips a number
        // means a record was dropped on the way: refuse it, and the caller
        // ends the session (a tap's move dropped and its click passed would
        // otherwise land wherever the pointer was).
        if packet.seq != self.last_seq + 1 {
            return Err(SecureDesktopError::Gap);
        }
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
    pub fn accept_phone(
        self,
        join: &SdPhoneHello,
        allowed_phones: &[EnrolledPhone],
    ) -> SdResult<HostSession> {
        if !join.is_valid() {
            return Err(SecureDesktopError::InvalidMessage);
        }
        if join.session_id != self.hello.session_id {
            return Err(SecureDesktopError::SessionMismatch);
        }
        let Some(phone) = allowed_phones.iter().find(|phone| phone.key == join.phone_key) else {
            return Err(SecureDesktopError::UntrustedPhone);
        };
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
            answer_key: phone.answer_key,
            yes_bytes: proto::yes_signing_bytes(&self.hello, &join.phone_key, &t_full),
            answered: false,
            sent: VecDeque::new(),
        })
    }
}

/// What an authenticated phone record asks the helper to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PhoneAction {
    /// Press Yes: the owner's finger is behind it, for this prompt.
    Yes,
    /// Press No.
    No,
    /// The phone is still watching.
    Ping,
    /// The user tapped Stop.
    Close,
}

#[derive(Debug, Clone, Copy)]
struct SentRecord {
    seq: u64,
    at: Instant,
}

/// The helper's established session.
pub struct HostSession {
    session_id: [u8; 16],
    phone_key: [u8; 32],
    max_size: u32,
    sealer: Sealer,
    opener: Opener,
    answer_key: [u8; proto::ANSWER_KEY_BYTES],
    /// What this phone's answer key has to have signed for a Yes here.
    yes_bytes: Vec<u8>,
    answered: bool,
    sent: VecDeque<SentRecord>,
}

impl fmt::Debug for HostSession {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HostSession")
            .field("answered", &self.answered)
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

    pub fn answered(&self) -> bool {
        self.answered
    }

    /// Longest frame side the phone asked for.
    pub fn max_size(&self) -> u32 {
        self.max_size
    }

    /// Encrypts a host payload. Call [`HostSession::note_sent`] once it's on
    /// its way to the pipe, so the phone can acknowledge it.
    pub fn seal(&mut self, payload: &SdHostPayload) -> SdResult<SdPacket> {
        if !payload.is_valid() {
            return Err(SecureDesktopError::InvalidMessage);
        }
        self.sealer.seal(&self.session_id, payload.to_cbor())
    }

    /// Records that `packet` left at `now`.
    pub fn note_sent(&mut self, packet: &SdPacket, now: Instant) {
        if self.sent.len() >= SENT_LOG_LEN {
            self.sent.pop_front();
        }
        self.sent.push_back(SentRecord { seq: packet.seq, at: now });
    }

    /// Whether an answer that acknowledges record `ack` may count: the first one, and in time.
    fn takes_answer(&self, ack: u64, now: Instant) -> SdResult<()> {
        if self.answered {
            return Err(SecureDesktopError::AlreadyAnswered);
        }
        let fresh = self.sent.iter().rev().find(|r| r.seq == ack).is_some_and(|r| {
            now.saturating_duration_since(r.at) <= Duration::from_millis(proto::ANSWER_MAX_AGE_MS)
        });
        if fresh { Ok(()) } else { Err(SecureDesktopError::Stale) }
    }

    /// Decrypts and checks one phone record at time `now`.
    ///
    /// - `Yes` needs the signature of the answer key this phone was let in with,
    ///   over this very session ([`proto::yes_signing_bytes`]). A wrong one
    ///   presses nothing ([`SecureDesktopError::InvalidSignature`]).
    /// - `Yes` and `No` are refused when the host record they acknowledge is older
    ///   than [`proto::ANSWER_MAX_AGE_MS`] ([`SecureDesktopError::Stale`]: the relay
    ///   held it back), and after the first answer
    ///   ([`SecureDesktopError::AlreadyAnswered`]).
    pub fn open(&mut self, packet: &SdPacket, now: Instant) -> SdResult<PhoneAction> {
        let plain = self.opener.open(&self.session_id, packet)?;
        let payload = SdPhonePayload::from_cbor(&plain).map_err(|_| SecureDesktopError::InvalidMessage)?;
        if !payload.is_valid() {
            return Err(SecureDesktopError::InvalidMessage);
        }
        match payload {
            SdPhonePayload::Yes { ack, sig } => {
                self.takes_answer(ack, now)?;
                verify_answer(&self.answer_key, &self.yes_bytes, &sig)?;
                self.answered = true;
                Ok(PhoneAction::Yes)
            }
            SdPhonePayload::No { ack } => {
                self.takes_answer(ack, now)?;
                self.answered = true;
                Ok(PhoneAction::No)
            }
            SdPhonePayload::Ping { .. } => Ok(PhoneAction::Ping),
            SdPhonePayload::Close => Ok(PhoneAction::Close),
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
    yes_bytes: Vec<u8>,
    has_picture: bool,
    last_host_at: Option<Instant>,
}

impl fmt::Debug for PhoneSession {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PhoneSession")
            .field("width", &self.width)
            .field("height", &self.height)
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
            yes_bytes: proto::yes_signing_bytes(hello, &phone_key, &t_full),
            has_picture: false,
            last_host_at: None,
        };
        Ok((session, join))
    }

    pub fn session_id(&self) -> [u8; 16] {
        self.session_id
    }

    pub fn dimensions(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// What the phone's answer key signs for a Yes to this prompt, and to no other.
    pub fn yes_to_sign(&self) -> &[u8] {
        &self.yes_bytes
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

    fn seal_payload(&mut self, payload: &SdPhonePayload) -> SdResult<SdPacket> {
        if !payload.is_valid() {
            return Err(SecureDesktopError::InvalidMessage);
        }
        self.sealer.seal(&self.session_id, payload.to_cbor())
    }

    /// Only with a picture to answer, and while it's live.
    fn may_answer(&self, now: Instant) -> SdResult<u64> {
        if !self.has_picture {
            return Err(SecureDesktopError::NoFrame);
        }
        if self.is_stale(now) {
            return Err(SecureDesktopError::Stale);
        }
        Ok(self.opener.last_seq)
    }

    /// Yes, with the answer key's signature over [`PhoneSession::yes_to_sign`].
    pub fn seal_yes(&mut self, sig: Vec<u8>, now: Instant) -> SdResult<SdPacket> {
        let ack = self.may_answer(now)?;
        self.seal_payload(&SdPhonePayload::Yes { ack, sig })
    }

    pub fn seal_no(&mut self, now: Instant) -> SdResult<SdPacket> {
        let ack = self.may_answer(now)?;
        self.seal_payload(&SdPhonePayload::No { ack })
    }

    /// A keep-alive acknowledging the newest host record.
    pub fn seal_ping(&mut self) -> SdResult<SdPacket> {
        let ack = self.opener.last_seq;
        self.seal_payload(&SdPhonePayload::Ping { ack })
    }

    /// The user tapped Stop.
    pub fn seal_close(&mut self) -> SdResult<SdPacket> {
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
        self.has_picture |= matches!(payload, SdHostPayload::Frame { .. });
        Ok(payload)
    }
}

// ---- Enrollment (CPace with the code the PC shows) ----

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

fn decompress_share(share: &[u8; 32]) -> SdResult<RistrettoPoint> {
    let point = CompressedRistretto(*share).decompress().ok_or(SecureDesktopError::InvalidMessage)?;
    if point.is_identity() {
        return Err(SecureDesktopError::InvalidMessage);
    }
    Ok(point)
}

fn shared_point(secret: &Scalar, share: &[u8; 32]) -> SdResult<RistrettoPoint> {
    let k = secret * decompress_share(share)?;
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
    phone: &SdEnrollPhone,
    host_share: &[u8; 32],
    k: &RistrettoPoint,
) -> EnrollKeys {
    let mut t = Sha256::new();
    t.update(DOMAIN_ENROLL_TRANSCRIPT);
    t.update([proto::VERSION]);
    t.update(session);
    t.update(host_key);
    t.update(phone.phone_key);
    t.update(phone.answer_key);
    t.update(phone.share);
    t.update(host_share);
    let transcript: [u8; 32] = t.finalize().into();
    let mut i = Sha256::new();
    i.update(DOMAIN_ENROLL_KEY);
    i.update(transcript);
    i.update(k.compress().as_bytes());
    let mut isk_bytes: [u8; 32] = i.finalize().into();
    let isk = hmac::Key::new(hmac::HMAC_SHA256, &isk_bytes);
    isk_bytes.zeroize();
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

fn wipe(code: &mut String) {
    code.zeroize();
}

/// Overwrites `bytes` with zeros in a way the compiler won't drop as a dead
/// store (seeds, codes).
pub fn wipe_bytes(bytes: &mut [u8]) {
    bytes.zeroize();
}

/// The PC's elevated setup step with the code it shows on its private
/// desktop, waiting for the phone's share.
///
/// The steps are types so the order can't go wrong: [`EnrollHost::accept_share`]
/// takes exactly one share, from the device the step was started for, and
/// only an [`EnrollWithShare`] can answer. A relay gets one guess per code.
pub struct EnrollHost {
    session: [u8; 16],
    host_key: [u8; 32],
    code: String,
}

impl fmt::Debug for EnrollHost {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EnrollHost").finish_non_exhaustive()
    }
}

impl Drop for EnrollHost {
    fn drop(&mut self) {
        wipe(&mut self.code);
    }
}

impl EnrollHost {
    /// A fresh session and code; `sd.enroll.start` goes to the phone and the
    /// code goes on the private desktop.
    pub fn begin(host_key: &HostKeyPair) -> SdResult<(Self, SdEnrollStart)> {
        let rng = SystemRandom::new();
        let session = random(&rng)?;
        let code = random_code(&rng)?;
        let host_key = host_key.public_bytes();
        Ok((Self { session, host_key, code }, SdEnrollStart { session, host_key }))
    }

    pub fn session(&self) -> [u8; 16] {
        self.session
    }

    /// The code to show (only on the private desktop).
    pub fn code(&self) -> &str {
        &self.code
    }

    /// Takes the phone's share if it's for this session, from `device`, and
    /// well formed. Anything else hands this enrollment back unchanged with
    /// the reason, so the setup step keeps waiting for the real one.
    pub fn accept_share(
        self,
        phone: &SdEnrollPhone,
        device: &[u8; 32],
    ) -> Result<EnrollWithShare, (Self, SecureDesktopError)> {
        if phone.session != self.session {
            return Err((self, SecureDesktopError::SessionMismatch));
        }
        if phone.phone_key != *device {
            return Err((self, SecureDesktopError::UntrustedPhone));
        }
        if iroh::PublicKey::from_bytes(&phone.phone_key).is_err()
            || decompress_share(&phone.share).is_err()
            || !is_answer_key(&phone.answer_key)
        {
            return Err((self, SecureDesktopError::InvalidMessage));
        }
        let mut this = std::mem::ManuallyDrop::new(self);
        let code = std::mem::take(&mut this.code);
        Ok(EnrollWithShare { session: this.session, host_key: this.host_key, code, phone: *phone })
    }
}

/// The setup step after it took the phone's share: it can only answer that share.
pub struct EnrollWithShare {
    session: [u8; 16],
    host_key: [u8; 32],
    code: String,
    phone: SdEnrollPhone,
}

impl fmt::Debug for EnrollWithShare {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EnrollWithShare").finish_non_exhaustive()
    }
}

impl Drop for EnrollWithShare {
    fn drop(&mut self) {
        wipe(&mut self.code);
    }
}

impl EnrollWithShare {
    /// Runs the PC's half with its code. The result is `sd.enroll.host` for
    /// the phone, and what checks the phone's answer. A wrong code typed on
    /// the phone shows up when the phone checks the confirmation.
    pub fn respond(self, host_keypair: &HostKeyPair) -> SdResult<(EnrollAwaitDone, SdEnrollHost)> {
        if host_keypair.public_bytes() != self.host_key {
            return Err(SecureDesktopError::KeyMismatch);
        }
        let rng = SystemRandom::new();
        let g = generator(&self.code, &self.session, &self.host_key, &self.phone.phone_key);
        let y = random_scalar(&rng)?;
        let host_share = (y * g).compress().to_bytes();
        let k = shared_point(&y, &self.phone.share)?;
        let keys = enroll_keys(&self.session, &self.host_key, &self.phone, &host_share, &k);
        let reply = SdEnrollHost {
            session: self.session,
            share: host_share,
            confirm: confirm_tag(&keys.isk, DOMAIN_ENROLL_HOST_CONFIRM, &keys.transcript),
            sig: host_keypair.sign(&with_domain(DOMAIN_ENROLL_HOST_SIG, &keys.transcript)),
        };
        Ok((EnrollAwaitDone { session: self.session, phone: self.phone, keys }, reply))
    }
}

/// The PC's setup step, waiting for the phone's `sd.enroll.done`.
pub struct EnrollAwaitDone {
    session: [u8; 16],
    phone: SdEnrollPhone,
    keys: EnrollKeys,
}

impl fmt::Debug for EnrollAwaitDone {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EnrollAwaitDone").finish_non_exhaustive()
    }
}

impl EnrollAwaitDone {
    /// Checks the phone's confirmation and signature. On success, returns the
    /// phone's two keys, which both sides confirmed: what the setup step may add to the allowlist.
    pub fn verify(self, done: &SdEnrollDone) -> SdResult<EnrolledPhone> {
        if done.session != self.session {
            return Err(SecureDesktopError::SessionMismatch);
        }
        check_tag(&self.keys.isk, DOMAIN_ENROLL_PHONE_CONFIRM, &self.keys.transcript, &done.confirm)?;
        let signed = with_domain(DOMAIN_ENROLL_PHONE_SIG, &self.keys.transcript);
        verify_sig(&self.phone.phone_key, &signed, &done.sig)?;
        Ok(EnrolledPhone { key: self.phone.phone_key, answer_key: self.phone.answer_key })
    }
}

/// The phone's half of an enrollment, after the user typed the PC's code.
pub struct EnrollPhone {
    session: [u8; 16],
    host_key: [u8; 32],
    sent: SdEnrollPhone,
    secret: Scalar,
}

impl fmt::Debug for EnrollPhone {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EnrollPhone").finish_non_exhaustive()
    }
}

impl Drop for EnrollPhone {
    fn drop(&mut self) {
        self.secret.zeroize();
    }
}

impl EnrollPhone {
    /// The phone's share for `start`, made with the code the user typed
    /// (`sd.enroll.phone`), and the public half of the key that signs its Yes.
    /// The typed code isn't kept.
    pub fn start(
        phone_secret: &iroh::SecretKey,
        start: &SdEnrollStart,
        typed_code: &str,
        answer_key: &[u8; proto::ANSWER_KEY_BYTES],
    ) -> SdResult<(Self, SdEnrollPhone)> {
        if !is_answer_key(answer_key) {
            return Err(SecureDesktopError::InvalidMessage);
        }
        iroh::PublicKey::from_bytes(&start.host_key).map_err(|_| SecureDesktopError::InvalidMessage)?;
        let mut code = normalize_code(typed_code).ok_or(SecureDesktopError::InvalidMessage)?;
        let rng = SystemRandom::new();
        let phone_key = *phone_secret.public().as_bytes();
        let g = generator(&code, &start.session, &start.host_key, &phone_key);
        wipe(&mut code);
        let secret = random_scalar(&rng)?;
        let share = (secret * g).compress().to_bytes();
        let msg = SdEnrollPhone { session: start.session, phone_key, answer_key: *answer_key, share };
        Ok((Self { session: start.session, host_key: start.host_key, sent: msg, secret }, msg))
    }

    pub fn session(&self) -> [u8; 16] {
        self.session
    }

    /// Checks the PC's confirmation (only a holder of the same code can make
    /// it) and its host-key signature. On success, returns the host key to pin
    /// and the phone's `sd.enroll.done`.
    pub fn finish(
        self,
        phone_secret: &iroh::SecretKey,
        host: &SdEnrollHost,
    ) -> SdResult<([u8; 32], SdEnrollDone)> {
        if host.session != self.session {
            return Err(SecureDesktopError::SessionMismatch);
        }
        let k = shared_point(&self.secret, &host.share)?;
        let keys = enroll_keys(&self.session, &self.host_key, &self.sent, &host.share, &k);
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

/// A live session and the one ordered sender everything for it goes through,
/// so records leave in the order they were sealed.
#[derive(Debug)]
struct Live {
    session: PhoneSession,
    out: tokio::sync::mpsc::UnboundedSender<Envelope>,
}

impl Live {
    /// Seals with `seal` and queues the record, both under the caller's lock.
    fn send_sealed(&mut self, seal: impl FnOnce(&mut PhoneSession) -> SdResult<SdPacket>) -> SdResult<()> {
        let pkt = seal(&mut self.session)?;
        let env = Envelope::new(types::SD_PACKET, &pkt).map_err(|_| SecureDesktopError::InvalidMessage)?;
        self.out.send(env).map_err(|_| SecureDesktopError::Crypto)
    }
}

#[derive(Debug)]
enum EnrollPhase {
    /// The code box is up on the phone.
    Asked,
    /// The phone sent its share and waits for the PC.
    Sent(Box<EnrollPhone>),
    /// The PC said the code didn't match; waiting for its fresh code.
    AwaitingRetry,
}

#[derive(Debug)]
struct Enrolling {
    start: SdEnrollStart,
    phase: EnrollPhase,
    /// Starts this ask has had (the first and fresh codes after mismatches).
    starts: u32,
    /// The owner opened the code box here. Before that a PC only asked, and
    /// nothing about this phone changes.
    opened: bool,
}

/// What a `sd.enroll.start` does to the phone's current ask.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StartDecision {
    /// No ask yet: a new one.
    Fresh,
    /// A fresh code for this ask (start number `starts`).
    Retry { starts: u32 },
    /// Not accepted: it ends the ask and counts toward the back-off.
    Refuse,
}

/// A new start is only welcome as the PC's fresh code after the phone said
/// a code didn't match, and at most [`proto::ENROLL_MAX_CODES`] per ask. A PC
/// replacing a code nobody refused would keep the dialog up for ever.
fn start_decision(existing: Option<&Enrolling>) -> StartDecision {
    match existing {
        None => StartDecision::Fresh,
        Some(e) if matches!(e.phase, EnrollPhase::AwaitingRetry) && e.starts < proto::ENROLL_MAX_CODES => {
            StartDecision::Retry { starts: e.starts + 1 }
        }
        Some(_) => StartDecision::Refuse,
    }
}

impl EnrollPhase {
    /// Whether the user's typing may be sent now.
    fn accepts_code(&self) -> bool {
        matches!(self, EnrollPhase::Asked)
    }

    /// The phase after the PC said the code didn't match: that code is spent,
    /// so nothing is sent until the PC's fresh start.
    fn after_mismatch() -> Self {
        EnrollPhase::AwaitingRetry
    }
}

#[derive(Debug, Default)]
struct Cooldown {
    failures: u32,
    /// Asks that went away unanswered since the last failure.
    taken_back: u32,
    until: Option<Instant>,
}

#[derive(Debug, Default)]
struct Inner {
    /// Handshakes whose first host record hasn't arrived yet: no banner for these.
    pending: HashMap<DeviceId, Pending>,
    /// Live, confirmed sessions.
    sessions: HashMap<DeviceId, Live>,
    enrolls: HashMap<DeviceId, Enrolling>,
    /// Kept when a device is unpaired: it can end the pairing by itself, and paired again the
    /// wait would start over.
    cooldowns: HashMap<DeviceId, Cooldown>,
}

fn lock(state: &State) -> std::sync::MutexGuard<'_, Inner> {
    state.inner.lock().unwrap_or_else(|e| e.into_inner())
}

/// Whether message `t` moves, taps or types on this phone for another device.
/// `pointer.motion` and `pointer.act` count on from one another, so they're held back
/// where they're done ([`crate::pointer`]).
fn drives_this_phone(t: &str) -> bool {
    matches!(t, types::MIRROR_INPUT | types::POINTER_ENTER | types::POINTER_MOVE | types::REMOTE_INPUT)
}

/// Whether `env` presses and moves nothing, and at most lets go of something.
fn only_lets_go(env: &Envelope) -> bool {
    match env.t.as_str() {
        types::MIRROR_INPUT => match env.body() {
            Ok(MirrorInput::Touch { action, .. }) => action == TouchAction::Up,
            Ok(MirrorInput::Mouse { buttons, dx, dy, .. }) => buttons == 0 && dx == 0.0 && dy == 0.0,
            Ok(MirrorInput::Gamepad { buttons, lx, ly, rx, ry, lt, rt }) => {
                buttons == 0 && [lx, ly, rx, ry] == [0; 4] && [lt, rt] == [0; 2]
            }
            _ => false,
        },
        types::POINTER_MOVE => {
            matches!(env.body(), Ok(PointerMove { dx: 0, dy: 0, buttons: 0, wheel: 0 }))
        }
        types::REMOTE_INPUT => {
            matches!(env.body(), Ok(RemoteInput::Button { action: ButtonAction::Up, .. }))
        }
        _ => false,
    }
}

impl State {
    /// Whether an administrator prompt or its code box is up on this phone. A
    /// PC that only asks for the code doesn't count: any paired one can.
    pub(crate) fn holds_input(&self) -> bool {
        let inner = lock(self);
        !inner.sessions.is_empty() || inner.enrolls.values().any(|e| e.opened)
    }

    /// Whether this phone turns `env` away for now: input from another device
    /// while it answers an administrator prompt, and showing its screen while
    /// it takes the code. What only lets go still goes through, so what was down
    /// when the prompt came doesn't stay down.
    pub(crate) fn refuses(&self, env: &Envelope) -> bool {
        if env.t == types::MIRROR_START {
            return lock(self).enrolls.values().any(|e| e.opened);
        }
        drives_this_phone(&env.t) && self.holds_input() && !only_lets_go(env)
    }

    pub(crate) fn on_peer_disconnected(&self, shared: &Shared, peer: &DeviceId) {
        let (ended, enrolling) = {
            let mut inner = lock(self);
            inner.pending.remove(peer);
            (inner.sessions.remove(peer), take_back_enroll(&mut inner, *peer, Instant::now()))
        };
        if let Some(live) = ended {
            shared.emit(NodeEvent::SecureDesktopEnded {
                device: *peer,
                session_id: live.session.session_id(),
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
        if !shared.is_phone() {
            shared.platform.secure_desktop_peer_gone(peer);
        }
    }
}

/// Handles `sd.*` messages on both phones and PCs.
pub(crate) async fn handle(shared: &Arc<Shared>, session: &Arc<Session>, env: &Envelope) -> Result<bool> {
    let peer = session.peer;
    if shared.is_phone() {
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

/// One task per live session that sends its records in order. If a send
/// fails, the session ends: nothing sent after it could arrive in order.
fn spawn_sender(
    shared: &Arc<Shared>,
    peer: DeviceId,
    session_id: [u8; 16],
) -> tokio::sync::mpsc::UnboundedSender<Envelope> {
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<Envelope>();
    let shared = Arc::clone(shared);
    tokio::spawn(async move {
        let mut failed = false;
        while let Some(env) = rx.recv().await {
            let sent = match shared.session(&peer) {
                Some(session) => session.send(env).await.is_ok(),
                None => false,
            };
            if !sent {
                failed = true;
                break;
            }
        }
        if failed {
            let removed = {
                let mut inner = lock(&shared.secure_desktop);
                if inner.sessions.get(&peer).is_some_and(|s| s.session.session_id() == session_id) {
                    inner.sessions.remove(&peer)
                } else {
                    None
                }
            };
            if removed.is_some() {
                shared.emit(NodeEvent::SecureDesktopEnded {
                    device: peer,
                    session_id,
                    reason: proto::REASON_DISCONNECTED.into(),
                });
            }
        }
    });
    tx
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
            // Without a fingerprint set up (any more) nobody could say Yes here:
            // the PC keeps its plain notice.
            if !shared.we_offer(INPUT_SECURE_DESKTOP) {
                send_end(session, hello.session_id, proto::REASON_NOT_ALLOWED).await;
                return Ok(true);
            }
            // One prompt at a time: the one that's shown isn't swapped for another
            // under the owner's finger. The second PC keeps its plain notice.
            let busy = lock(&shared.secure_desktop).sessions.keys().any(|pc| *pc != peer);
            if busy {
                send_end(session, hello.session_id, proto::REASON_BUSY).await;
                return Ok(true);
            }
            // Only a PC this phone enrolled with, through the code, has a pinned key.
            let Some(pinned) = shared.store.peer_secure_desktop_host_key(&peer)? else {
                send_end(session, hello.session_id, proto::REASON_NOT_ALLOWED).await;
                return Ok(true);
            };
            let (phone_session, join) = match PhoneSession::accept_host(
                shared.secret_key(),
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
                if inner.sessions.get(&peer).is_some_and(|s| s.session.session_id() == end.session_id) {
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
            on_enroll_start(shared, session, peer, start).await?;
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
                if inner.enrolls.get(&peer).is_some_and(|e| e.start.session == end.session) {
                    take_back_enroll(&mut inner, peer, Instant::now())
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

/// Ends a live session from the phone's side: tells the helper, then the app.
fn end_live(shared: &Arc<Shared>, peer: DeviceId, live: Live, reason: &str) {
    let session_id = live.session.session_id();
    let end = SdEnd { session_id, reason: reason.into() };
    if let Ok(env) = Envelope::new(types::SD_END, &end) {
        let _ = live.out.send(env);
    }
    shared.emit(NodeEvent::SecureDesktopEnded { device: peer, session_id, reason: reason.into() });
}

fn on_phone_packet(shared: &Arc<Shared>, peer: DeviceId, pkt: &SdPacket) {
    let now = Instant::now();
    let mut confirmed_now = None;
    let (payload, ended_previous) = {
        let mut inner = lock(&shared.secure_desktop);
        // A pending handshake becomes live with its first good record.
        if inner.pending.get(&peer).is_some_and(|p| p.session.session_id() == pkt.session_id) {
            let Some(mut pending) = inner.pending.remove(&peer) else { return };
            // Another PC's prompt came up during the handshake: that one stays.
            if inner.sessions.keys().any(|pc| *pc != peer) {
                return;
            }
            match pending.session.open(pkt, now) {
                Ok(payload) => {
                    let (w, h) = pending.session.dimensions();
                    let yes_to_sign = pending.session.yes_to_sign().to_vec();
                    confirmed_now = Some((pending.session.session_id(), w, h, yes_to_sign));
                    let sid = pending.session.session_id();
                    let live = Live { session: pending.session, out: spawn_sender(shared, peer, sid) };
                    let previous = inner.sessions.insert(peer, live);
                    (payload, previous)
                }
                // Its first record skipped a number: never live.
                Err(SecureDesktopError::Gap) => return,
                Err(e) => {
                    tracing::debug!(peer = %peer.short(), error = %e, "dropping sd.packet for a pending session");
                    inner.pending.insert(peer, pending);
                    return;
                }
            }
        } else {
            let Some(active) = inner.sessions.get_mut(&peer) else { return };
            if active.session.session_id() != pkt.session_id {
                return;
            }
            match active.session.open(pkt, now) {
                Ok(payload) => (payload, None),
                Err(SecureDesktopError::Gap) => {
                    // A record was dropped on the way: this session can't be trusted any more.
                    let Some(live) = inner.sessions.remove(&peer) else { return };
                    drop(inner);
                    tracing::warn!(peer = %peer.short(), "secure-desktop record missing; ending the session");
                    end_live(shared, peer, live, proto::REASON_OUT_OF_ORDER);
                    return;
                }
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
            session_id: previous.session.session_id(),
            reason: proto::REASON_DESKTOP_CLOSED.into(),
        });
    }
    if let Some((session_id, width, height, yes_to_sign)) = confirmed_now {
        shared.emit(NodeEvent::SecureDesktopActive { device: peer, session_id, width, height, yes_to_sign });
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
                if inner.sessions.get(&peer).is_some_and(|s| s.session.session_id() == pkt.session_id) {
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

/// Watches a live session: when the helper goes quiet the phone says so (and
/// sends no answer, see `PhoneSession::may_answer`), and while it's live the
/// phone pings so the helper keeps going.
fn spawn_watch(shared: Arc<Shared>, peer: DeviceId, session_id: [u8; 16]) {
    tokio::spawn(async move {
        let mut live = true;
        let mut last_ping = Instant::now();
        loop {
            tokio::time::sleep(WATCH_INTERVAL).await;
            let now = Instant::now();
            let stale = {
                let mut inner = lock(&shared.secure_desktop);
                let Some(active) =
                    inner.sessions.get_mut(&peer).filter(|s| s.session.session_id() == session_id)
                else {
                    return;
                };
                let stale = active.session.is_stale(now);
                if !stale
                    && now.duration_since(last_ping) >= PING_INTERVAL
                    && active.send_sealed(PhoneSession::seal_ping).is_ok()
                {
                    last_ping = now;
                }
                stale
            };
            if stale == live {
                live = !stale;
                shared.emit(NodeEvent::SecureDesktopLive { device: peer, session_id, live });
            }
        }
    });
}

async fn on_enroll_start(
    shared: &Arc<Shared>,
    session: &Arc<Session>,
    peer: DeviceId,
    start: SdEnrollStart,
) -> Result<()> {
    let now = Instant::now();
    if iroh::PublicKey::from_bytes(&start.host_key).is_err()
        || !shared.we_offer(INPUT_SECURE_DESKTOP)
        || !runs_windows(shared, &peer)
    {
        send_enroll_end(session, start.session, proto::REASON_NOT_ALLOWED).await;
        return Ok(());
    }
    let (retry, refused) = {
        let mut inner = lock(&shared.secure_desktop);
        let cooling = inner.cooldowns.get(&peer).and_then(|c| c.until).is_some_and(|until| now < until);
        if cooling {
            (None, None)
        } else {
            match start_decision(inner.enrolls.get(&peer)) {
                StartDecision::Fresh => {
                    inner.enrolls.insert(
                        peer,
                        Enrolling { start, phase: EnrollPhase::Asked, starts: 1, opened: false },
                    );
                    (Some(false), None)
                }
                // Same dialog, new code.
                StartDecision::Retry { starts } => {
                    let opened = inner.enrolls.get(&peer).is_some_and(|e| e.opened);
                    inner
                        .enrolls
                        .insert(peer, Enrolling { start, phase: EnrollPhase::Asked, starts, opened });
                    (Some(true), None)
                }
                StartDecision::Refuse => {
                    note_enroll_failure(&mut inner, peer, now);
                    (None, inner.enrolls.remove(&peer))
                }
            }
        }
    };
    let Some(retry) = retry else {
        send_enroll_end(session, start.session, proto::REASON_BUSY).await;
        if let Some(ended) = refused {
            send_enroll_end(session, ended.start.session, proto::REASON_BUSY).await;
            shared.emit(NodeEvent::SecureDesktopEnrollEnded {
                device: peer,
                enrolled: false,
                reason: proto::REASON_BUSY.into(),
            });
        }
        return Ok(());
    };
    let replaces_pin =
        shared.store.peer_secure_desktop_host_key(&peer)?.is_some_and(|pin| pin != start.host_key);
    shared.emit(NodeEvent::SecureDesktopEnrollAsk { device: peer, replaces_pin, retry });
    let shared = Arc::clone(shared);
    let id = start.session;
    tokio::spawn(async move {
        tokio::time::sleep(ENROLL_TIMEOUT).await;
        let removed = {
            let mut inner = lock(&shared.secure_desktop);
            if inner.enrolls.get(&peer).is_some_and(|e| e.start.session == id) {
                // A PC that keeps leaving the dialog up waits longer each time.
                note_enroll_failure(&mut inner, peer, Instant::now());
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
    Ok(())
}

/// Whether `peer` says it's a Windows PC: only there is such a prompt.
fn runs_windows(shared: &Shared, peer: &DeviceId) -> bool {
    shared.store.peer(peer).ok().flatten().is_some_and(|record| record.info.os == "windows")
}

fn note_enroll_failure(inner: &mut Inner, peer: DeviceId, now: Instant) {
    let cooldown = inner.cooldowns.entry(peer).or_default();
    cooldown.failures = cooldown.failures.saturating_add(1);
    cooldown.taken_back = 0;
    let wait = ENROLL_COOLDOWN.saturating_mul(1u32 << cooldown.failures.saturating_sub(1).min(7));
    cooldown.until = Some(now + wait.min(ENROLL_MAX_COOLDOWN));
}

/// `peer`'s ask goes away without this phone's owner having ended it. Now and then
/// that's nothing; a PC that keeps doing it waits like one that was turned down.
fn take_back_enroll(inner: &mut Inner, peer: DeviceId, now: Instant) -> Option<Enrolling> {
    let enrolling = inner.enrolls.remove(&peer)?;
    let cooldown = inner.cooldowns.entry(peer).or_default();
    cooldown.taken_back += 1;
    if cooldown.taken_back >= ENROLL_TAKEN_BACK {
        note_enroll_failure(inner, peer, now);
    }
    Some(enrolling)
}

/// Phone side: the owner opened the code box for `pc`. From here on nothing
/// drives this phone from elsewhere until it's closed ([`State::refuses`]), and
/// its screen stops showing on that PC.
pub(crate) async fn open_code(shared: &Arc<Shared>, pc: DeviceId) -> Result<()> {
    lock(&shared.secure_desktop).enrolls.get_mut(&pc).ok_or(Error::NotFound)?.opened = true;
    shared.end_mirror_sends(&pc);
    shared.stop_outgoing_mirrors(pc);
    Ok(())
}

/// Phone side: the user typed the PC's code in the dialog. `answer_key` is the
/// public half of a new key in this phone's keystore that signs its Yes.
pub(crate) async fn submit_code(
    shared: &Arc<Shared>,
    pc: DeviceId,
    typed: &str,
    answer_key: &[u8; proto::ANSWER_KEY_BYTES],
) -> Result<()> {
    let session = shared.session(&pc).ok_or(Error::Offline)?;
    let reply = {
        let mut inner = lock(&shared.secure_desktop);
        let enrolling = inner.enrolls.get_mut(&pc).ok_or(Error::NotFound)?;
        if !enrolling.opened || !enrolling.phase.accepts_code() {
            return Err(Error::NotFound);
        }
        let (enroll, reply) = EnrollPhone::start(shared.secret_key(), &enrolling.start, typed, answer_key)
            .map_err(|_| Error::Denied)?;
        enrolling.phase = EnrollPhase::Sent(Box::new(enroll));
        reply
    };
    session.send(Envelope::new(types::SD_ENROLL_PHONE, &reply)?).await
}

async fn on_enroll_host(
    shared: &Arc<Shared>,
    session: &Arc<Session>,
    peer: DeviceId,
    host: &SdEnrollHost,
) -> Result<()> {
    let enroll = {
        let mut inner = lock(&shared.secure_desktop);
        match inner.enrolls.get_mut(&peer) {
            Some(e) if e.start.session == host.session && matches!(e.phase, EnrollPhase::Sent(_)) => {
                match std::mem::replace(&mut e.phase, EnrollPhase::after_mismatch()) {
                    EnrollPhase::Sent(enroll) => Some(*enroll),
                    EnrollPhase::Asked | EnrollPhase::AwaitingRetry => None,
                }
            }
            _ => None,
        }
    };
    // One answer per share: whatever happens next, this share is spent.
    let Some(enroll) = enroll else { return Ok(()) };
    match enroll.finish(shared.secret_key(), host) {
        Ok((host_key, done)) => {
            shared.store.set_peer_secure_desktop_host_key(&peer, &host_key)?;
            {
                let mut inner = lock(&shared.secure_desktop);
                inner.enrolls.remove(&peer);
                inner.cooldowns.remove(&peer);
            }
            if let Ok(env) = Envelope::new(types::SD_ENROLL_DONE, &done) {
                let _ = session.send(env).await;
            }
            shared.emit(NodeEvent::SecureDesktopEnrollEnded {
                device: peer,
                enrolled: true,
                reason: String::new(),
            });
        }
        Err(SecureDesktopError::CodeMismatch) => {
            // The dialog stays up: the PC shows a fresh code and sends a new start.
            send_enroll_end(session, host.session, proto::REASON_CODE_MISMATCH).await;
        }
        Err(e) => {
            tracing::warn!(peer = %peer.short(), error = %e, "secure-desktop enrollment failed");
            lock(&shared.secure_desktop).enrolls.remove(&peer);
            send_enroll_end(session, host.session, proto::REASON_NOT_ALLOWED).await;
            shared.emit(NodeEvent::SecureDesktopEnrollEnded {
                device: peer,
                enrolled: false,
                reason: proto::REASON_NOT_ALLOWED.into(),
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

fn matching_live<'a>(inner: &'a mut Inner, pc: &DeviceId, session_id: &[u8; 16]) -> Result<&'a mut Live> {
    inner.sessions.get_mut(pc).filter(|s| s.session.session_id() == *session_id).ok_or(Error::NotFound)
}

/// Phone side: the owner's answer. `yes` holds the answer key's signature over
/// the bytes [`NodeEvent::SecureDesktopActive`] gave; without it it's a No.
pub(crate) async fn answer(
    shared: &Arc<Shared>,
    pc: DeviceId,
    session_id: [u8; 16],
    yes: Option<Vec<u8>>,
) -> Result<()> {
    shared.session(&pc).ok_or(Error::Offline)?;
    let mut inner = lock(&shared.secure_desktop);
    let now = Instant::now();
    matching_live(&mut inner, &pc, &session_id)?
        .send_sealed(|s| match yes {
            Some(sig) => s.seal_yes(sig, now),
            None => s.seal_no(now),
        })
        .map_err(|e| match e {
            SecureDesktopError::NoFrame | SecureDesktopError::Stale => Error::Denied,
            other => Error::Protocol(other.to_string()),
        })
}

/// Phone side: the user tapped Stop.
pub(crate) async fn stop(shared: &Arc<Shared>, pc: DeviceId, session_id: [u8; 16]) -> Result<()> {
    let live = {
        let mut inner = lock(&shared.secure_desktop);
        if inner.sessions.get(&pc).is_none_or(|s| s.session.session_id() != session_id) {
            return Ok(());
        }
        inner.sessions.remove(&pc)
    };
    if let Some(mut live) = live {
        let _ = live.send_sealed(PhoneSession::seal_close);
        end_live(shared, pc, live, proto::REASON_USER_STOPPED);
    }
    Ok(())
}

/// Phone side: the user cancelled the code dialog.
pub(crate) async fn cancel_enroll(shared: &Arc<Shared>, pc: DeviceId) -> Result<()> {
    let removed = {
        let mut inner = lock(&shared.secure_desktop);
        let removed = inner.enrolls.remove(&pc);
        if removed.is_some() {
            // A PC that keeps asking after a No waits longer each time.
            note_enroll_failure(&mut inner, pc, Instant::now());
        }
        removed
    };
    if let Some(enrolling) = removed {
        if let Some(session) = shared.session(&pc) {
            send_enroll_end(&session, enrolling.start.session, proto::REASON_CANCELLED).await;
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
    use ring::signature::{ECDSA_P256_SHA256_ASN1_SIGNING, EcdsaKeyPair, KeyPair};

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

    /// A phone's answer key, which on a real one needs the owner's finger for each use.
    struct Finger(EcdsaKeyPair);

    impl Finger {
        fn new() -> Self {
            let rng = SystemRandom::new();
            let pkcs8 = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, &rng).unwrap();
            let key = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, pkcs8.as_ref(), &rng);
            Self(key.unwrap())
        }

        fn public(&self) -> [u8; proto::ANSWER_KEY_BYTES] {
            self.0.public_key().as_ref().try_into().unwrap()
        }

        fn signs(&self, message: &[u8]) -> Vec<u8> {
            self.0.sign(&SystemRandom::new(), message).unwrap().as_ref().to_vec()
        }
    }

    /// An answer key where nothing is answered: the form of one is enough.
    const ANSWER_KEY: [u8; proto::ANSWER_KEY_BYTES] = [4; proto::ANSWER_KEY_BYTES];

    /// The phone with identity `key`, let in with `finger`'s key.
    fn let_in(key: [u8; 32], finger: &Finger) -> EnrolledPhone {
        EnrolledPhone { key, answer_key: finger.public() }
    }

    fn establish(
        host: &HostKeyPair,
        phone: &iroh::SecretKey,
        allowed: &[EnrolledPhone],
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
        host.note_sent(&pkt, now);
        assert_eq!(phone.open(&pkt, now).as_ref(), Ok(payload));
        pkt
    }

    /// A session with a picture on the phone, at `t0`.
    fn with_picture(byte: u8, finger: &Finger, t0: Instant) -> (HostSession, PhoneSession) {
        let (host, phone_sk, phone_pk) = keys(byte);
        let (mut h, mut p) = establish(&host, &phone_sk, &[let_in(phone_pk, finger)]);
        deliver(&mut h, &mut p, &frame(), t0);
        (h, p)
    }

    #[test]
    fn a_yes_with_the_owners_finger_counts_once() {
        let (finger, t0) = (Finger::new(), Instant::now());
        let (host, phone_sk, phone_pk) = keys(0x20);
        let (mut h, mut p) = establish(&host, &phone_sk, &[let_in(phone_pk, &finger)]);
        assert!(!h.answered() && !p.confirmed());
        assert_eq!(h.max_size(), 1280);
        // Nothing to answer before there's a picture.
        let sig = finger.signs(p.yes_to_sign());
        assert_eq!(p.seal_yes(sig.clone(), t0), Err(SecureDesktopError::NoFrame));
        deliver(&mut h, &mut p, &SdHostPayload::Tick, t0);
        assert_eq!(p.seal_no(t0), Err(SecureDesktopError::NoFrame));
        deliver(&mut h, &mut p, &frame(), t0);
        assert!(p.confirmed());

        let yes = p.seal_yes(sig.clone(), t0).unwrap();
        assert_eq!(h.open(&yes, t0), Ok(PhoneAction::Yes));
        assert!(h.answered());
        // The same record again, and the same signature in a new one.
        assert_eq!(h.open(&yes, t0), Err(SecureDesktopError::Replay));
        let again = p.seal_yes(sig, t0).unwrap();
        assert_eq!(h.open(&again, t0), Err(SecureDesktopError::AlreadyAnswered));
        let no = p.seal_no(t0).unwrap();
        assert_eq!(h.open(&no, t0), Err(SecureDesktopError::AlreadyAnswered));
    }

    #[test]
    fn no_needs_no_finger_and_ends_it_too() {
        let (finger, t0) = (Finger::new(), Instant::now());
        let (mut h, mut p) = with_picture(0x21, &finger, t0);
        let no = p.seal_no(t0).unwrap();
        assert_eq!(h.open(&no, t0), Ok(PhoneAction::No));
        let late = p.seal_yes(finger.signs(p.yes_to_sign()), t0).unwrap();
        assert_eq!(h.open(&late, t0), Err(SecureDesktopError::AlreadyAnswered));
        let close = p.seal_close().unwrap();
        assert_eq!(h.open(&close, t0), Ok(PhoneAction::Close));
    }

    #[test]
    fn a_yes_without_the_owners_finger_presses_nothing() {
        let (finger, t0) = (Finger::new(), Instant::now());
        let (mut h, mut p) = with_picture(0x22, &finger, t0);
        let phone_sk = keys(0x22).1;
        let right = finger.signs(p.yes_to_sign());
        // None at all doesn't even leave the phone.
        assert_eq!(p.seal_yes(Vec::new(), t0), Err(SecureDesktopError::InvalidMessage));
        let mut broken = right.clone();
        *broken.last_mut().unwrap() ^= 1;
        let bytes = p.yes_to_sign().to_vec();
        let wrong = [
            // A phone that was changed or rooted still has its normal key.
            phone_sk.sign(&bytes).to_bytes().to_vec(),
            // Another phone's finger, or another key on this one.
            Finger::new().signs(&bytes),
            // The right key, for something else.
            finger.signs(&bytes[..bytes.len() - 3]),
            finger.signs(b"yes"),
            broken,
        ];
        for sig in wrong {
            let yes = p.seal_yes(sig, t0).unwrap();
            assert_eq!(h.open(&yes, t0), Err(SecureDesktopError::InvalidSignature));
            assert!(!h.answered());
        }
        let yes = p.seal_yes(right, t0).unwrap();
        assert_eq!(h.open(&yes, t0), Ok(PhoneAction::Yes));
    }

    #[test]
    fn a_yes_to_one_prompt_is_none_to_the_next() {
        let (finger, t0) = (Finger::new(), Instant::now());
        let (_, first) = with_picture(0x23, &finger, t0);
        let old = finger.signs(first.yes_to_sign());
        // The same PC and phone, one prompt later: new random numbers.
        let (mut h, mut p) = with_picture(0x23, &finger, t0);
        let yes = p.seal_yes(old, t0).unwrap();
        assert_eq!(h.open(&yes, t0), Err(SecureDesktopError::InvalidSignature));
        // Both ends agree on what's signed.
        assert_eq!(h.yes_bytes, p.yes_to_sign());
    }

    #[test]
    fn each_phone_answers_with_its_own_key() {
        let (finger_a, finger_b, t0) = (Finger::new(), Finger::new(), Instant::now());
        let (host, phone_a, key_a) = keys(0x24);
        let phone_b = iroh::SecretKey::from_bytes(&[0x78; 32]);
        let allowed = [let_in(key_a, &finger_a), let_in(*phone_b.public().as_bytes(), &finger_b)];
        let (mut h, mut p) = establish(&host, &phone_a, &allowed);
        deliver(&mut h, &mut p, &frame(), t0);
        let yes = p.seal_yes(finger_b.signs(p.yes_to_sign()), t0).unwrap();
        assert_eq!(h.open(&yes, t0), Err(SecureDesktopError::InvalidSignature));
        let yes = p.seal_yes(finger_a.signs(p.yes_to_sign()), t0).unwrap();
        assert_eq!(h.open(&yes, t0), Ok(PhoneAction::Yes));
    }

    #[test]
    fn an_answer_held_back_by_the_relay_is_dropped() {
        let (finger, t0) = (Finger::new(), Instant::now());
        let (mut h, mut p) = with_picture(0x25, &finger, t0);
        let sig = finger.signs(p.yes_to_sign());
        let yes = p.seal_yes(sig.clone(), t0).unwrap();
        // The relay sits on it while the host keeps ticking, then delivers it.
        let mut now = t0;
        for _ in 0..4 {
            now += Duration::from_millis(proto::TICK_INTERVAL_MS);
            deliver(&mut h, &mut p, &SdHostPayload::Tick, now);
        }
        assert_eq!(h.open(&yes, now), Err(SecureDesktopError::Stale));
        assert!(!h.answered());
        // One in time still works.
        let yes = p.seal_yes(sig, now).unwrap();
        assert_eq!(h.open(&yes, now), Ok(PhoneAction::Yes));
    }

    #[test]
    fn the_phone_answers_nothing_once_the_helper_went_quiet() {
        let (finger, t0) = (Finger::new(), Instant::now());
        let (_, mut p) = with_picture(0x26, &finger, t0);
        let quiet = t0 + Duration::from_millis(proto::PHONE_STALE_MS + 1);
        assert!(p.is_stale(quiet));
        let sig = finger.signs(p.yes_to_sign());
        assert_eq!(p.seal_yes(sig, quiet), Err(SecureDesktopError::Stale));
        assert_eq!(p.seal_no(quiet), Err(SecureDesktopError::Stale));
    }

    #[test]
    fn a_let_in_phone_is_kept_with_both_its_keys() {
        let phone = let_in([7; 32], &Finger::new());
        assert_eq!(EnrolledPhone::from_bytes(&phone.to_bytes()), Some(phone));
        // An entry with only the phone's own key, or a broken one, lets nobody in.
        assert_eq!(EnrolledPhone::from_bytes(&phone.to_bytes()[..32]), None);
        assert_eq!(EnrolledPhone::from_bytes(&phone.to_bytes()[..96]), None);
        assert_eq!(EnrolledPhone::from_bytes(&[]), None);
        let empty = EnrolledPhone { answer_key: [0; 65], ..phone };
        assert_eq!(EnrolledPhone::from_bytes(&empty.to_bytes()), None);
    }

    #[test]
    fn only_an_enrolled_phone_with_a_good_signature_joins() {
        let (host, phone_a_sk, phone_a_pk) = keys(0x40);
        let phone_a = let_in(phone_a_pk, &Finger::new());
        let phone_b_sk = iroh::SecretKey::from_bytes(&[0x77; 32]);

        let (pending, hello) = HostPending::begin(&host, 1280, 720).unwrap();
        let (_, join_a) = PhoneSession::accept_host(&phone_a_sk, &host.public_bytes(), &hello, 0).unwrap();
        assert_eq!(pending.accept_phone(&join_a, &[]).unwrap_err(), SecureDesktopError::UntrustedPhone);

        let (pending, hello) = HostPending::begin(&host, 1280, 720).unwrap();
        let (_, join_b) = PhoneSession::accept_host(&phone_b_sk, &host.public_bytes(), &hello, 0).unwrap();
        assert_eq!(
            pending.accept_phone(&join_b, &[phone_a]).unwrap_err(),
            SecureDesktopError::UntrustedPhone
        );

        // The relay changing the asked-for size breaks the phone's signature.
        let (pending, hello) = HostPending::begin(&host, 1280, 720).unwrap();
        let (_, mut join) =
            PhoneSession::accept_host(&phone_a_sk, &host.public_bytes(), &hello, 640).unwrap();
        join.max_size = 1600;
        assert_eq!(
            pending.accept_phone(&join, &[phone_a]).unwrap_err(),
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
        let (mut h, mut p) = establish(&host, &phone_sk, &[let_in(phone_pk, &Finger::new())]);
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
        let (mut h, mut p) = establish(&host, &phone_sk, &[let_in(phone_pk, &Finger::new())]);
        let t0 = Instant::now();
        deliver(&mut h, &mut p, &frame(), t0);
        let ping = p.seal_ping().unwrap();
        assert_eq!(h.open(&ping, t0), Ok(PhoneAction::Ping));
        assert_eq!(h.open(&ping, t0), Err(SecureDesktopError::Replay));
        let zero = SdPacket { seq: 0, ..ping.clone() };
        assert_eq!(h.open(&zero, t0), Err(SecureDesktopError::InvalidMessage));

        // A forged record (right number, wrong bytes) neither moves the counter
        // nor ends anything.
        let c = p.seal_no(t0).unwrap();
        let mut forged = c.clone();
        forged.ciphertext[0] ^= 0xFF;
        assert_eq!(h.open(&forged, t0), Err(SecureDesktopError::DecryptFailed));
        let mut far = c.clone();
        far.seq = 99;
        assert_eq!(h.open(&far, t0), Err(SecureDesktopError::DecryptFailed));
        assert!(h.open(&c, t0).is_ok());

        // A host record reflected back fails authentication.
        let mut reflected = h.seal(&SdHostPayload::Tick).unwrap();
        reflected.seq = 500;
        assert_eq!(h.open(&reflected, t0), Err(SecureDesktopError::DecryptFailed));

        let (mut h2, _) = establish(&host, &phone_sk, &[let_in(phone_pk, &Finger::new())]);
        assert_eq!(h2.open(&ping, t0), Err(SecureDesktopError::SessionMismatch));
        let retagged = SdPacket { session_id: h2.session_id(), ..ping };
        assert_eq!(h2.open(&retagged, t0), Err(SecureDesktopError::DecryptFailed));
    }

    #[test]
    fn a_dropped_record_is_a_gap_in_both_directions() {
        let (host, phone_sk, phone_pk) = keys(0x61);
        let (mut h, mut p) = establish(&host, &phone_sk, &[let_in(phone_pk, &Finger::new())]);
        let t0 = Instant::now();
        deliver(&mut h, &mut p, &frame(), t0);
        // Phone to host: the relay drops a ping and passes the answer after it.
        let _dropped = p.seal_ping().unwrap();
        let no = p.seal_no(t0).unwrap();
        assert_eq!(h.open(&no, t0), Err(SecureDesktopError::Gap));
        // Host to phone: the relay drops a frame and passes the tick after it.
        let f = h.seal(&frame()).unwrap();
        h.note_sent(&f, t0);
        let tick = h.seal(&SdHostPayload::Tick).unwrap();
        h.note_sent(&tick, t0);
        assert_eq!(p.open(&tick, t0), Err(SecureDesktopError::Gap));
    }

    /// The PC's step and the phone, with the user typing `typed` on the phone
    /// (the PC's own code when `None`).
    /// What the phone made of the PC's answer, and what the PC waits with.
    type Enrolled = (SdResult<([u8; 32], SdEnrollDone)>, EnrollAwaitDone, [u8; 32], EnrolledPhone);

    fn enroll(byte: u8, typed: Option<&str>) -> Enrolled {
        let (host, phone_sk, phone_pk) = keys(byte);
        let (pc, start) = EnrollHost::begin(&host).unwrap();
        let code = typed.map_or_else(|| pc.code().to_owned(), str::to_owned);
        let let_in = let_in(phone_pk, &Finger::new());
        let (phone, share) = EnrollPhone::start(&phone_sk, &start, &code, &let_in.answer_key).unwrap();
        let (await_done, reply) = pc.accept_share(&share, &phone_pk).unwrap().respond(&host).unwrap();
        (phone.finish(&phone_sk, &reply), await_done, host.public_bytes(), let_in)
    }

    #[test]
    fn enrollment_with_the_pcs_code_typed_on_the_phone_pins_both_keys() {
        let (phone_result, await_done, host_pk, let_in) = enroll(0x80, None);
        let (pinned, done) = phone_result.expect("phone accepts");
        assert_eq!(pinned, host_pk);
        assert_eq!(await_done.verify(&done), Ok(let_in), "with the key that signs its Yes");
    }

    #[test]
    fn a_mistyped_code_pins_and_enrolls_nothing() {
        let (phone_result, await_done, _, _) = enroll(0x81, Some("000000"));
        assert_eq!(phone_result.unwrap_err(), SecureDesktopError::CodeMismatch);
        let fake = SdEnrollDone { session: [0; 16], confirm: [0; 32], sig: [0; 64] };
        assert!(await_done.verify(&fake).is_err());
    }

    #[test]
    fn the_setup_step_takes_one_share_and_only_from_the_device() {
        let (host, phone_sk, phone_pk) = keys(0x82);
        let malware = iroh::SecretKey::from_bytes(&[0x99; 32]);
        let (pc, start) = EnrollHost::begin(&host).unwrap();
        let code = pc.code().to_owned();
        // A share from another key is refused and the step keeps waiting...
        let (_, wrong_key) = EnrollPhone::start(&malware, &start, "123456", &ANSWER_KEY).unwrap();
        let (pc, reason) = pc.accept_share(&wrong_key, &phone_pk).unwrap_err();
        assert_eq!(reason, SecureDesktopError::UntrustedPhone);
        // ...so is one for another session or a broken share...
        let (_, other) = EnrollPhone::start(
            &phone_sk,
            &SdEnrollStart { session: [7; 16], ..start },
            "123456",
            &ANSWER_KEY,
        )
        .unwrap();
        let (pc, reason) = pc.accept_share(&other, &phone_pk).unwrap_err();
        assert_eq!(reason, SecureDesktopError::SessionMismatch);
        let (_, good) = EnrollPhone::start(&phone_sk, &start, &code, &ANSWER_KEY).unwrap();
        let (pc, reason) = pc.accept_share(&SdEnrollPhone { share: [0; 32], ..good }, &phone_pk).unwrap_err();
        assert_eq!(reason, SecureDesktopError::InvalidMessage);
        let no_key = SdEnrollPhone { answer_key: [0; 65], ..good };
        let (pc, reason) = pc.accept_share(&no_key, &phone_pk).unwrap_err();
        assert_eq!(reason, SecureDesktopError::InvalidMessage);
        // ...and the first good one is the only one: what comes next has no
        // way in (the step is now an EnrollWithShare, which can only answer).
        let (phone, share) = EnrollPhone::start(&phone_sk, &start, &code, &ANSWER_KEY).unwrap();
        let with_share = pc.accept_share(&share, &phone_pk).unwrap();
        let (await_done, reply) = with_share.respond(&host).unwrap();
        let (_, done) = phone.finish(&phone_sk, &reply).unwrap();
        assert_eq!(await_done.verify(&done), Ok(EnrolledPhone { key: phone_pk, answer_key: ANSWER_KEY }));
    }

    #[test]
    fn a_relay_guessing_as_the_phone_gets_one_try_and_its_done_is_refused() {
        // The relay started the step for its own key (it controls the device
        // argument) but can't see the code on the private desktop.
        let (host, _, _) = keys(0x83);
        let malware = iroh::SecretKey::from_bytes(&[0x98; 32]);
        let malware_key = *malware.public().as_bytes();
        let (pc, start) = EnrollHost::begin(&host).unwrap();
        let guess = if pc.code() == "000000" { "000001" } else { "000000" };
        let (fake, share) = EnrollPhone::start(&malware, &start, guess, &ANSWER_KEY).unwrap();
        let (await_done, reply) = pc.accept_share(&share, &malware_key).unwrap().respond(&host).unwrap();
        // Its own check fails, so it can't produce a confirmation the PC takes.
        assert_eq!(fake.finish(&malware, &reply).unwrap_err(), SecureDesktopError::CodeMismatch);
        let forged = SdEnrollDone { session: start.session, confirm: [1; 32], sig: [1; 64] };
        assert_eq!(await_done.verify(&forged), Err(SecureDesktopError::CodeMismatch));
    }

    #[test]
    fn a_relay_swapping_the_host_key_toward_the_phone_is_caught() {
        let (host, phone_sk, phone_pk) = keys(0x84);
        let attacker_host = HostKeyPair::from_seed(&[0x97; 32]);
        let (pc, start) = EnrollHost::begin(&host).unwrap();
        let code = pc.code().to_owned();
        let swapped = SdEnrollStart { host_key: attacker_host.public_bytes(), ..start };
        let (phone, share) = EnrollPhone::start(&phone_sk, &swapped, &code, &ANSWER_KEY).unwrap();
        let (_, reply) = pc.accept_share(&share, &phone_pk).unwrap().respond(&host).unwrap();
        assert_eq!(phone.finish(&phone_sk, &reply).unwrap_err(), SecureDesktopError::CodeMismatch);
    }

    #[test]
    fn a_relay_swapping_the_answer_key_is_caught() {
        // It would let the relay's own key say Yes for this phone.
        let (host, phone_sk, phone_pk) = keys(0x86);
        let (pc, start) = EnrollHost::begin(&host).unwrap();
        let code = pc.code().to_owned();
        let (phone, share) = EnrollPhone::start(&phone_sk, &start, &code, &ANSWER_KEY).unwrap();
        let swapped = SdEnrollPhone { answer_key: Finger::new().public(), ..share };
        let (await_done, reply) = pc.accept_share(&swapped, &phone_pk).unwrap().respond(&host).unwrap();
        assert_eq!(phone.finish(&phone_sk, &reply).unwrap_err(), SecureDesktopError::CodeMismatch);
        let forged = SdEnrollDone { session: start.session, confirm: reply.confirm, sig: [1; 64] };
        assert_eq!(await_done.verify(&forged), Err(SecureDesktopError::CodeMismatch));
    }

    #[test]
    fn the_phone_refuses_a_code_that_isnt_six_digits() {
        let (host, phone_sk, _) = keys(0x85);
        let (_, start) = EnrollHost::begin(&host).unwrap();
        assert_eq!(
            EnrollPhone::start(&phone_sk, &start, "12345", &ANSWER_KEY).unwrap_err(),
            SecureDesktopError::InvalidMessage
        );
        assert!(EnrollPhone::start(&phone_sk, &start, "123 456", &ANSWER_KEY).is_ok());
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

    fn enrolling(phase: EnrollPhase, starts: u32) -> Enrolling {
        Enrolling {
            start: SdEnrollStart { session: [1; 16], host_key: [2; 32] },
            phase,
            starts,
            opened: false,
        }
    }

    fn touch(action: TouchAction) -> Envelope {
        Envelope::new(types::MIRROR_INPUT, &MirrorInput::Touch { action, x: 0.5, y: 0.5, pointer: 0 })
            .unwrap()
    }

    fn button(action: ButtonAction) -> RemoteInput {
        RemoteInput::Button { button: nectarlink_protocol::messages::MouseButton::Left, action }
    }

    fn mouse(buttons: u8, dy: f32) -> Envelope {
        let mouse = MirrorInput::Mouse { x: 0.5, y: 0.5, buttons, dx: 0.0, dy, away: false };
        Envelope::new(types::MIRROR_INPUT, &mouse).unwrap()
    }

    #[test]
    fn nothing_drives_the_phone_while_it_takes_the_code() {
        let state = State::default();
        let inputs = [
            touch(TouchAction::Down),
            touch(TouchAction::Move),
            mouse(1, 0.0),
            mouse(0, 1.0),
            Envelope::new(types::MIRROR_INPUT, &MirrorInput::Key { key: "enter".into() }).unwrap(),
            Envelope::empty(types::POINTER_ENTER),
            Envelope::new(types::POINTER_MOVE, &PointerMove { dx: 0, dy: 0, buttons: 1, wheel: 0 }).unwrap(),
            Envelope::new(types::POINTER_MOVE, &PointerMove { dx: 1, dy: 0, buttons: 0, wheel: 0 }).unwrap(),
            Envelope::new(types::REMOTE_INPUT, &button(ButtonAction::Down)).unwrap(),
            Envelope::empty(types::REMOTE_INPUT),
        ];
        let start = Envelope::empty(types::MIRROR_START);
        assert!(!state.holds_input());
        assert!(inputs.iter().all(|env| !state.refuses(env)) && !state.refuses(&start));

        let pc = DeviceId([9; 32]);
        lock(&state).enrolls.insert(pc, enrolling(EnrollPhase::Asked, 1));
        // A PC asked, and any paired one can: nothing changes until the owner opens the box.
        assert!(!state.holds_input());
        assert!(inputs.iter().all(|env| !state.refuses(env)) && !state.refuses(&start));
        lock(&state).enrolls.get_mut(&pc).unwrap().opened = true;
        assert!(state.holds_input());
        for env in &inputs {
            assert!(state.refuses(env), "{}", env.t);
        }
        assert!(state.refuses(&start), "nor does its screen show elsewhere");
        // A finger or button already down may lift, and what isn't input goes on.
        assert!(!state.refuses(&touch(TouchAction::Up)) && !state.refuses(&mouse(0, 0.0)));
        let pad = MirrorInput::Gamepad { buttons: 0, lx: 0, ly: 0, rx: 0, ry: 0, lt: 0, rt: 0 };
        for let_go in [
            Envelope::new(types::MIRROR_INPUT, &pad).unwrap(),
            Envelope::new(types::POINTER_MOVE, &PointerMove { dx: 0, dy: 0, buttons: 0, wheel: 0 }).unwrap(),
            Envelope::new(types::REMOTE_INPUT, &button(ButtonAction::Up)).unwrap(),
        ] {
            assert!(!state.refuses(&let_go), "{}", let_go.t);
        }
        for t in
            [types::PING, types::POINTER_LEAVE, types::MIRROR_STOP, types::SD_PACKET, types::SD_ENROLL_HOST]
        {
            assert!(!state.refuses(&Envelope::empty(t)), "{t}");
        }

        lock(&state).enrolls.clear();
        assert!(!state.holds_input() && !state.refuses(&inputs[0]));
    }

    #[test]
    fn nothing_drives_the_phone_while_a_prompt_is_up() {
        let state = State::default();
        let (host_key, phone_key, public) = keys(3);
        let (_host, phone) = establish(&host_key, &phone_key, &[let_in(public, &Finger::new())]);
        let (out, _kept) = tokio::sync::mpsc::unbounded_channel();
        lock(&state).sessions.insert(DeviceId([9; 32]), Live { session: phone, out });
        assert!(state.refuses(&touch(TouchAction::Down)));
        assert!(state.refuses(&Envelope::empty(types::POINTER_ENTER)));
        assert!(!state.refuses(&Envelope::empty(types::MIRROR_START)), "the picture itself isn't a secret");
    }

    #[test]
    fn a_pc_gets_a_fresh_code_only_after_a_mismatch_and_at_most_three() {
        assert_eq!(start_decision(None), StartDecision::Fresh);
        // After a mismatch: the PC's next code.
        assert_eq!(
            start_decision(Some(&enrolling(EnrollPhase::AwaitingRetry, 1))),
            StartDecision::Retry { starts: 2 }
        );
        // A start that replaces a code nobody refused: a PC keeping the dialog up.
        assert_eq!(start_decision(Some(&enrolling(EnrollPhase::Asked, 1))), StartDecision::Refuse);
        // More codes than one approval allows.
        assert_eq!(
            start_decision(Some(&enrolling(EnrollPhase::AwaitingRetry, proto::ENROLL_MAX_CODES))),
            StartDecision::Refuse
        );
    }

    #[test]
    fn after_a_mismatch_the_spent_code_takes_no_typing() {
        let phase = EnrollPhase::after_mismatch();
        assert!(!phase.accepts_code(), "waits for the PC's new start");
        assert!(EnrollPhase::Asked.accepts_code());
    }

    #[test]
    fn asks_a_pc_keeps_taking_back_count_as_failed() {
        let mut inner = Inner::default();
        let peer = DeviceId([1; 32]);
        let t0 = Instant::now();
        assert!(take_back_enroll(&mut inner, peer, t0).is_none());
        assert!(inner.cooldowns.is_empty(), "nothing was asked");
        let take_back = |inner: &mut Inner| {
            inner.enrolls.insert(peer, enrolling(EnrollPhase::Asked, 1));
            assert!(take_back_enroll(inner, peer, t0).is_some());
            inner.cooldowns[&peer].until
        };
        // Someone at the PC who cancels and starts again doesn't wait.
        assert_eq!(take_back(&mut inner), None);
        assert_eq!(take_back(&mut inner), None);
        assert_eq!(take_back(&mut inner), Some(t0 + ENROLL_COOLDOWN));
        // Counted from there anew, and longer the next time.
        assert_eq!(take_back(&mut inner), Some(t0 + ENROLL_COOLDOWN));
        assert_eq!(take_back(&mut inner), Some(t0 + ENROLL_COOLDOWN));
        assert_eq!(take_back(&mut inner), Some(t0 + ENROLL_COOLDOWN * 2));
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
