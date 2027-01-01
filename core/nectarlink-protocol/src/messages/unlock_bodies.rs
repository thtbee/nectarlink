// SPDX-License-Identifier: MPL-2.0

use crate::DeviceId;
use serde::{Deserialize, Serialize};

// ---- Unlock the PC with the phone (docs/protocol/unlock.md) ----

pub mod unlock {
    /// Offered by a phone that can hold a PC's key behind a strong biometric.
    pub const CAP_KEY: &str = "unlock.key";
    /// Offered by a PC that can unlock its locked session with a phone.
    pub const CAP_PC: &str = "unlock.pc";
    pub const CAP_FROM_PHONE: &str = "unlock.pc.from-phone";
    /// The per-device toggle on both sides, off by default.
    pub const TOGGLE: &str = "unlock";
    /// Bytes in the key `K`.
    pub const KEY_LEN: usize = 32;
    /// Bytes in a request ID.
    pub const REQUEST_LEN: usize = 16;
    /// Largest wrapped key accepted (AES-GCM of 32 bytes plus IV and tag fits
    /// easily; room for a format byte).
    pub const MAX_WRAPPED: usize = 256;
    /// Longest PC or user name shown on the phone, in UTF-8 bytes.
    pub const MAX_NAME: usize = 128;
    /// Longest Windows security identifier (`S-1-5-21-…`).
    pub const MAX_USER: usize = 184;
    /// Error code for `unlock.request`: the phone doesn't see the connection as
    /// local, so it won't unlock over it. Not a decline: the PC doesn't count it.
    /// Phones before 0.1.7 send `DENIED` instead.
    pub const ERR_AWAY: &str = "UNLOCK_AWAY";
    /// Error code for `unlock.request`: the phone has stopped asking its owner
    /// for a while after too many unconfirmed prompts from this PC. Not counted
    /// on the PC, which counted those prompts already. Phones before 0.1.7 send
    /// `DENIED` instead.
    pub const ERR_RESTING: &str = "UNLOCK_RESTING";
    /// Error code for `unlock.request`: the prompt closed without the owner's
    /// answer (the phone's system cancelled it, or its screen went away). Not a
    /// decline: neither side counts it. Phones before 0.1.7 send `DENIED` instead.
    pub const ERR_DISMISSED: &str = "UNLOCK_DISMISSED";

    // Messages a PC sends with `DENIED` when it refuses `unlock.from-phone`,
    // so a phone from 0.1.7 can say why. Phones before then show their one
    // text for any `DENIED`; PCs before then send another message.

    /// Unlocking is off on the PC for this phone.
    pub const FROM_PHONE_OFF: &str = "from-phone: off";
    /// The PC doesn't see the connection as local.
    pub const FROM_PHONE_AWAY: &str = "from-phone: away";
    /// The PC's session isn't locked.
    pub const FROM_PHONE_NOT_LOCKED: &str = "from-phone: not locked";
    /// Nobody has typed the password on the PC since NectarLink started there.
    pub const FROM_PHONE_PASSWORD_FIRST: &str = "from-phone: password first";
    /// The signed-in user isn't set up to unlock with this phone.
    pub const FROM_PHONE_NOT_ENROLLED: &str = "from-phone: not enrolled";
    /// The PC can't unlock with a phone right now (its unlock service isn't
    /// running, or it can't tell which session is its own).
    pub const FROM_PHONE_NOT_READY: &str = "from-phone: not ready";
    /// A request from a phone is already waiting on the lock screen.
    pub const FROM_PHONE_BUSY: &str = "from-phone: busy";
    /// Phones asked too often without an unlock that worked: it takes no more
    /// for some minutes. From 0.1.9; a phone before that shows its one text.
    pub const FROM_PHONE_TOO_OFTEN: &str = "from-phone: too often";

    pub(crate) fn name_ok(s: &str) -> bool {
        !s.is_empty() && s.len() <= MAX_NAME && !s.chars().any(char::is_control)
    }

    pub(crate) fn user_ok(s: &str) -> bool {
        !s.is_empty() && s.len() <= MAX_USER && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
    }

    /// Whether `s` looks like a Windows security identifier.
    pub fn user_ok_pub(s: &str) -> bool {
        user_ok(s)
    }
}

/// `unlock.enroll` (PC to phone): wrap `key` behind the phone owner's
/// biometric for this PC and Windows user.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnlockEnroll {
    pub pc_name: String,
    pub user_name: String,
    /// The Windows user's security identifier.
    pub user: String,
    #[serde(with = "serde_bytes")]
    pub key: Vec<u8>,
}

impl UnlockEnroll {
    pub fn is_valid(&self) -> bool {
        unlock::name_ok(&self.pc_name)
            && unlock::name_ok(&self.user_name)
            && unlock::user_ok(&self.user)
            && self.key.len() == unlock::KEY_LEN
    }
}

/// Never prints the key.
impl std::fmt::Debug for UnlockEnroll {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UnlockEnroll")
            .field("pc_name", &self.pc_name)
            .field("user_name", &self.user_name)
            .field("user", &self.user)
            .finish_non_exhaustive()
    }
}

/// `unlock.wrapped` (phone to PC, the answer to `unlock.enroll`).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnlockWrapped {
    #[serde(with = "serde_bytes")]
    pub wrapped: Vec<u8>,
}

impl UnlockWrapped {
    pub fn is_valid(&self) -> bool {
        !self.wrapped.is_empty() && self.wrapped.len() <= unlock::MAX_WRAPPED
    }
}

impl std::fmt::Debug for UnlockWrapped {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "UnlockWrapped({} bytes)", self.wrapped.len())
    }
}

/// `unlock.request` (PC to phone): someone at the locked PC asked to unlock it.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnlockRequest {
    #[serde(with = "serde_bytes")]
    pub request: Vec<u8>,
    pub pc_name: String,
    pub user_name: String,
    pub user: String,
    #[serde(with = "serde_bytes")]
    pub wrapped: Vec<u8>,
}

impl UnlockRequest {
    pub fn is_valid(&self) -> bool {
        self.request.len() == unlock::REQUEST_LEN
            && unlock::name_ok(&self.pc_name)
            && unlock::name_ok(&self.user_name)
            && unlock::user_ok(&self.user)
            && !self.wrapped.is_empty()
            && self.wrapped.len() <= unlock::MAX_WRAPPED
    }
}

impl std::fmt::Debug for UnlockRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UnlockRequest")
            .field("pc_name", &self.pc_name)
            .field("user_name", &self.user_name)
            .field("user", &self.user)
            .finish_non_exhaustive()
    }
}

/// `unlock.release` (phone to PC, the answer to `unlock.request`): the
/// unwrapped key, after the owner's biometric.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnlockRelease {
    #[serde(with = "serde_bytes")]
    pub request: Vec<u8>,
    #[serde(with = "serde_bytes")]
    pub key: Vec<u8>,
}

impl UnlockRelease {
    pub fn is_valid(&self) -> bool {
        self.request.len() == unlock::REQUEST_LEN && self.key.len() == unlock::KEY_LEN
    }
}

impl std::fmt::Debug for UnlockRelease {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("UnlockRelease")
    }
}

/// `unlock.forget` (either way): drop what's kept for this pair, or only for
/// `user`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnlockForget {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user: Option<String>,
}

// ---- Linux session unlock (docs/protocol/linux-unlock.md) ----

pub mod linux_unlock {
    pub const CAP_PC: &str = "unlock.linux.pc";
    pub const CAP_KEY: &str = "unlock.linux.key";
    /// Offered by a Linux PC while its lock screen waits for the phone's tap.
    pub const CAP_FROM_PHONE: &str = "unlock.linux.from-phone";
    pub const DOMAIN: &[u8] = b"nectarlink/linux-unlock/v1\0";
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinuxUnlockEnroll {
    pub pc: DeviceId,
    pub phone: DeviceId,
    pub uid: u32,
    pub user_name: String,
}

impl std::fmt::Debug for LinuxUnlockEnroll {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LinuxUnlockEnroll").finish_non_exhaustive()
    }
}

impl LinuxUnlockEnroll {
    pub fn is_valid(&self) -> bool {
        self.uid != 0 && unlock::name_ok(&self.user_name) && !self.user_name.trim().is_empty()
    }
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinuxUnlockEnrolled {
    #[serde(with = "serde_bytes")]
    pub public_key: Vec<u8>,
}

impl std::fmt::Debug for LinuxUnlockEnrolled {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LinuxUnlockEnrolled").finish_non_exhaustive()
    }
}

impl LinuxUnlockEnrolled {
    /// Canonical uncompressed P-256 point encoding.
    pub fn is_valid(&self) -> bool {
        self.public_key.len() == 65 && self.public_key[0] == 0x04
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinuxUnlockChallenge {
    pub pc: DeviceId,
    pub phone: DeviceId,
    pub uid: u32,
    #[serde(with = "serde_bytes")]
    pub nonce: [u8; 32],
}

impl LinuxUnlockChallenge {
    /// Canonical transcript for P-256/SHA-256, independent of the CBOR envelope.
    pub fn signing_bytes(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(linux_unlock::DOMAIN.len() + 100);
        bytes.extend_from_slice(linux_unlock::DOMAIN);
        bytes.extend_from_slice(self.pc.as_bytes());
        bytes.extend_from_slice(self.phone.as_bytes());
        bytes.extend_from_slice(&self.uid.to_be_bytes());
        bytes.extend_from_slice(&self.nonce);
        bytes
    }
}

impl std::fmt::Debug for LinuxUnlockChallenge {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LinuxUnlockChallenge").finish_non_exhaustive()
    }
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinuxUnlockSigned {
    #[serde(with = "serde_bytes")]
    pub signature: Vec<u8>,
}

impl std::fmt::Debug for LinuxUnlockSigned {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LinuxUnlockSigned").finish_non_exhaustive()
    }
}

impl LinuxUnlockSigned {
    /// Size and tag for the DER SEQUENCE of two P-256 integers.
    /// The PAM verifier checks the DER contents and the signature itself.
    pub fn is_valid(&self) -> bool {
        (8..=72).contains(&self.signature.len()) && self.signature[0] == 0x30
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LinuxUnlockForget {
    User { uid: u32 },
    All,
}

/// Proximity awareness (#862, docs/protocol/proximity.md): the phone judges
/// whether it's near a PC by that PC's beacon or the network path, holds its
/// notifications and refuses trusted actions while it's away, and tells the
/// PC its verdict. Never raw readings, except the coarse one while a PC
/// calibrates.
pub mod proximity {
    /// Both sides: understands `proximity.state`, `proximity.watch` and `pc.beacon_state`.
    pub const CAP: &str = "proximity";
    /// Phone: judges nearness by its PC's beacon, so a PC broadcasts for it
    /// while the phone wants that (see `beacon.rs`).
    pub const BEACON: &str = "beacon.proximity";
    /// Both sides: the beacon carried as a rotating 128-bit service UUID
    /// (macOS PCs, which can't put manufacturer data in an advert). A phone
    /// offering it recognises that form; a PC offering it broadcasts it.
    pub const BEACON_UUID: &str = "beacon.uuid";

    /// Phone to PC, one way: the phone's verdict for this PC.
    pub const STATE: &str = "proximity.state";
    /// PC to phone, one way: what the PC wants judged even with both gates off.
    pub const WATCH: &str = "proximity.watch";
    /// PC to phone, one way: whether the PC can broadcast its beacon.
    pub const BEACON_STATE: &str = "pc.beacon_state";
    /// PC to phone, one way, body `{}`: the user asked on the PC to change
    /// the phone's limits for it, so the phone offers its settings for that
    /// PC. Sent only to a phone offering [`ASK_CAP`].
    pub const ASK: &str = "proximity.ask";
    /// Phone: handles `proximity.ask`.
    pub const ASK_CAP: &str = "proximity.ask";

    /// Error code on a request refused because the phone is away from the PC.
    pub const PHONE_AWAY: &str = "PHONE_AWAY";
    /// `mirror.notice` code: the phone ends the mirroring because it moved away.
    pub const NOTICE_PHONE_AWAY: &str = "phone_away";

    pub const NEAR: &str = "near";
    pub const AWAY: &str = "away";
    pub const UNKNOWN: &str = "unknown";

    pub const LEVEL_ROOM: &str = "room";
    pub const LEVEL_NETWORK: &str = "network";
    pub const LEVEL_DESK: &str = "desk";

    pub const REASON_USB: &str = "usb";
    pub const REASON_BLE: &str = "ble";
    pub const REASON_NETWORK: &str = "network";
    pub const REASON_RELAY: &str = "relay";
    pub const REASON_NOT_HEARD: &str = "not_heard";
    pub const REASON_FAR: &str = "far";
    pub const REASON_BT_OFF: &str = "bt_off";
    pub const REASON_NO_PERMISSION: &str = "no_permission";
    pub const REASON_PC_NO_BEACON: &str = "pc_no_beacon";
    pub const REASON_OVERRIDE: &str = "override";

    pub const BEACON_READY: &str = "ready";
    pub const BEACON_BROADCASTING: &str = "broadcasting";
    pub const BEACON_NO_ADAPTER: &str = "no_adapter";
    pub const BEACON_BT_OFF: &str = "bt_off";
    pub const BEACON_CANT_ADVERTISE: &str = "cant_advertise";

    /// The coarse reading a calibrating PC sees, at most this strong or weak.
    pub const RSSI_RANGE: std::ops::RangeInclusive<i16> = -127..=20;

    /// Whether `word` is a short lowercase token (`a-z`, `_`), as every
    /// value here is. Unknown ones are kept as they are, for newer peers.
    pub(crate) fn is_token(word: &str) -> bool {
        (1..=24).contains(&word.len()) && word.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')
    }
}

/// What a phone limits while it's away from a PC (`proximity.state`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProximityGates {
    /// "Hide notifications while I'm away".
    #[serde(default)]
    pub notify: bool,
    /// "Mirroring and control only while I'm near".
    #[serde(default)]
    pub control: bool,
    /// "Clipboard sync only while I'm near": automatic sync pauses both ways.
    #[serde(default)]
    pub clipboard: bool,
}

/// Body of `proximity.state` (phone to PC, at session start and on every change).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProximityState {
    /// `near`, `away` or `unknown` (`proximity::NEAR`...).
    pub state: String,
    /// Why (`proximity::REASON_*`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// How near counts (`proximity::LEVEL_*`).
    pub level: String,
    #[serde(default)]
    pub gates: ProximityGates,
    /// The phone's smoothed reading of the beacon, only while the PC
    /// calibrates (`proximity.watch { calibrate }`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rssi_dbm: Option<i16>,
}

impl ProximityState {
    pub fn is_valid(&self) -> bool {
        proximity::is_token(&self.state)
            && proximity::is_token(&self.level)
            && self.reason.as_deref().is_none_or(proximity::is_token)
            && self.rssi_dbm.is_none_or(|r| proximity::RSSI_RANGE.contains(&r))
    }

    /// Whether the phone counts as near this PC. Anything else, an unknown
    /// state from a newer phone included, is not near.
    pub fn is_near(&self) -> bool {
        self.state == proximity::NEAR
    }
}

/// Body of `proximity.watch` (PC to phone): asks the phone to judge
/// nearness even with both its gates off.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProximityWatch {
    /// The PC has a "When phone moves away" or "When phone comes back" rule.
    #[serde(default)]
    pub walk_away: bool,
    /// The PC shows the phone's reading while its Settings are open.
    #[serde(default)]
    pub calibrate: bool,
}

/// Body of `pc.beacon_state` (PC to phone, at session start and on change).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PcBeaconState {
    /// `proximity::BEACON_*`.
    pub state: String,
}

impl PcBeaconState {
    pub fn is_valid(&self) -> bool {
        proximity::is_token(&self.state)
    }
}
