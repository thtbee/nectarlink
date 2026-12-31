// SPDX-License-Identifier: MPL-2.0

use super::*;
use serde::{Deserialize, Serialize};

/// Phone control of Windows UAC consent prompts (`winsta0\Winlogon`) over an
/// end-to-end authenticated channel between a SYSTEM helper on the PC and the
/// paired phone. The PC's desktop app only relays these messages and can't
/// read, forge, replay, drop or reorder them unnoticed. The state machines
/// and the threat model are in `nectarlink_core::secure_desktop`.
pub mod secure_desktop {
    use sha2::{Digest, Sha256};

    use super::SdHostHello;

    /// Both sides speak `sd.*`. A phone always offers it; a Windows PC offers it
    /// only while a phone is enrolled for the signed-in account.
    pub const CAP: &str = "input.secure_desktop";
    /// Protocol version inside signed transcripts.
    pub const VERSION: u8 = 1;
    /// Largest ciphertext in one [`super::SdPacket`] (a JPEG frame plus the AEAD tag).
    pub const MAX_CIPHERTEXT_BYTES: usize = 300 * 1024;
    /// Largest JPEG in one [`super::SdHostPayload::Frame`].
    pub const MAX_FRAME_JPEG_BYTES: usize = 256 * 1024;
    /// Largest frame side in pixels, asked for and received.
    pub const MAX_FRAME_SIDE: u32 = 1600;
    /// Smallest frame side a phone may ask for.
    pub const MIN_FRAME_SIDE: u32 = 320;
    /// Frame side a phone asks for by default.
    pub const DEFAULT_FRAME_SIDE: u32 = 1280;
    /// Largest reason string in [`super::SdEnd`], [`super::SdEnrollEnd`] and `Closed`.
    pub const MAX_REASON_BYTES: usize = 64;
    /// Digits in the enrollment code the PC shows and the user types on the phone.
    pub const ENROLL_CODE_DIGITS: usize = 6;
    /// Codes one enrollment may show (each takes one guess): a fresh one after
    /// each mismatch, so a typo doesn't cost another Windows prompt.
    pub const ENROLL_MAX_CODES: u32 = 3;

    /// The host sends an authenticated record (a frame or a tick) at least this often.
    pub const TICK_INTERVAL_MS: u64 = 500;
    /// The host resends the picture at least this often, changed or not.
    pub const KEYFRAME_INTERVAL_MS: u64 = 2_000;
    /// An answer counts only if the host record it acknowledges was sent this recently.
    pub const ANSWER_MAX_AGE_MS: u64 = 1_500;
    /// The phone treats the picture as stale, and sends no answer, after this long without a host record.
    pub const PHONE_STALE_MS: u64 = 1_500;

    /// Bytes of a phone's answer key: an uncompressed P-256 point.
    pub const ANSWER_KEY_BYTES: usize = 65;
    /// Largest signature in [`super::SdPhonePayload::Yes`] (ECDSA P-256 in DER is at most 72 bytes).
    pub const MAX_ANSWER_SIG_BYTES: usize = 72;

    /// Domain separator for what a phone's answer key signs.
    pub const DOMAIN_ANSWER: &[u8] = b"nectarlink-sd-v1-answer\0";
    /// Domain separator for the host's signed hello transcript.
    pub const DOMAIN_HOST: &[u8] = b"nectarlink-sd-v1-host\0";
    /// Domain separator for the full handshake transcript (signed by the phone, HKDF salt).
    pub const DOMAIN_FULL: &[u8] = b"nectarlink-sd-v1-full\0";
    /// HKDF info label for the host-to-phone AES-256-GCM key.
    pub const INFO_H2P: &[u8] = b"nectarlink-sd-v1-h2p";
    /// HKDF info label for the phone-to-host AES-256-GCM key.
    pub const INFO_P2H: &[u8] = b"nectarlink-sd-v1-p2h";
    /// AEAD associated-data prefix for [`super::SdPacket`] records.
    pub const DOMAIN_RECORD: &[u8] = b"nectarlink-sd-v1-rec\0";
    /// Direction byte for host-to-phone records.
    pub const DIR_H2P: u8 = 0x01;
    /// Direction byte for phone-to-host records.
    pub const DIR_P2H: u8 = 0x02;

    /// What the phone's answer key signs to press **Yes**, and only that: this
    /// session's ID and the PC's random number for it, both devices' keys, the
    /// whole handshake, and the button. **No** isn't signed.
    pub fn yes_signing_bytes(
        host: &SdHostHello,
        phone_key: &[u8; 32],
        transcript_hash: &[u8; 32],
    ) -> Vec<u8> {
        let mut out = Vec::with_capacity(DOMAIN_ANSWER.len() + 1 + 16 + 32 * 4 + 3);
        out.extend_from_slice(DOMAIN_ANSWER);
        out.push(VERSION);
        out.extend_from_slice(&host.session_id);
        out.extend_from_slice(&host.nonce_h);
        out.extend_from_slice(&host.host_key);
        out.extend_from_slice(phone_key);
        out.extend_from_slice(transcript_hash);
        out.extend_from_slice(b"yes");
        out
    }

    /// Close and teardown reasons.
    pub const REASON_DESKTOP_CLOSED: &str = "desktop_closed";
    pub const REASON_USER_STOPPED: &str = "user_stopped";
    pub const REASON_TIMEOUT: &str = "timeout";
    pub const REASON_DISCONNECTED: &str = "disconnected";
    pub const REASON_NOT_ALLOWED: &str = "not_allowed";
    pub const REASON_BUSY: &str = "busy";
    pub const REASON_KEY_MISMATCH: &str = "key_mismatch";
    pub const REASON_STALE: &str = "stale";
    /// A record went missing on the way, so the session ended.
    pub const REASON_OUT_OF_ORDER: &str = "out_of_order";
    /// Enrollment: the PC's private desktop lost the screen (something switched away).
    pub const REASON_INTERRUPTED: &str = "interrupted";
    /// Enrollment: the code typed on the phone didn't match the PC's.
    pub const REASON_CODE_MISMATCH: &str = "code_mismatch";
    /// Enrollment: someone cancelled it on the phone or the PC.
    pub const REASON_CANCELLED: &str = "cancelled";

    /// Whether `jpeg` is a frame within the protocol limits.
    pub fn is_valid_frame_jpeg(jpeg: &[u8]) -> bool {
        super::valid_jpeg_within(jpeg, MAX_FRAME_JPEG_BYTES, MAX_FRAME_SIDE)
    }

    /// Whether `reason` is short and has no control characters.
    pub fn is_valid_reason(reason: &str) -> bool {
        reason.len() <= MAX_REASON_BYTES && !reason.chars().any(char::is_control)
    }

    /// SHA-256 digest binding the host hello and the phone's hello fields.
    /// The phone signs it, and both sides use it as the HKDF salt.
    pub fn full_transcript_hash(
        host: &SdHostHello,
        phone_key: &[u8; 32],
        nonce_p: &[u8; 32],
        eph_pk_p: &[u8; 32],
        max_size: u32,
    ) -> [u8; 32] {
        let mut h = Sha256::new();
        h.update(DOMAIN_FULL);
        h.update([VERSION]);
        h.update(host.host_transcript());
        h.update(phone_key);
        h.update(nonce_p);
        h.update(eph_pk_p);
        h.update(max_size.to_be_bytes());
        h.finalize().into()
    }

    /// Bytes the phone's identity key signs over the full transcript.
    pub fn phone_signing_bytes(transcript_hash: &[u8; 32]) -> Vec<u8> {
        let mut out = Vec::with_capacity(DOMAIN_FULL.len() + 32);
        out.extend_from_slice(DOMAIN_FULL);
        out.extend_from_slice(transcript_hash);
        out
    }

    /// 96-bit AES-256-GCM nonce from the record direction and its sequence number.
    pub fn record_nonce(dir: u8, seq: u64) -> [u8; 12] {
        let mut nonce = [0u8; 12];
        nonce[0] = dir;
        nonce[4..12].copy_from_slice(&seq.to_be_bytes());
        nonce
    }

    /// AEAD associated data binding a record to its direction, session and sequence number.
    pub fn record_aad(dir: u8, session_id: &[u8; 16], seq: u64) -> Vec<u8> {
        let mut out = Vec::with_capacity(DOMAIN_RECORD.len() + 1 + 16 + 8);
        out.extend_from_slice(DOMAIN_RECORD);
        out.push(dir);
        out.extend_from_slice(session_id);
        out.extend_from_slice(&seq.to_be_bytes());
        out
    }
}

/// Body of `sd.hello` (SYSTEM helper, relayed to the phone): a consent prompt is
/// up, and the helper starts an ephemeral X25519 handshake signed by its host key.
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SdHostHello {
    #[serde(with = "serde_bytes")]
    pub session_id: [u8; 16],
    pub width: u32,
    pub height: u32,
    #[serde(with = "serde_bytes")]
    pub host_key: [u8; 32],
    #[serde(with = "serde_bytes")]
    pub nonce_h: [u8; 32],
    #[serde(with = "serde_bytes")]
    pub eph_pk_h: [u8; 32],
    #[serde(with = "serde_bytes")]
    pub sig_h: [u8; 64],
}

impl std::fmt::Debug for SdHostHello {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SdHostHello")
            .field("width", &self.width)
            .field("height", &self.height)
            .finish_non_exhaustive()
    }
}

impl SdHostHello {
    pub fn is_valid(&self) -> bool {
        self.width > 0 && self.width <= 16_384 && self.height > 0 && self.height <= 16_384
    }

    /// Canonical transcript bytes the host key signs.
    pub fn host_transcript(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(secure_desktop::DOMAIN_HOST.len() + 1 + 16 + 8 + 96);
        out.extend_from_slice(secure_desktop::DOMAIN_HOST);
        out.push(secure_desktop::VERSION);
        out.extend_from_slice(&self.session_id);
        out.extend_from_slice(&self.width.to_be_bytes());
        out.extend_from_slice(&self.height.to_be_bytes());
        out.extend_from_slice(&self.host_key);
        out.extend_from_slice(&self.nonce_h);
        out.extend_from_slice(&self.eph_pk_h);
        out
    }
}

/// Body of `sd.join` (phone, relayed to the SYSTEM helper): the enrolled phone
/// signs the handshake and finishes the X25519 exchange.
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SdPhoneHello {
    #[serde(with = "serde_bytes")]
    pub session_id: [u8; 16],
    #[serde(with = "serde_bytes")]
    pub phone_key: [u8; 32],
    #[serde(with = "serde_bytes")]
    pub nonce_p: [u8; 32],
    #[serde(with = "serde_bytes")]
    pub eph_pk_p: [u8; 32],
    /// Longest side of the frames the phone wants, in pixels.
    pub max_size: u32,
    #[serde(with = "serde_bytes")]
    pub sig_p: [u8; 64],
}

impl std::fmt::Debug for SdPhoneHello {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SdPhoneHello").field("max_size", &self.max_size).finish_non_exhaustive()
    }
}

impl SdPhoneHello {
    pub fn is_valid(&self) -> bool {
        (secure_desktop::MIN_FRAME_SIDE..=secure_desktop::MAX_FRAME_SIDE).contains(&self.max_size)
    }
}

/// Body of `sd.packet` (either way): one AES-256-GCM record.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SdPacket {
    #[serde(with = "serde_bytes")]
    pub session_id: [u8; 16],
    pub seq: u64,
    #[serde(with = "serde_bytes")]
    pub ciphertext: Vec<u8>,
}

impl std::fmt::Debug for SdPacket {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SdPacket")
            .field("seq", &self.seq)
            .field("bytes", &self.ciphertext.len())
            .finish_non_exhaustive()
    }
}

impl SdPacket {
    /// The ciphertext holds at least the 16-byte AES-GCM tag.
    pub fn is_valid(&self) -> bool {
        self.seq >= 1
            && self.ciphertext.len() >= 16
            && self.ciphertext.len() <= secure_desktop::MAX_CIPHERTEXT_BYTES
    }
}

/// Body of `sd.end` (either way): the session is over.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SdEnd {
    #[serde(with = "serde_bytes")]
    pub session_id: [u8; 16],
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub reason: String,
}

impl SdEnd {
    pub fn is_valid(&self) -> bool {
        secure_desktop::is_valid_reason(&self.reason)
    }
}

/// Plaintext inside a host-to-phone [`SdPacket`].
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SdHostPayload {
    /// The primary screen of the secure desktop, as a JPEG.
    Frame {
        width: u32,
        height: u32,
        #[serde(with = "serde_bytes")]
        jpeg: Vec<u8>,
    },
    /// Nothing changed; sent so the phone can tell a still picture from a stalled one.
    Tick,
    /// The helper is ending the session.
    Closed {
        #[serde(default, skip_serializing_if = "String::is_empty")]
        reason: String,
    },
}

impl std::fmt::Debug for SdHostPayload {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SdHostPayload::Frame { width, height, jpeg } => f
                .debug_struct("Frame")
                .field("width", width)
                .field("height", height)
                .field("bytes", &jpeg.len())
                .finish(),
            SdHostPayload::Tick => f.write_str("Tick"),
            SdHostPayload::Closed { reason } => f.debug_struct("Closed").field("reason", reason).finish(),
        }
    }
}

impl SdHostPayload {
    pub fn is_valid(&self) -> bool {
        match self {
            SdHostPayload::Frame { width, height, jpeg } => {
                *width > 0
                    && *width <= 16_384
                    && *height > 0
                    && *height <= 16_384
                    && secure_desktop::is_valid_frame_jpeg(jpeg)
            }
            SdHostPayload::Tick => true,
            SdHostPayload::Closed { reason } => secure_desktop::is_valid_reason(reason),
        }
    }

    pub fn to_cbor(&self) -> Vec<u8> {
        let mut out = Vec::new();
        let _ = ciborium::into_writer(self, &mut out);
        out
    }

    pub fn from_cbor(bytes: &[u8]) -> Result<Self, crate::ProtocolError> {
        ciborium::from_reader(bytes).map_err(|e| crate::ProtocolError::BadMessage(e.to_string()))
    }
}

/// Plaintext inside a phone-to-host [`SdPacket`]. A phone can press **Yes** or
/// **No** and nothing else: no pointer, no keys, no text. `ack` is the sequence
/// number of the newest host record the phone had, so the host can drop an
/// answer that arrives late.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SdPhonePayload {
    /// The owner said Yes and showed a finger for it: the answer key's signature
    /// over [`secure_desktop::yes_signing_bytes`]. Counts once for each prompt.
    Yes {
        ack: u64,
        #[serde(with = "serde_bytes")]
        sig: Vec<u8>,
    },
    /// No. It gives nothing away, so it needs no finger.
    No { ack: u64 },
    /// The phone is still watching.
    Ping { ack: u64 },
    /// The user tapped Stop.
    Close,
}

impl std::fmt::Debug for SdPhonePayload {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            SdPhonePayload::Yes { .. } => "Yes",
            SdPhonePayload::No { .. } => "No",
            SdPhonePayload::Ping { .. } => "Ping",
            SdPhonePayload::Close => "Close",
        })
    }
}

impl SdPhonePayload {
    pub fn is_valid(&self) -> bool {
        match self {
            SdPhonePayload::Yes { ack, sig } => {
                *ack >= 1 && !sig.is_empty() && sig.len() <= secure_desktop::MAX_ANSWER_SIG_BYTES
            }
            SdPhonePayload::No { ack } | SdPhonePayload::Ping { ack } => *ack >= 1,
            SdPhonePayload::Close => true,
        }
    }

    pub fn to_cbor(&self) -> Vec<u8> {
        let mut out = Vec::new();
        let _ = ciborium::into_writer(self, &mut out);
        out
    }

    pub fn from_cbor(bytes: &[u8]) -> Result<Self, crate::ProtocolError> {
        ciborium::from_reader(bytes).map_err(|e| crate::ProtocolError::BadMessage(e.to_string()))
    }
}

/// Body of `sd.enroll.start` (the PC's elevated setup step, relayed to the
/// phone): the PC shows a code on its own private desktop and asks the phone
/// to take it, naming the PC's host key. A new one for the same PC replaces
/// the last (a fresh code after a mismatch).
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SdEnrollStart {
    #[serde(with = "serde_bytes")]
    pub session: [u8; 16],
    #[serde(with = "serde_bytes")]
    pub host_key: [u8; 32],
}

impl std::fmt::Debug for SdEnrollStart {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SdEnrollStart").finish_non_exhaustive()
    }
}

/// Body of `sd.enroll.phone` (phone to the setup step): the phone's identity key,
/// the key that signs its Yes ([`SdPhonePayload::Yes`]), and its half of the code-based key exchange, made with the code the user
/// typed on the phone. The setup step takes one per code.
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SdEnrollPhone {
    #[serde(with = "serde_bytes")]
    pub session: [u8; 16],
    #[serde(with = "serde_bytes")]
    pub phone_key: [u8; 32],
    #[serde(with = "serde_bytes")]
    pub answer_key: [u8; secure_desktop::ANSWER_KEY_BYTES],
    #[serde(with = "serde_bytes")]
    pub share: [u8; 32],
}

impl std::fmt::Debug for SdEnrollPhone {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SdEnrollPhone").finish_non_exhaustive()
    }
}

/// Body of `sd.enroll.host` (setup step to the phone): its half of the exchange,
/// a confirmation only a holder of the same code can make, and a signature by
/// the host key over the transcript.
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SdEnrollHost {
    #[serde(with = "serde_bytes")]
    pub session: [u8; 16],
    #[serde(with = "serde_bytes")]
    pub share: [u8; 32],
    #[serde(with = "serde_bytes")]
    pub confirm: [u8; 32],
    #[serde(with = "serde_bytes")]
    pub sig: [u8; 64],
}

impl std::fmt::Debug for SdEnrollHost {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SdEnrollHost").finish_non_exhaustive()
    }
}

/// Body of `sd.enroll.done` (phone to the setup step): the phone's confirmation
/// and its signature over the transcript. Sent only after the phone pinned the host key.
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SdEnrollDone {
    #[serde(with = "serde_bytes")]
    pub session: [u8; 16],
    #[serde(with = "serde_bytes")]
    pub confirm: [u8; 32],
    #[serde(with = "serde_bytes")]
    pub sig: [u8; 64],
}

impl std::fmt::Debug for SdEnrollDone {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SdEnrollDone").finish_non_exhaustive()
    }
}

/// Body of `sd.enroll.end` (either way): enrollment stopped or failed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SdEnrollEnd {
    #[serde(with = "serde_bytes")]
    pub session: [u8; 16],
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub reason: String,
}

impl SdEnrollEnd {
    pub fn is_valid(&self) -> bool {
        secure_desktop::is_valid_reason(&self.reason)
    }
}
