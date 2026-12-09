// SPDX-License-Identifier: MPL-2.0
//! End-to-end authenticated Windows secure-desktop (`winsta0\Winlogon`) channel.
//!
//! When a Windows PC shows a UAC prompt or the lock screen, a short-lived helper
//! running as `SYSTEM` communicates directly with the paired phone using the
//! cryptographic state machine in this module. The user-mode desktop app only
//! relays opaque envelopes between the local named pipe and the iroh session and
//! cannot forge, replay, inspect, or tamper with either screen frames or input.

use std::{
    collections::HashMap,
    fmt,
    sync::{Arc, Mutex},
};

pub use nectarlink_protocol::messages::{
    SdEnd, SdHostHello, SdHostKey, SdHostPayload, SdInput, SdPacket, SdPhoneHello, SdPhonePayload,
    SecureDesktopKind, secure_desktop as proto,
};
use nectarlink_protocol::{DeviceId, Envelope, messages::types};
use ring::{
    aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey},
    agreement::{self, EphemeralPrivateKey, UnparsedPublicKey, X25519},
    constant_time::verify_slices_are_equal,
    hkdf,
    rand::{SecureRandom, SystemRandom},
};

use crate::{Error, NodeEvent, Result, node::Shared, session::Session};

/// Capability ID announced by devices that speak the `sd.*` secure-desktop protocol.
pub const INPUT_SECURE_DESKTOP: &str = proto::CAP;

/// Failure during secure-desktop handshake, key verification, or record processing.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SecureDesktopError {
    #[error("cryptographic operation failed")]
    Crypto,
    #[error("invalid secure-desktop message")]
    InvalidMessage,
    #[error("host secure-desktop key does not match the pinned key")]
    KeyMismatch,
    #[error("phone key is not allowed for secure-desktop control")]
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
}

/// Generates a fresh 32-byte Ed25519 seed for the Windows SYSTEM host key.
pub fn generate_host_seed() -> std::result::Result<[u8; 32], SecureDesktopError> {
    let rng = SystemRandom::new();
    let mut seed = [0u8; 32];
    rng.fill(&mut seed).map_err(|_| SecureDesktopError::Crypto)?;
    Ok(seed)
}

/// Long-lived Ed25519 signing key held only in SYSTEM/Administrators-only HKLM storage.
pub struct HostKeyPair {
    secret: iroh::SecretKey,
}

impl fmt::Debug for HostKeyPair {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HostKeyPair").finish_non_exhaustive()
    }
}

impl HostKeyPair {
    /// Restores the host keypair from its 32-byte seed.
    pub fn from_seed(seed: &[u8; 32]) -> Self {
        Self { secret: iroh::SecretKey::from_bytes(seed) }
    }

    /// The 32-byte raw Ed25519 public key (`pk_sys`).
    pub fn public_bytes(&self) -> [u8; 32] {
        *self.secret.public().as_bytes()
    }

    /// Signs a binding statement tying this host key to an allowed `phone_key` (`sd.key`).
    pub fn sign_bind(&self, phone_key: &[u8; 32]) -> SdHostKey {
        let host_key = self.public_bytes();
        let transcript = proto::bind_transcript(&host_key, phone_key);
        let sig = self.secret.sign(&transcript);
        SdHostKey { host_key, bind_sig: sig.to_bytes() }
    }
}

/// Verifies an `sd.key` binding statement for `phone_key`.
pub fn verify_host_bind(
    key: &SdHostKey,
    phone_key: &[u8; 32],
) -> std::result::Result<(), SecureDesktopError> {
    let pk = iroh::PublicKey::from_bytes(&key.host_key).map_err(|_| SecureDesktopError::InvalidSignature)?;
    let sig = iroh::Signature::from_bytes(&key.bind_sig);
    let transcript = proto::bind_transcript(&key.host_key, phone_key);
    pk.verify(&transcript, &sig).map_err(|_| SecureDesktopError::InvalidSignature)
}

fn derive_session_keys(
    shared_secret: &[u8],
    transcript_hash: &[u8; 32],
) -> std::result::Result<(LessSafeKey, LessSafeKey), SecureDesktopError> {
    if verify_slices_are_equal(shared_secret, &[0u8; 32]).is_ok() {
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
    let h2p = UnboundKey::new(&AES_256_GCM, &h2p_bytes)
        .map(LessSafeKey::new)
        .map_err(|_| SecureDesktopError::Crypto)?;
    let p2h = UnboundKey::new(&AES_256_GCM, &p2h_bytes)
        .map(LessSafeKey::new)
        .map_err(|_| SecureDesktopError::Crypto)?;
    h2p_bytes.fill(0);
    p2h_bytes.fill(0);
    Ok((h2p, p2h))
}

fn normalize_max_size(want_video: bool, max_size: u32) -> u32 {
    if !want_video {
        return 0;
    }
    if max_size == 0 {
        proto::DEFAULT_FRAME_SIDE
    } else {
        max_size.clamp(proto::MIN_FRAME_SIDE, proto::MAX_FRAME_SIDE)
    }
}

/// Host-side half-open handshake held by the Windows SYSTEM helper until a
/// valid `SdPhoneHello` from an allowlisted phone arrives.
pub struct HostPending {
    hello: SdHostHello,
    eph_sk: EphemeralPrivateKey,
}

impl fmt::Debug for HostPending {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HostPending")
            .field("kind", &self.hello.kind)
            .field("width", &self.hello.width)
            .field("height", &self.hello.height)
            .finish_non_exhaustive()
    }
}

impl HostPending {
    /// Generates a fresh session ID, nonce, and ephemeral X25519 keypair, and
    /// signs `SdHostHello` with the SYSTEM host key.
    pub fn begin(
        host_key: &HostKeyPair,
        kind: SecureDesktopKind,
        width: u32,
        height: u32,
    ) -> std::result::Result<(Self, SdHostHello), SecureDesktopError> {
        if width == 0 || width > 16_384 || height == 0 || height > 16_384 {
            return Err(SecureDesktopError::InvalidMessage);
        }
        let rng = SystemRandom::new();
        let mut session_id = [0u8; 16];
        let mut nonce_h = [0u8; 32];
        rng.fill(&mut session_id).map_err(|_| SecureDesktopError::Crypto)?;
        rng.fill(&mut nonce_h).map_err(|_| SecureDesktopError::Crypto)?;
        let eph_sk = EphemeralPrivateKey::generate(&X25519, &rng).map_err(|_| SecureDesktopError::Crypto)?;
        let eph_pk = eph_sk.compute_public_key().map_err(|_| SecureDesktopError::Crypto)?;
        let eph_pk_h: [u8; 32] = eph_pk.as_ref().try_into().map_err(|_| SecureDesktopError::Crypto)?;

        let mut hello = SdHostHello {
            session_id,
            kind,
            width,
            height,
            host_key: host_key.public_bytes(),
            nonce_h,
            eph_pk_h,
            sig_h: [0u8; 64],
        };
        hello.sig_h = host_key.secret.sign(&hello.host_transcript()).to_bytes();
        Ok((Self { hello, eph_sk }, hello))
    }

    pub fn session_id(&self) -> [u8; 16] {
        self.hello.session_id
    }

    /// Verifies the phone's `SdPhoneHello` against the HKLM-backed allowlist of
    /// 32-byte Ed25519 phone public keys and derives the session AEAD keys.
    pub fn accept_phone(
        self,
        join: &SdPhoneHello,
        allowed_phones: &[[u8; 32]],
    ) -> std::result::Result<HostSession, SecureDesktopError> {
        if !join.is_valid() {
            return Err(SecureDesktopError::InvalidMessage);
        }
        if verify_slices_are_equal(&join.session_id, &self.hello.session_id).is_err() {
            return Err(SecureDesktopError::SessionMismatch);
        }
        if !allowed_phones.iter().any(|allowed| verify_slices_are_equal(allowed, &join.phone_key).is_ok()) {
            return Err(SecureDesktopError::UntrustedPhone);
        }

        let phone_pk =
            iroh::PublicKey::from_bytes(&join.phone_key).map_err(|_| SecureDesktopError::InvalidSignature)?;
        let sig = iroh::Signature::from_bytes(&join.sig_p);
        let t_full = proto::full_transcript_hash(
            &self.hello,
            &join.phone_key,
            &join.nonce_p,
            &join.eph_pk_p,
            join.want_video,
            join.max_size,
        );
        phone_pk
            .verify(&proto::phone_signing_bytes(&t_full), &sig)
            .map_err(|_| SecureDesktopError::InvalidSignature)?;

        let peer_pub = UnparsedPublicKey::new(&X25519, &join.eph_pk_p);
        let (send_key, recv_key) =
            agreement::agree_ephemeral(self.eph_sk, &peer_pub, |shared| derive_session_keys(shared, &t_full))
                .map_err(|_| SecureDesktopError::Crypto)??;

        Ok(HostSession {
            session_id: self.hello.session_id,
            phone_key: join.phone_key,
            want_video: join.want_video,
            max_size: normalize_max_size(join.want_video, join.max_size),
            send_key,
            recv_key,
            next_send_seq: 1,
            last_recv_seq: 0,
            granted: false,
        })
    }
}

/// Established host-side session held by the Windows SYSTEM helper.
pub struct HostSession {
    session_id: [u8; 16],
    phone_key: [u8; 32],
    want_video: bool,
    max_size: u32,
    send_key: LessSafeKey,
    recv_key: LessSafeKey,
    next_send_seq: u64,
    last_recv_seq: u64,
    granted: bool,
}

impl fmt::Debug for HostSession {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HostSession")
            .field("granted", &self.granted)
            .field("want_video", &self.want_video)
            .field("max_size", &self.max_size)
            .field("next_send_seq", &self.next_send_seq)
            .field("last_recv_seq", &self.last_recv_seq)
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

    pub fn want_video(&self) -> bool {
        self.want_video
    }

    pub fn max_size(&self) -> u32 {
        self.max_size
    }

    /// Encrypts a host payload (`Frame` or `Closed`) for the phone.
    pub fn encrypt(&mut self, payload: &SdHostPayload) -> std::result::Result<SdPacket, SecureDesktopError> {
        if !payload.is_valid() {
            return Err(SecureDesktopError::InvalidMessage);
        }
        if self.next_send_seq == 0 {
            return Err(SecureDesktopError::SequenceExhausted);
        }
        let seq = self.next_send_seq;
        self.next_send_seq = self.next_send_seq.checked_add(1).unwrap_or(0);

        let mut buf = payload.to_cbor();
        let nonce = Nonce::assume_unique_for_key(proto::record_nonce(proto::DIR_H2P, seq));
        let aad = Aad::from(proto::record_aad(proto::DIR_H2P, &self.session_id, seq));
        self.send_key
            .seal_in_place_append_tag(nonce, aad, &mut buf)
            .map_err(|_| SecureDesktopError::Crypto)?;

        Ok(SdPacket { session_id: self.session_id, seq, ciphertext: buf })
    }

    /// Decrypts, authenticates, replay-checks, and policy-checks one phone record.
    ///
    /// `SdPhonePayload::Input` is rejected with [`SecureDesktopError::NotGranted`]
    /// until an authenticated `SdPhonePayload::Grant` has been processed.
    pub fn decrypt(&mut self, packet: &SdPacket) -> std::result::Result<SdPhonePayload, SecureDesktopError> {
        if !packet.is_valid() {
            return Err(SecureDesktopError::InvalidMessage);
        }
        if verify_slices_are_equal(&packet.session_id, &self.session_id).is_err() {
            return Err(SecureDesktopError::SessionMismatch);
        }
        if packet.seq <= self.last_recv_seq {
            return Err(SecureDesktopError::Replay);
        }

        let mut buf = packet.ciphertext.clone();
        let nonce = Nonce::assume_unique_for_key(proto::record_nonce(proto::DIR_P2H, packet.seq));
        let aad = Aad::from(proto::record_aad(proto::DIR_P2H, &self.session_id, packet.seq));
        let plain = self
            .recv_key
            .open_in_place(nonce, aad, &mut buf)
            .map_err(|_| SecureDesktopError::DecryptFailed)?;

        // Advance only after AEAD verification succeeded so untrusted garbage
        // cannot poison the sequence counter, and so any rejected pre-grant
        // packet from the phone cannot be replayed later after a grant.
        self.last_recv_seq = packet.seq;

        let payload = SdPhonePayload::from_cbor(plain).map_err(|_| SecureDesktopError::InvalidMessage)?;
        if !payload.is_valid() {
            return Err(SecureDesktopError::InvalidMessage);
        }

        match &payload {
            SdPhonePayload::Grant => {
                self.granted = true;
            }
            SdPhonePayload::Input { .. } if !self.granted => {
                return Err(SecureDesktopError::NotGranted);
            }
            SdPhonePayload::Video { want_video, max_size } => {
                self.want_video = *want_video;
                self.max_size = normalize_max_size(*want_video, *max_size);
            }
            SdPhonePayload::Input { .. } | SdPhonePayload::Ping | SdPhonePayload::Close => {}
        }
        Ok(payload)
    }
}

/// Established phone-side session held by `nectarlink-core` while a Windows
/// secure desktop is active on a paired PC.
pub struct PhoneSession {
    session_id: [u8; 16],
    kind: SecureDesktopKind,
    width: u32,
    height: u32,
    send_key: LessSafeKey,
    recv_key: LessSafeKey,
    next_send_seq: u64,
    last_recv_seq: u64,
    armed: bool,
}

impl fmt::Debug for PhoneSession {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PhoneSession")
            .field("kind", &self.kind)
            .field("width", &self.width)
            .field("height", &self.height)
            .field("armed", &self.armed)
            .field("next_send_seq", &self.next_send_seq)
            .field("last_recv_seq", &self.last_recv_seq)
            .finish_non_exhaustive()
    }
}

impl PhoneSession {
    /// Verifies `SdHostHello` against the phone's pinned SYSTEM key for this PC,
    /// performs X25519 key agreement, and signs `SdPhoneHello` with the phone's
    /// identity key. Sessions always begin unarmed (`armed() == false`).
    pub fn accept_host(
        phone_secret: &iroh::SecretKey,
        pinned_host_key: &[u8; 32],
        hello: &SdHostHello,
        want_video: bool,
        max_size: u32,
    ) -> std::result::Result<(Self, SdPhoneHello), SecureDesktopError> {
        if !hello.is_valid() {
            return Err(SecureDesktopError::InvalidMessage);
        }
        if verify_slices_are_equal(&hello.host_key, pinned_host_key).is_err() {
            return Err(SecureDesktopError::KeyMismatch);
        }
        let host_pk =
            iroh::PublicKey::from_bytes(&hello.host_key).map_err(|_| SecureDesktopError::InvalidSignature)?;
        let host_sig = iroh::Signature::from_bytes(&hello.sig_h);
        host_pk
            .verify(&hello.host_transcript(), &host_sig)
            .map_err(|_| SecureDesktopError::InvalidSignature)?;

        let max_size = normalize_max_size(want_video, max_size);
        let rng = SystemRandom::new();
        let mut nonce_p = [0u8; 32];
        rng.fill(&mut nonce_p).map_err(|_| SecureDesktopError::Crypto)?;
        let eph_sk = EphemeralPrivateKey::generate(&X25519, &rng).map_err(|_| SecureDesktopError::Crypto)?;
        let eph_pk = eph_sk.compute_public_key().map_err(|_| SecureDesktopError::Crypto)?;
        let eph_pk_p: [u8; 32] = eph_pk.as_ref().try_into().map_err(|_| SecureDesktopError::Crypto)?;

        let phone_key = *phone_secret.public().as_bytes();
        let t_full =
            proto::full_transcript_hash(hello, &phone_key, &nonce_p, &eph_pk_p, want_video, max_size);
        let sig_p = phone_secret.sign(&proto::phone_signing_bytes(&t_full)).to_bytes();

        let peer_pub = UnparsedPublicKey::new(&X25519, &hello.eph_pk_h);
        let (recv_key, send_key) =
            agreement::agree_ephemeral(eph_sk, &peer_pub, |shared| derive_session_keys(shared, &t_full))
                .map_err(|_| SecureDesktopError::Crypto)??;

        let join = SdPhoneHello {
            session_id: hello.session_id,
            phone_key,
            nonce_p,
            eph_pk_p,
            want_video,
            max_size,
            sig_p,
        };
        let session = PhoneSession {
            session_id: hello.session_id,
            kind: hello.kind,
            width: hello.width,
            height: hello.height,
            send_key,
            recv_key,
            next_send_seq: 1,
            last_recv_seq: 0,
            armed: false,
        };
        Ok((session, join))
    }

    pub fn session_id(&self) -> [u8; 16] {
        self.session_id
    }

    pub fn kind(&self) -> SecureDesktopKind {
        self.kind
    }

    pub fn dimensions(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    pub fn armed(&self) -> bool {
        self.armed
    }

    fn encrypt_payload(
        &mut self,
        payload: &SdPhonePayload,
    ) -> std::result::Result<SdPacket, SecureDesktopError> {
        if !payload.is_valid() {
            return Err(SecureDesktopError::InvalidMessage);
        }
        if self.next_send_seq == 0 {
            return Err(SecureDesktopError::SequenceExhausted);
        }
        let seq = self.next_send_seq;
        self.next_send_seq = self.next_send_seq.checked_add(1).unwrap_or(0);

        let mut buf = payload.to_cbor();
        let nonce = Nonce::assume_unique_for_key(proto::record_nonce(proto::DIR_P2H, seq));
        let aad = Aad::from(proto::record_aad(proto::DIR_P2H, &self.session_id, seq));
        self.send_key
            .seal_in_place_append_tag(nonce, aad, &mut buf)
            .map_err(|_| SecureDesktopError::Crypto)?;

        Ok(SdPacket { session_id: self.session_id, seq, ciphertext: buf })
    }

    /// Arms this session after an explicit user tap on "Allow control" and
    /// produces the encrypted `Grant` record.
    pub fn arm(&mut self) -> std::result::Result<SdPacket, SecureDesktopError> {
        let pkt = self.encrypt_payload(&SdPhonePayload::Grant)?;
        self.armed = true;
        Ok(pkt)
    }

    /// Encrypts one input action. Refuses while unarmed.
    pub fn encrypt_input(&mut self, input: SdInput) -> std::result::Result<SdPacket, SecureDesktopError> {
        if !self.armed {
            return Err(SecureDesktopError::NotGranted);
        }
        self.encrypt_payload(&SdPhonePayload::Input { input })
    }

    /// Requests live JPEG frames on or off for this session.
    pub fn encrypt_video(
        &mut self,
        want_video: bool,
        max_size: u32,
    ) -> std::result::Result<SdPacket, SecureDesktopError> {
        let max_size = normalize_max_size(want_video, max_size);
        self.encrypt_payload(&SdPhonePayload::Video { want_video, max_size })
    }

    /// Encrypts a keep-alive ping.
    pub fn encrypt_ping(&mut self) -> std::result::Result<SdPacket, SecureDesktopError> {
        self.encrypt_payload(&SdPhonePayload::Ping)
    }

    /// Encrypts a graceful stop request.
    pub fn encrypt_close(&mut self) -> std::result::Result<SdPacket, SecureDesktopError> {
        self.armed = false;
        self.encrypt_payload(&SdPhonePayload::Close)
    }

    /// Decrypts, authenticates, and replay-checks one host record (`Frame` or `Closed`).
    pub fn decrypt(&mut self, packet: &SdPacket) -> std::result::Result<SdHostPayload, SecureDesktopError> {
        if !packet.is_valid() {
            return Err(SecureDesktopError::InvalidMessage);
        }
        if verify_slices_are_equal(&packet.session_id, &self.session_id).is_err() {
            return Err(SecureDesktopError::SessionMismatch);
        }
        if packet.seq <= self.last_recv_seq {
            return Err(SecureDesktopError::Replay);
        }

        let mut buf = packet.ciphertext.clone();
        let nonce = Nonce::assume_unique_for_key(proto::record_nonce(proto::DIR_H2P, packet.seq));
        let aad = Aad::from(proto::record_aad(proto::DIR_H2P, &self.session_id, packet.seq));
        let plain = self
            .recv_key
            .open_in_place(nonce, aad, &mut buf)
            .map_err(|_| SecureDesktopError::DecryptFailed)?;

        self.last_recv_seq = packet.seq;

        let payload = SdHostPayload::from_cbor(plain).map_err(|_| SecureDesktopError::InvalidMessage)?;
        if !payload.is_valid() {
            return Err(SecureDesktopError::InvalidMessage);
        }
        Ok(payload)
    }
}

/// Per-node runtime state for the phone side of secure-desktop sessions.
#[derive(Debug, Default)]
pub(crate) struct State {
    inner: Mutex<Inner>,
}

#[derive(Debug, Default)]
struct Inner {
    sessions: HashMap<DeviceId, PhoneSession>,
    video_pref: HashMap<DeviceId, (bool, u32)>,
    pending_keys: HashMap<DeviceId, [u8; 32]>,
}

impl State {
    pub(crate) fn on_peer_disconnected(&self, shared: &Shared, peer: &DeviceId) {
        let ended = self.inner.lock().unwrap_or_else(|e| e.into_inner()).sessions.remove(peer);
        if let Some(session) = ended {
            shared.emit(NodeEvent::SecureDesktopEnded {
                device: *peer,
                session_id: session.session_id(),
                reason: proto::REASON_DISCONNECTED.to_owned(),
            });
        }
        if !shared.is_mobile() {
            shared.platform.secure_desktop_peer_disconnected(peer);
        }
    }

    pub(crate) fn on_peer_forgotten(&self, shared: &Shared, peer: &DeviceId) {
        let ended = {
            let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            inner.video_pref.remove(peer);
            inner.pending_keys.remove(peer);
            inner.sessions.remove(peer)
        };
        if let Some(session) = ended {
            shared.emit(NodeEvent::SecureDesktopEnded {
                device: *peer,
                session_id: session.session_id(),
                reason: proto::REASON_DISCONNECTED.to_owned(),
            });
        }
        if !shared.is_mobile() {
            shared.platform.secure_desktop_peer_disconnected(peer);
        }
    }
}

/// Handles incoming `sd.*` control-stream messages on both phone and desktop.
pub(crate) async fn handle(shared: &Arc<Shared>, session: &Arc<Session>, env: &Envelope) -> Result<bool> {
    let peer = session.peer;
    if shared.is_mobile() {
        handle_on_phone(shared, session, peer, env).await
    } else {
        handle_on_desktop(shared, peer, env)
    }
}

async fn handle_on_phone(
    shared: &Arc<Shared>,
    session: &Arc<Session>,
    peer: DeviceId,
    env: &Envelope,
) -> Result<bool> {
    match env.t.as_str() {
        types::SD_KEY => {
            let Ok(body) = env.body::<SdHostKey>() else {
                return Ok(true);
            };
            if verify_host_bind(&body, shared.id.as_bytes()).is_err() {
                tracing::warn!(%peer, "ignoring sd.key with invalid host binding signature");
                return Ok(true);
            }
            match shared.store.peer_secure_desktop_host_key(&peer)? {
                None => {
                    shared.store.set_peer_secure_desktop_host_key(&peer, &body.host_key)?;
                    shared
                        .secure_desktop
                        .inner
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .pending_keys
                        .remove(&peer);
                }
                Some(existing) if verify_slices_are_equal(&existing, &body.host_key).is_ok() => {
                    shared
                        .secure_desktop
                        .inner
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .pending_keys
                        .remove(&peer);
                }
                Some(_) => {
                    shared
                        .secure_desktop
                        .inner
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .pending_keys
                        .insert(peer, body.host_key);
                    shared.emit(NodeEvent::SecureDesktopKeyChanged { device: peer, host_key: body.host_key });
                }
            }
            Ok(true)
        }
        types::SD_HELLO => {
            let Ok(hello) = env.body::<SdHostHello>() else {
                return Ok(true);
            };
            if !hello.is_valid() {
                return Ok(true);
            }
            let Some(pinned) = shared.store.peer_secure_desktop_host_key(&peer)? else {
                tracing::warn!(%peer, "rejecting sd.hello: no pinned host secure-desktop key");
                let end = SdEnd { session_id: hello.session_id, reason: proto::REASON_KEY_MISMATCH.into() };
                if let Ok(reply) = Envelope::new(types::SD_END, &end) {
                    let _ = session.send(reply).await;
                }
                return Ok(true);
            };
            let (want_video, max_size) = shared
                .secure_desktop
                .inner
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .video_pref
                .get(&peer)
                .copied()
                .unwrap_or((false, 0));

            let (phone_session, join) =
                match PhoneSession::accept_host(shared.secret(), &pinned, &hello, want_video, max_size) {
                    Ok(pair) => pair,
                    Err(e) => {
                        tracing::warn!(%peer, error = %e, "rejecting sd.hello");
                        let reason = match e {
                            SecureDesktopError::KeyMismatch | SecureDesktopError::InvalidSignature => {
                                proto::REASON_KEY_MISMATCH
                            }
                            _ => proto::REASON_NOT_ALLOWED,
                        };
                        let end = SdEnd { session_id: hello.session_id, reason: reason.into() };
                        if let Ok(reply) = Envelope::new(types::SD_END, &end) {
                            let _ = session.send(reply).await;
                        }
                        return Ok(true);
                    }
                };

            let previous = shared
                .secure_desktop
                .inner
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .sessions
                .insert(peer, phone_session);
            if let Some(prev) = previous {
                shared.emit(NodeEvent::SecureDesktopEnded {
                    device: peer,
                    session_id: prev.session_id(),
                    reason: proto::REASON_DESKTOP_CLOSED.into(),
                });
            }
            if let Ok(reply) = Envelope::new(types::SD_JOIN, &join) {
                let _ = session.send(reply).await;
            }
            shared.emit(NodeEvent::SecureDesktopActive {
                device: peer,
                session_id: hello.session_id,
                kind: hello.kind,
                width: hello.width,
                height: hello.height,
            });
            Ok(true)
        }
        types::SD_PACKET => {
            let Ok(pkt) = env.body::<SdPacket>() else {
                return Ok(true);
            };
            let decrypted = {
                let mut inner = shared.secure_desktop.inner.lock().unwrap_or_else(|e| e.into_inner());
                let Some(active) = inner.sessions.get_mut(&peer) else {
                    return Ok(true);
                };
                match active.decrypt(&pkt) {
                    Ok(payload) => {
                        if matches!(payload, SdHostPayload::Closed { .. }) {
                            inner.sessions.remove(&peer);
                        }
                        Some(payload)
                    }
                    Err(e) => {
                        tracing::debug!(%peer, error = %e, "dropping invalid sd.packet");
                        None
                    }
                }
            };
            match decrypted {
                Some(SdHostPayload::Frame { width, height, jpeg }) => {
                    shared.emit(NodeEvent::SecureDesktopFrame {
                        device: peer,
                        session_id: pkt.session_id,
                        width,
                        height,
                        jpeg,
                    });
                }
                Some(SdHostPayload::Closed { reason }) => {
                    shared.emit(NodeEvent::SecureDesktopEnded {
                        device: peer,
                        session_id: pkt.session_id,
                        reason,
                    });
                }
                None => {}
            }
            Ok(true)
        }
        types::SD_END => {
            let Ok(end) = env.body::<SdEnd>() else {
                return Ok(true);
            };
            if !end.is_valid() {
                return Ok(true);
            }
            let removed = {
                let mut inner = shared.secure_desktop.inner.lock().unwrap_or_else(|e| e.into_inner());
                let matches = inner
                    .sessions
                    .get(&peer)
                    .is_some_and(|s| verify_slices_are_equal(&s.session_id(), &end.session_id).is_ok());
                if matches { inner.sessions.remove(&peer) } else { None }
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
        _ => Ok(false),
    }
}

fn handle_on_desktop(shared: &Arc<Shared>, peer: DeviceId, env: &Envelope) -> Result<bool> {
    if !matches!(env.t.as_str(), types::SD_JOIN | types::SD_PACKET | types::SD_END) {
        return Ok(false);
    }
    // User-mode policy gate (defense in depth; the SYSTEM helper independently
    // enforces HKLM allowlist + cryptographic signatures + Grant).
    if !shared.we_offer(INPUT_SECURE_DESKTOP) || !shared.toggle_on(&peer, crate::remote::TOGGLE) {
        return Ok(true);
    }
    match env.t.as_str() {
        types::SD_JOIN => {
            if let Ok(join) = env.body::<SdPhoneHello>()
                && join.is_valid()
            {
                shared.platform.secure_desktop_join(&peer, join);
            }
        }
        types::SD_PACKET => {
            if let Ok(pkt) = env.body::<SdPacket>()
                && pkt.is_valid()
            {
                shared.platform.secure_desktop_packet(&peer, pkt);
            }
        }
        types::SD_END => {
            if let Ok(end) = env.body::<SdEnd>()
                && end.is_valid()
            {
                shared.platform.secure_desktop_end(&peer, end);
            }
        }
        _ => {}
    }
    Ok(true)
}

/// Phone side: records whether the user is currently viewing `pc`'s screen so
/// the SYSTEM helper sends live JPEG snapshots when a secure desktop is active.
pub(crate) async fn set_video_wanted(
    shared: &Arc<Shared>,
    pc: DeviceId,
    want_video: bool,
    max_size: u32,
) -> Result<()> {
    let max_size = normalize_max_size(want_video, max_size);
    let packet = {
        let mut inner = shared.secure_desktop.inner.lock().unwrap_or_else(|e| e.into_inner());
        if want_video {
            inner.video_pref.insert(pc, (true, max_size));
        } else {
            inner.video_pref.remove(&pc);
        }
        inner.sessions.get_mut(&pc).and_then(|s| s.encrypt_video(want_video, max_size).ok())
    };
    if let Some(pkt) = packet
        && let Some(session) = shared.session(&pc)
    {
        let _ = session.send(Envelope::new(types::SD_PACKET, &pkt)?).await;
    }
    Ok(())
}

/// Phone side: user explicitly tapped "Allow control" for the active secure-desktop session.
pub(crate) async fn arm(shared: &Arc<Shared>, pc: DeviceId, session_id: [u8; 16]) -> Result<()> {
    let pkt = {
        let mut inner = shared.secure_desktop.inner.lock().unwrap_or_else(|e| e.into_inner());
        let active = inner.sessions.get_mut(&pc).ok_or(Error::NotFound)?;
        if verify_slices_are_equal(&active.session_id(), &session_id).is_err() {
            return Err(Error::NotFound);
        }
        active.arm().map_err(|e| Error::Protocol(e.to_string()))?
    };
    let session = shared.session(&pc).ok_or(Error::Offline)?;
    session.send(Envelope::new(types::SD_PACKET, &pkt)?).await
}

/// Phone side: sends one encrypted input action on an armed secure-desktop session.
pub(crate) async fn send_input(
    shared: &Arc<Shared>,
    pc: DeviceId,
    session_id: [u8; 16],
    input: SdInput,
) -> Result<()> {
    if !input.is_valid() {
        return Err(Error::Protocol("invalid secure-desktop input".into()));
    }
    let pkt = {
        let mut inner = shared.secure_desktop.inner.lock().unwrap_or_else(|e| e.into_inner());
        let active = inner.sessions.get_mut(&pc).ok_or(Error::NotFound)?;
        if verify_slices_are_equal(&active.session_id(), &session_id).is_err() {
            return Err(Error::NotFound);
        }
        active.encrypt_input(input).map_err(|e| match e {
            SecureDesktopError::NotGranted => Error::Denied,
            other => Error::Protocol(other.to_string()),
        })?
    };
    let session = shared.session(&pc).ok_or(Error::Offline)?;
    session.send(Envelope::new(types::SD_PACKET, &pkt)?).await
}

/// Phone side: user tapped "Stop"; sends encrypted `Close`, clears local state, and sends `sd.end`.
pub(crate) async fn stop(shared: &Arc<Shared>, pc: DeviceId, session_id: [u8; 16]) -> Result<()> {
    let close_pkt = {
        let mut inner = shared.secure_desktop.inner.lock().unwrap_or_else(|e| e.into_inner());
        let matches = inner
            .sessions
            .get(&pc)
            .is_some_and(|s| verify_slices_are_equal(&s.session_id(), &session_id).is_ok());
        if !matches {
            return Ok(());
        }
        inner.sessions.remove(&pc).and_then(|mut s| s.encrypt_close().ok())
    };
    if let Some(session) = shared.session(&pc) {
        if let Some(pkt) = close_pkt {
            let _ = session.send(Envelope::new(types::SD_PACKET, &pkt)?).await;
        }
        let end = SdEnd { session_id, reason: proto::REASON_USER_STOPPED.into() };
        let _ = session.send(Envelope::new(types::SD_END, &end)?).await;
    }
    shared.emit(NodeEvent::SecureDesktopEnded {
        device: pc,
        session_id,
        reason: proto::REASON_USER_STOPPED.into(),
    });
    Ok(())
}

/// Phone side: accepts a changed host secure-desktop key after user confirmation.
pub(crate) fn accept_host_key(shared: &Arc<Shared>, pc: DeviceId, host_key: [u8; 32]) -> Result<()> {
    let expected = {
        let mut inner = shared.secure_desktop.inner.lock().unwrap_or_else(|e| e.into_inner());
        let matches = inner
            .pending_keys
            .get(&pc)
            .is_some_and(|pending| verify_slices_are_equal(pending, &host_key).is_ok());
        if matches { inner.pending_keys.remove(&pc) } else { None }
    };
    let Some(confirmed) = expected else {
        return Err(Error::NotFound);
    };
    shared.store.set_peer_secure_desktop_host_key(&pc, &confirmed)
}

/// PC side: sends `sd.key` to a connected paired phone.
pub(crate) async fn send_host_key(shared: &Arc<Shared>, peer: DeviceId, key: SdHostKey) -> Result<()> {
    let session = shared.session(&peer).ok_or(Error::Offline)?;
    session.send(Envelope::new(types::SD_KEY, &key)?).await
}

/// PC side: relays an `sd.hello` from the SYSTEM helper to a connected paired phone.
pub(crate) async fn send_host_hello(shared: &Arc<Shared>, peer: DeviceId, hello: SdHostHello) -> Result<()> {
    let session = shared.session(&peer).ok_or(Error::Offline)?;
    session.send(Envelope::new(types::SD_HELLO, &hello)?).await
}

/// PC side: relays an `sd.packet` from the SYSTEM helper to a connected paired phone.
pub(crate) async fn send_packet(shared: &Arc<Shared>, peer: DeviceId, packet: SdPacket) -> Result<()> {
    let session = shared.session(&peer).ok_or(Error::Offline)?;
    session.send(Envelope::new(types::SD_PACKET, &packet)?).await
}

/// PC side: relays an `sd.end` from the SYSTEM helper to a connected paired phone.
pub(crate) async fn send_end(shared: &Arc<Shared>, peer: DeviceId, end: SdEnd) -> Result<()> {
    let session = shared.session(&peer).ok_or(Error::Offline)?;
    session.send(Envelope::new(types::SD_END, &end)?).await
}

#[cfg(test)]
mod tests {
    use nectarlink_protocol::messages::{ButtonAction, KeyMod, MouseButton};

    use super::*;

    fn test_jpeg() -> Vec<u8> {
        vec![0xFF, 0xD8, 0xFF, 0xC0, 0x00, 0x0B, 8, 0x00, 0x64, 0x00, 0xC8, 1, 1, 0x11, 0, 0xFF, 0xD9]
    }

    fn keypair(byte: u8) -> (HostKeyPair, iroh::SecretKey, [u8; 32]) {
        let host = HostKeyPair::from_seed(&[byte; 32]);
        let phone = iroh::SecretKey::from_bytes(&[byte.wrapping_add(1); 32]);
        let phone_pub = *phone.public().as_bytes();
        (host, phone, phone_pub)
    }

    fn establish(
        host_key: &HostKeyPair,
        phone_secret: &iroh::SecretKey,
        allowed: &[[u8; 32]],
        want_video: bool,
    ) -> (HostSession, PhoneSession) {
        let (pending, hello) =
            HostPending::begin(host_key, SecureDesktopKind::Prompt, 1920, 1080).expect("begin");
        let (phone_sess, join) =
            PhoneSession::accept_host(phone_secret, &host_key.public_bytes(), &hello, want_video, 1280)
                .expect("accept_host");
        let host_sess = pending.accept_phone(&join, allowed).expect("accept_phone");
        (host_sess, phone_sess)
    }

    #[test]
    fn host_bind_signature_verifies_only_for_intended_phone() {
        let (host, _, phone_a) = keypair(0x10);
        let phone_b = *iroh::SecretKey::from_bytes(&[0x99; 32]).public().as_bytes();

        let bind = host.sign_bind(&phone_a);
        assert_eq!(verify_host_bind(&bind, &phone_a), Ok(()));
        assert_eq!(verify_host_bind(&bind, &phone_b), Err(SecureDesktopError::InvalidSignature));

        let mut tampered = bind;
        tampered.bind_sig[0] ^= 0x01;
        assert_eq!(verify_host_bind(&tampered, &phone_a), Err(SecureDesktopError::InvalidSignature));
    }

    #[test]
    fn full_handshake_frames_grant_and_input_round_trip() {
        let (host, phone_sk, phone_pk) = keypair(0x20);
        let (mut host_sess, mut phone_sess) = establish(&host, &phone_sk, &[phone_pk], true);

        assert!(!host_sess.granted());
        assert!(!phone_sess.armed());
        assert!(host_sess.want_video());
        assert_eq!(host_sess.max_size(), 1280);

        // Host can send encrypted frames while phone is still unarmed.
        let frame = SdHostPayload::Frame { width: 200, height: 100, jpeg: test_jpeg() };
        let frame_pkt = host_sess.encrypt(&frame).expect("encrypt frame");
        assert_eq!(phone_sess.decrypt(&frame_pkt), Ok(frame));

        // Phone cannot send input before arming.
        assert_eq!(
            phone_sess
                .encrypt_input(SdInput::Button { button: MouseButton::Left, action: ButtonAction::Click }),
            Err(SecureDesktopError::NotGranted)
        );

        // User taps "Allow control" -> Grant unlocks input on both sides.
        let grant_pkt = phone_sess.arm().expect("arm");
        assert!(phone_sess.armed());
        assert_eq!(host_sess.decrypt(&grant_pkt), Ok(SdPhonePayload::Grant));
        assert!(host_sess.granted());

        let click = SdInput::MoveAbs { x: 0.42, y: 0.65 };
        let click_pkt = phone_sess.encrypt_input(click.clone()).expect("encrypt input");
        assert_eq!(host_sess.decrypt(&click_pkt), Ok(SdPhonePayload::Input { input: click }));

        let close_pkt = phone_sess.encrypt_close().expect("close");
        assert!(!phone_sess.armed());
        assert_eq!(host_sess.decrypt(&close_pkt), Ok(SdPhonePayload::Close));
    }

    #[test]
    fn host_rejects_input_before_grant_and_forbids_later_replay() {
        let (host, phone_sk, phone_pk) = keypair(0x30);
        let (mut host_sess, mut phone_sess) = establish(&host, &phone_sk, &[phone_pk], false);

        // Craft an authenticated-by-phone Input record before any Grant (seq 1).
        let input = SdInput::Key { key: "enter".into(), mods: vec![] };
        let pre_grant_pkt =
            phone_sess.encrypt_payload(&SdPhonePayload::Input { input }).expect("craft pre-grant input");
        assert_eq!(host_sess.decrypt(&pre_grant_pkt), Err(SecureDesktopError::NotGranted));
        assert!(!host_sess.granted());

        // Even after a legitimate Grant (seq 2), replaying seq 1 is rejected as Replay.
        let grant_pkt = phone_sess.arm().expect("arm");
        assert_eq!(host_sess.decrypt(&grant_pkt), Ok(SdPhonePayload::Grant));
        assert_eq!(host_sess.decrypt(&pre_grant_pkt), Err(SecureDesktopError::Replay));
    }

    #[test]
    fn rejects_setting_off_unpaired_or_other_paired_phone() {
        let (host, phone_a_sk, phone_a_pk) = keypair(0x40);
        let phone_b_sk = iroh::SecretKey::from_bytes(&[0x77; 32]);

        // Setting OFF for everyone (empty allowlist).
        let (pending, hello) = HostPending::begin(&host, SecureDesktopKind::Prompt, 1280, 720).unwrap();
        let (_, join_a) =
            PhoneSession::accept_host(&phone_a_sk, &host.public_bytes(), &hello, false, 0).unwrap();
        assert_eq!(pending.accept_phone(&join_a, &[]).unwrap_err(), SecureDesktopError::UntrustedPhone);

        // Phone A is allowed, but different paired phone B (with setting OFF) tries to join.
        let (pending, hello) = HostPending::begin(&host, SecureDesktopKind::Prompt, 1280, 720).unwrap();
        let (_, join_b) =
            PhoneSession::accept_host(&phone_b_sk, &host.public_bytes(), &hello, false, 0).unwrap();
        assert_eq!(
            pending.accept_phone(&join_b, &[phone_a_pk]).unwrap_err(),
            SecureDesktopError::UntrustedPhone
        );
    }

    #[test]
    fn rejects_wrong_host_key_and_tampered_signatures() {
        let (host, phone_sk, phone_pk) = keypair(0x50);
        let other_host = HostKeyPair::from_seed(&[0x55; 32]);

        let (pending, hello) = HostPending::begin(&host, SecureDesktopKind::Lock, 1920, 1080).unwrap();

        // Wrong pinned host key (e.g. user-mode attacker generating its own keypair).
        assert_eq!(
            PhoneSession::accept_host(&phone_sk, &other_host.public_bytes(), &hello, true, 1280).unwrap_err(),
            SecureDesktopError::KeyMismatch
        );

        // Tampered host signature or field.
        let mut bad_hello = hello;
        bad_hello.width = 1921;
        assert_eq!(
            PhoneSession::accept_host(&phone_sk, &host.public_bytes(), &bad_hello, true, 1280).unwrap_err(),
            SecureDesktopError::InvalidSignature
        );

        // Tampered phone hello field (user-mode relay trying to change want_video or forge sig).
        let (_, mut join) =
            PhoneSession::accept_host(&phone_sk, &host.public_bytes(), &hello, false, 0).unwrap();
        join.want_video = true;
        join.max_size = 1280;
        assert_eq!(
            pending.accept_phone(&join, &[phone_pk]).unwrap_err(),
            SecureDesktopError::InvalidSignature
        );
    }

    #[test]
    fn replay_direction_confusion_cross_session_and_tampering_are_rejected() {
        let (host, phone_sk, phone_pk) = keypair(0x60);
        let (mut host_sess, mut phone_sess) = establish(&host, &phone_sk, &[phone_pk], true);

        let grant = phone_sess.arm().unwrap();
        assert_eq!(host_sess.decrypt(&grant), Ok(SdPhonePayload::Grant));

        // Same sequence replay.
        assert_eq!(host_sess.decrypt(&grant), Err(SecureDesktopError::Replay));

        // Sequence zero is invalid.
        let mut zero_seq = grant.clone();
        zero_seq.seq = 0;
        assert_eq!(host_sess.decrypt(&zero_seq), Err(SecureDesktopError::InvalidMessage));

        // Send two inputs: seq 2 and seq 3.
        let pkt2 = phone_sess.encrypt_input(SdInput::MoveRel { dx: 5.0, dy: -2.0 }).unwrap();
        let pkt3 = phone_sess.encrypt_input(SdInput::MoveRel { dx: 1.0, dy: 1.0 }).unwrap();
        assert!(host_sess.decrypt(&pkt3).is_ok());
        // Lower sequence number after seq 3 is rejected.
        assert_eq!(host_sess.decrypt(&pkt2), Err(SecureDesktopError::Replay));

        // Tampered ciphertext is rejected AND does not advance last_recv_seq (no counter poisoning).
        let pkt4 = phone_sess.encrypt_input(SdInput::Key { key: "tab".into(), mods: vec![] }).unwrap();
        let mut forged = pkt4.clone();
        forged.seq = 99;
        forged.ciphertext[0] ^= 0xFF;
        assert_eq!(host_sess.decrypt(&forged), Err(SecureDesktopError::DecryptFailed));
        // Legitimate seq 4 still succeeds after the rejected seq 99 forgery!
        assert!(host_sess.decrypt(&pkt4).is_ok());

        // Direction confusion: reflecting host packet back to host fails AEAD.
        let host_pkt = host_sess.encrypt(&SdHostPayload::Closed { reason: "done".into() }).unwrap();
        let mut reflected = host_pkt;
        reflected.seq = 10;
        assert_eq!(host_sess.decrypt(&reflected), Err(SecureDesktopError::DecryptFailed));

        // Cross-session replay: a packet from session 1 fails in session 2.
        let (mut host_sess2, _) = establish(&host, &phone_sk, &[phone_pk], true);
        assert_eq!(host_sess2.decrypt(&grant), Err(SecureDesktopError::SessionMismatch));
        let mut retagged = grant;
        retagged.session_id = host_sess2.session_id();
        assert_eq!(host_sess2.decrypt(&retagged), Err(SecureDesktopError::DecryptFailed));
    }

    #[test]
    fn disallowed_keys_cannot_be_sent() {
        let (host, phone_sk, phone_pk) = keypair(0x70);
        let (_, mut phone_sess) = establish(&host, &phone_sk, &[phone_pk], false);
        let _ = phone_sess.arm().unwrap();

        assert_eq!(
            phone_sess.encrypt_input(SdInput::Key { key: "win".into(), mods: vec![] }),
            Err(SecureDesktopError::InvalidMessage)
        );
        assert_eq!(
            phone_sess.encrypt_input(SdInput::Key { key: "l".into(), mods: vec![KeyMod::Win] }),
            Err(SecureDesktopError::InvalidMessage)
        );
        assert_eq!(
            phone_sess
                .encrypt_input(SdInput::Key { key: "delete".into(), mods: vec![KeyMod::Ctrl, KeyMod::Alt] }),
            Err(SecureDesktopError::InvalidMessage)
        );
    }
}
