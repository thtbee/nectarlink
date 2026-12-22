// SPDX-License-Identifier: MPL-2.0

use serde::{Deserialize, Serialize};

// ---- Calls (docs/protocol/calls.md) ----

pub mod calls {
    /// Offered by phones that report their calls.
    pub const STATE: &str = "call.state";
    /// Offered by phones that answer and decline calls when a PC asks.
    pub const CONTROL: &str = "call.control";
    /// Offered by PCs that show calls.
    pub const SHOW: &str = "call.show";
    /// Shows a silenced ringing call without playing the ringtone again.
    pub const SILENCED: &str = "call.silenced";
    /// Offered by phones that control a call in progress (mute, speaker,
    /// hold, keypad) when a PC asks.
    pub const IN_CALL: &str = "call.incall";
    /// Offered by phones that list recent calls from the call log.
    pub const LOG: &str = "call.log";
    /// Offered by phones that place calls (or open the dialer) when a PC asks.
    pub const DIAL: &str = "call.dial";
    /// Offered by phones that list their SIMs (`call.sims`) and dial on the
    /// one a PC picks (`call.dial`'s `sim`).
    pub const SIMS: &str = "call.sims";
    /// Offered by phones that carry a call's sound to a PC and the PC's
    /// microphone into the call (`call.audio.start`).
    pub const AUDIO: &str = "call.audio";
    /// Offered by phones that carry an app's voice chat to a PC
    /// (`call.audio.app.start`, `call.audio.apps`), and by PCs that play it.
    /// The sound uses [`AUDIO`]'s streams and `call.audio.stop`.
    pub const AUDIO_APP: &str = "call.audio.app";
    /// Most apps in one `call.audio.apps` answer.
    pub const MAX_AUDIO_APPS: usize = 16;
    /// Stream service of the call's sound; `downlink` goes phone to PC (the
    /// other party), `uplink` PC to phone (the PC's microphone).
    pub const AUDIO_SERVICE: &str = "calls";
    pub const OP_DOWNLINK: &str = "downlink";
    pub const OP_UPLINK: &str = "uplink";
    /// Offered by phones that play a PC's test sound and send it back, with no
    /// call (`call.audio.test.start`): a PC's "Test call audio".
    pub const AUDIO_TEST: &str = "call.audio.test";
    /// The test's streams: `test-uplink` PC to phone (the PC's microphone),
    /// `test-downlink` phone to PC (the same sound, sent back).
    pub const OP_TEST_DOWNLINK: &str = "test-downlink";
    pub const OP_TEST_UPLINK: &str = "test-uplink";
    pub const AUDIO_VERSION: u32 = 1;
    /// The call's sound: 16 kHz mono 16-bit PCM, both ways.
    pub const AUDIO_RATE: u32 = 16_000;
    /// Stream reset code: the call's sound stopped (or was refused).
    pub const AUDIO_STOPPED: u32 = 14;
    /// `call.audio.stop`'s `reason` from a phone that stopped carrying the
    /// call's sound by itself while the call went on: the phone's system
    /// stopped letting it reach the sound, not its user moving it back.
    pub const AUDIO_STOP_LOST: &str = "lost";
    /// The longest `detail` of a `call.audio.stop`, in bytes.
    pub const MAX_AUDIO_STOP_DETAIL_BYTES: usize = 512;
    /// Most SIMs (phone accounts that place calls) in one answer.
    pub const MAX_SIMS: usize = 8;
    /// A caller's photo: a JPEG of at most this many bytes.
    pub const MAX_PHOTO_BYTES: usize = 64 * 1024;
    /// A contact's photo on a call log entry: a JPEG of at most this many bytes.
    pub const MAX_LOG_PHOTO_BYTES: usize = 16 * 1024;
    /// Most call log entries in one answer.
    pub const MAX_LOG_PAGE: u32 = 100;
    pub const MAX_ID_BYTES: usize = 64;
    pub const MAX_TEXT_BYTES: usize = 256;

    pub const RINGING: &str = "ringing";
    pub const ACTIVE: &str = "active";
    pub const ENDED: &str = "ended";
    /// A phone's `call.state` on connecting while no call is going on: a call
    /// the PC still shows from before (its end lost with the link) is over.
    pub const NONE: &str = "none";

    pub const DIR_INCOMING: &str = "incoming";
    pub const DIR_OUTGOING: &str = "outgoing";
    pub const DIR_MISSED: &str = "missed";
    pub const DIR_REJECTED: &str = "rejected";

    pub const ANSWER: &str = "answer";
    pub const DECLINE: &str = "decline";
    pub const SILENCE: &str = "silence";
    pub const MUTE: &str = "mute";
    pub const UNMUTE: &str = "unmute";
    pub const SPEAKER: &str = "speaker";
    pub const EARPIECE: &str = "earpiece";
    pub const HOLD: &str = "hold";
    pub const UNHOLD: &str = "unhold";
    /// A keypad tone: `digit` is one of `0`-`9`, `*`, `#`.
    pub const DTMF: &str = "dtmf";
    pub const VOLUME_UP: &str = "volume_up";
    pub const VOLUME_DOWN: &str = "volume_down";
}

/// A call in progress, as the phone controls it (with `call.incall`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct CallControls {
    #[serde(default)]
    pub muted: bool,
    #[serde(default)]
    pub speaker: bool,
    #[serde(default)]
    pub held: bool,
    /// The call can be put on hold.
    #[serde(default)]
    pub can_hold: bool,
}

/// Body of `call.state`: a call on the phone started ringing, was
/// answered, or ended.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CallState {
    /// The phone's ID for this call, the same in each of its messages.
    pub id: String,
    /// `ringing`, `active` or `ended`; or `none`, with no ID, from a phone
    /// that has no call ([`CallState::no_call`]).
    pub state: String,
    /// Incoming (false: the phone's user made the call).
    #[serde(default = "yes")]
    pub incoming: bool,
    /// The caller's number, when the phone knows it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub number: Option<String>,
    /// The contact's name, when the number is a contact.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The contact's photo (JPEG), with `ringing` only.
    #[serde(default, skip_serializing_if = "Option::is_none", with = "serde_bytes")]
    pub photo: Option<Vec<u8>>,
    /// With `ended`: it rang and nobody answered.
    #[serde(default)]
    pub missed: bool,
    /// With `active`: when it was answered, in Unix milliseconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<i64>,
    /// With `active`, when the phone controls the call: its mute, speaker
    /// and hold.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub controls: Option<CallControls>,
    /// The app the call is in (`WhatsApp`, `Signal`...) when it isn't a
    /// phone call (#434). The phone sends one only when it can answer,
    /// decline and end it through the app's own buttons; its sound stays on
    /// the phone, and there's no mute, speaker, hold or keypad.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app: Option<String>,
    /// With `ringing` and a missed `ended`: whether the phone's Do Not
    /// Disturb keeps this call from ringing there (#1058). `false` when it
    /// rings through (DND off, or a caller DND lets through). None from a
    /// phone that doesn't say (0.1.6 and older).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quiet: Option<bool>,
    /// With `ringing`: the phone stopped ringing for it while it still rings
    /// for the caller, silenced on the phone (its volume key) or from a PC.
    /// PCs stop their own ring and keep showing the call. Left out when
    /// false, and from phones before it, which PCs read as still ringing.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub silenced: bool,
}

fn yes() -> bool {
    true
}

/// Never prints the number, name or photo (protocol v0 §11).
impl std::fmt::Debug for CallState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CallState")
            .field("id", &self.id)
            .field("state", &self.state)
            .field("incoming", &self.incoming)
            .field("missed", &self.missed)
            .field("silenced", &self.silenced)
            .finish_non_exhaustive()
    }
}

impl CallState {
    /// What a phone with no call going on sends a PC that connects (protocol
    /// calls.md §2.1). A PC from before it finds it invalid and ignores it.
    pub fn no_call() -> CallState {
        CallState {
            id: String::new(),
            state: calls::NONE.into(),
            incoming: true,
            number: None,
            name: None,
            photo: None,
            missed: false,
            since: None,
            controls: None,
            app: None,
            quiet: None,
            silenced: false,
        }
    }

    /// Whether it's [`CallState::no_call`]: the phone has no call.
    pub fn says_no_call(&self) -> bool {
        self.state == calls::NONE
    }

    /// A call's `ringing`, `active` or `ended`; never [`CallState::no_call`].
    pub fn is_valid(&self) -> bool {
        let text_ok = |t: &Option<String>| t.as_ref().is_none_or(|t| t.len() <= calls::MAX_TEXT_BYTES);
        (1..=calls::MAX_ID_BYTES).contains(&self.id.len())
            && [calls::RINGING, calls::ACTIVE, calls::ENDED].contains(&self.state.as_str())
            && text_ok(&self.number)
            && text_ok(&self.name)
            && text_ok(&self.app)
            && self.photo.as_ref().is_none_or(|p| p.len() <= calls::MAX_PHOTO_BYTES)
    }
}

/// Body of `call.action`: answer, decline or silence a ringing call.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CallAction {
    pub id: String,
    pub action: String,
    /// With `dtmf`: the key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub digit: Option<String>,
}

/// Never prints the key: a row of them can be a PIN.
impl std::fmt::Debug for CallAction {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CallAction")
            .field("id", &self.id)
            .field("action", &self.action)
            .field("digit", &self.digit.is_some())
            .finish()
    }
}

/// Whether `digit` is a keypad key (`0`-`9`, `*`, `#`).
pub fn is_dtmf_digit(digit: &str) -> bool {
    digit.len() == 1 && digit.chars().all(|c| c.is_ascii_digit() || c == '*' || c == '#')
}

/// One call in the phone's call history (`call.log`).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CallLogEntry {
    pub id: String,
    /// Who called, or who was called (empty when withheld).
    #[serde(default)]
    pub number: String,
    /// The contact's name, when the number is a contact.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// `incoming`, `outgoing`, `missed` or `rejected`.
    pub direction: String,
    /// When the call started, in Unix milliseconds.
    pub date: i64,
    /// Seconds on the call (`0` when missed or not answered).
    #[serde(default)]
    pub duration: u32,
    /// The contact's photo (JPEG, at most 16 KiB).
    #[serde(default, skip_serializing_if = "Option::is_none", with = "serde_bytes")]
    pub photo: Option<Vec<u8>>,
}

/// Never prints the number, name or photo (protocol v0 §11).
impl std::fmt::Debug for CallLogEntry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CallLogEntry")
            .field("id", &self.id)
            .field("direction", &self.direction)
            .field("duration", &self.duration)
            .finish_non_exhaustive()
    }
}

/// Body of `call.log`: recent calls before `before` (Unix milliseconds; the
/// latest when missing), newest first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CallLogGet {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<i64>,
    pub limit: u32,
}

/// Answer to `call.log`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CallLog {
    pub entries: Vec<CallLogEntry>,
}

/// Body of `call.log.changed`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CallLogChanged {}

/// Body of `call.dial`: ask the phone to call `number`, on the SIM `sim`
/// (an `id` from `call.sims`) when given. Phones from before `sim` ignore it
/// and use their own default.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CallDial {
    pub number: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sim: Option<String>,
}

/// Never prints the number (protocol v0 §11).
impl std::fmt::Debug for CallDial {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CallDial").field("bytes", &self.number.len()).field("sim", &self.sim).finish()
    }
}

impl CallDial {
    pub fn is_valid(&self) -> bool {
        !self.number.trim().is_empty()
            && self.number.len() <= calls::MAX_TEXT_BYTES
            && !self.number.chars().any(char::is_control)
            && self.sim.as_deref().is_none_or(is_valid_sim_id)
    }
}

/// Body of `call.audio.start`: carry this call's sound to the PC.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CallAudioStart {
    pub id: String,
}

impl CallAudioStart {
    pub fn is_valid(&self) -> bool {
        !self.id.is_empty() && self.id.len() <= calls::MAX_ID_BYTES
    }
}

/// Body of `call.audio.app.start`: carry an app's voice chat to the PC.
/// Exactly one of `package` (an app from `call.audio.apps`) and `call` (an
/// app call the phone reported in `call.state`) is set.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct CallAudioAppStart {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub package: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub call: Option<String>,
}

impl CallAudioAppStart {
    pub fn is_valid(&self) -> bool {
        match (&self.package, &self.call) {
            (Some(package), None) => super::is_package_name(package),
            (None, Some(call)) => !call.is_empty() && call.len() <= calls::MAX_ID_BYTES,
            _ => false,
        }
    }
}

/// An app in a voice chat on the phone right now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CallAudioApp {
    pub package: String,
    /// What Android shows for it.
    pub name: String,
}

/// Reply to `call.audio.apps`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct CallAudioApps {
    pub apps: Vec<CallAudioApp>,
}

impl CallAudioApps {
    pub fn is_valid(&self) -> bool {
        self.apps.len() <= calls::MAX_AUDIO_APPS
            && self.apps.iter().all(|a| {
                super::is_package_name(&a.package)
                    && a.name.len() <= calls::MAX_TEXT_BYTES
                    && !a.name.chars().any(char::is_control)
            })
    }
}

/// Body of `call.audio.stop`, optional: why the sound stopped. Older devices
/// send it with no body, and a reason they don't know reads as a plain stop.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct CallAudioStop {
    /// [`calls::AUDIO_STOP_LOST`], or none when a person stopped it or the
    /// call ended.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// With [`calls::AUDIO_STOP_LOST`], what the phone saw of it (which way
    /// to the sound failed and how), for the PC's log only. Older devices
    /// neither send nor read it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

impl CallAudioStop {
    /// The phone lost the call's sound while the call went on, `detail` saying
    /// what it saw: on one line, cut to [`calls::MAX_AUDIO_STOP_DETAIL_BYTES`].
    pub fn lost_because(detail: Option<String>) -> Self {
        let detail =
            detail.map(|d| d.trim().replace(char::is_control, " ")).filter(|d| !d.is_empty()).map(|mut d| {
                let mut end = d.len().min(calls::MAX_AUDIO_STOP_DETAIL_BYTES);
                while !d.is_char_boundary(end) {
                    end -= 1;
                }
                d.truncate(end);
                d
            });
        CallAudioStop { reason: Some(calls::AUDIO_STOP_LOST.into()), detail }
    }

    /// Whether the phone lost the call's sound while the call went on.
    pub fn lost(&self) -> bool {
        self.reason.as_deref() == Some(calls::AUDIO_STOP_LOST)
    }

    /// The detail, when it's one line within [`calls::MAX_AUDIO_STOP_DETAIL_BYTES`]
    /// and not empty; a sender's other text never reaches a log.
    pub fn detail(&self) -> Option<&str> {
        self.detail.as_deref().filter(|d| {
            !d.is_empty() && d.len() <= calls::MAX_AUDIO_STOP_DETAIL_BYTES && !d.chars().any(char::is_control)
        })
    }
}

pub(super) fn is_valid_sim_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= calls::MAX_ID_BYTES && !id.chars().any(char::is_control)
}

/// One way the phone places calls (`call.sims`): a SIM, or a calling app
/// such as a SIP account. `label` is what Android shows ("SIM 1 · Airtel").
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CallSim {
    pub id: String,
    pub label: String,
}

/// Answer to `call.sims` (an empty body asks): the phone's SIMs, and the
/// one it uses without asking, if it has one.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CallSims {
    pub sims: Vec<CallSim>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<String>,
}

impl CallSims {
    pub fn is_valid(&self) -> bool {
        self.sims.len() <= calls::MAX_SIMS
            && self.sims.iter().all(|s| {
                is_valid_sim_id(&s.id)
                    && s.label.len() <= calls::MAX_TEXT_BYTES
                    && !s.label.chars().any(char::is_control)
            })
            && self.default.as_deref().is_none_or(|d| self.sims.iter().any(|s| s.id == d))
    }
}

// ---- Contacts (docs/protocol/contacts.md) ----

pub mod contacts {
    /// Offered by phones that share their contacts.
    pub const READ: &str = "contacts.read";
    /// Offered by PCs that show contacts.
    pub const SHOW: &str = "contacts.show";
    /// Most contacts in one answer.
    pub const MAX_PAGE: u32 = 200;
    /// A search query: at most this many bytes.
    pub const MAX_QUERY_BYTES: usize = 256;
    /// Most phone numbers on one contact.
    pub const MAX_NUMBERS: usize = 16;
    /// A contact's photo: a JPEG of at most this many bytes.
    pub const MAX_PHOTO_BYTES: usize = 16 * 1024;
}

/// One phone number on a contact.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContactNumber {
    pub number: String,
    /// Optional type/label, e.g. `"mobile"`, `"home"`, `"work"`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

/// Never prints the number or label (protocol v0 §11).
impl std::fmt::Debug for ContactNumber {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ContactNumber").finish_non_exhaustive()
    }
}

/// A contact on the phone (`contacts.list`).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Contact {
    pub id: String,
    pub name: String,
    pub numbers: Vec<ContactNumber>,
    /// Favorite / starred on the phone.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub starred: bool,
    /// Small JPEG thumbnail (at most 16 KiB).
    #[serde(default, skip_serializing_if = "Option::is_none", with = "serde_bytes")]
    pub photo: Option<Vec<u8>>,
}

/// Never prints the name, numbers or photo (protocol v0 §11).
impl std::fmt::Debug for Contact {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Contact")
            .field("id", &self.id)
            .field("numbers", &self.numbers.len())
            .field("starred", &self.starred)
            .finish_non_exhaustive()
    }
}

/// Body of `contacts.list` request.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContactsListGet {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query: Option<String>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub offset: u32,
    pub limit: u32,
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

/// Never prints the search query (protocol v0 §11).
impl std::fmt::Debug for ContactsListGet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ContactsListGet")
            .field("has_query", &self.query.is_some())
            .field("offset", &self.offset)
            .field("limit", &self.limit)
            .finish()
    }
}

/// Answer to `contacts.list`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContactsList {
    pub contacts: Vec<Contact>,
}

/// Body of `contacts.changed`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContactsChanged {}
