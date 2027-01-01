// SPDX-License-Identifier: MPL-2.0
//! What each message type may do before its handler sees it: one row for each, so a new one
//! has every answer from the start. It's the first door, not the only one: the switches for
//! each device, and what a question or a view of now lets in, come after it.
//!
//! What came of it for each type is in `tests/message-rules.txt` (see `pinned.rs`). Streams
//! have rules of their own ([`crate::features::takes_stream`]).

use nectarlink_protocol::messages::{proximity, types};

use Runs::*;
use Takes::*;
use Weight::*;

/// How a message is handled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Runs {
    /// On the control stream, one after another. Nothing else from that device is handled
    /// meanwhile, heartbeats included, so only for what's quick, or whose order matters
    /// (clipboard, media and call commands: pause after play, unmute after mute).
    InOrder,
    /// In order, and never slowed down when many come ([`super::intake::Pace`]): hands on a
    /// mouse, a keyboard or a screen, and sound. One that waits is late.
    Live,
    /// In order, but beside the stream while the phone may have to ask its owner first
    /// ("Allow once?", #862).
    InOrderOrAsks,
    /// Beside the stream, on a task and in a slot of its own: what can take a while (the
    /// phone's user or apps, a whole photo to send).
    Beside,
    /// Beside the stream, with the few slots all requests about the phone's folders share.
    Folders,
    /// Beside the stream, each after the ones before it in the same [`Line`]: what waits for
    /// the system, and whose order still matters (a start and its stop, a slider's levels).
    Queued(Line),
}

/// What's handled one after another beside the stream ([`Runs::Queued`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Line {
    /// A PC's volumes and outputs.
    Sound,
    /// The brightness of a PC's screens: an external one answers slowly.
    Screens,
    /// A PC's Wi-Fi and Bluetooth, which can take seconds.
    Radios,
    /// Where a call's sound goes. The phone asks its Elevated helper first, which may take 6 s.
    CallSound,
    /// A phone's quick settings, some through its helper. While the phone may have to ask its
    /// owner first they run as [`Runs::InOrderOrAsks`] does.
    PhoneToggles,
}

/// Whether a Bluetooth link carries a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Weight {
    /// Small enough for one.
    Light,
    /// Bulk data, or something that needs a stream or datagrams: never over Bluetooth.
    Heavy,
}

/// Which kind of device takes a message from which.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Takes {
    Everyone,
    /// A phone or tablet takes it from a PC only; a PC from every device.
    PhoneFromPc,
    /// A PC takes it from anything but a PC; a phone or tablet from every device.
    PcFromPhone,
    /// Both of these: it only goes between a phone and a PC.
    PhoneAndPc,
}

/// Who takes a message in a visit, when a PC rang a sleeping iPhone (`crate::node`'s `visit`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum InVisit {
    Nobody,
    /// The PC: only the question what waits.
    Pc,
    /// The iPhone: only what can be queued for it.
    IPhone,
    Both,
}

/// What a message type may do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Rules {
    pub(crate) runs: Runs,
    pub(crate) weight: Weight,
    pub(crate) takes: Takes,
    /// It holds a whole state: each replaces what the other side had of it, so an identical one
    /// sent again on the same session changes nothing there. Never a request or a reply.
    pub(crate) state: bool,
    pub(crate) visit: InVisit,
}

const fn rules(runs: Runs, weight: Weight, takes: Takes) -> Rules {
    Rules { runs, weight, takes, state: false, visit: InVisit::Nobody }
}

impl Rules {
    const fn state(self) -> Rules {
        Rules { state: true, ..self }
    }

    const fn in_visit(self, visit: InVisit) -> Rules {
        Rules { visit, ..self }
    }
}

/// The rules of message type `t`, or `None` for one this version doesn't know (newer
/// devices send them).
pub(crate) fn rules_of(t: &str) -> Option<Rules> {
    Some(match t {
        // The connection itself, and answers. `hello` and `pair.*` only come before a session.
        types::HELLO => rules(InOrder, Light, Everyone),
        types::HELLO_UPDATE => rules(InOrder, Light, Everyone).state(),
        types::PING => rules(InOrder, Light, Everyone).in_visit(InVisit::Both),
        types::PONG => rules(InOrder, Light, Everyone),
        types::OK => rules(InOrder, Light, Everyone),
        types::ERROR => rules(InOrder, Light, Everyone),
        types::STREAM => rules(InOrder, Light, Everyone),
        types::EVENT_BATTERY => rules(InOrder, Light, Everyone).state(),
        types::EVENT_DEVICE => rules(InOrder, Light, Everyone),
        types::EVENT_UPDATE => rules(InOrder, Light, Everyone),
        types::DEVICE_RING => rules(InOrder, Light, Everyone),
        types::DEVICE_RING_STOPPED => rules(InOrder, Light, Everyone),
        types::PERM_ASK => rules(InOrder, Light, Everyone),

        // The phone's owner answers a biometric prompt.
        types::UNLOCK_ENROLL => rules(Beside, Light, PhoneFromPc),
        types::UNLOCK_WRAPPED => rules(InOrder, Light, PhoneFromPc),
        types::UNLOCK_REQUEST => rules(Beside, Light, PhoneFromPc),
        types::UNLOCK_RELEASE => rules(InOrder, Light, PhoneFromPc),
        types::UNLOCK_FROM_PHONE => rules(InOrder, Light, PhoneFromPc),
        types::UNLOCK_FORGET => rules(InOrder, Light, PhoneFromPc),
        types::LINUX_UNLOCK_ENROLL => rules(Beside, Light, PhoneFromPc),
        types::LINUX_UNLOCK_ENROLLED => rules(InOrder, Light, PhoneFromPc),
        types::LINUX_UNLOCK_SIGN => rules(Beside, Light, PhoneFromPc),
        types::LINUX_UNLOCK_SIGNED => rules(InOrder, Light, PhoneFromPc),
        types::LINUX_UNLOCK_FORGET => rules(Beside, Light, PhoneFromPc),
        types::LINUX_UNLOCK_CANCEL => rules(InOrder, Light, PhoneFromPc),
        // Waits a moment for the connection's direct path.
        types::LINUX_UNLOCK_FROM_PHONE => rules(Beside, Light, PhoneAndPc),

        types::SEND_HELPER_SET => rules(InOrder, Light, PcFromPhone),
        types::SEND_HELPER_CLEAR => rules(InOrder, Light, PcFromPhone),
        types::SEND_NOTE => rules(InOrder, Light, Everyone),

        types::DOORBELL_VISIT => rules(InOrder, Light, PhoneAndPc).in_visit(InVisit::Pc),
        types::DOORBELL_WAITING => rules(InOrder, Light, PhoneFromPc),
        types::DOORBELL_ENOUGH => rules(InOrder, Light, PhoneAndPc).in_visit(InVisit::Pc),

        types::PAIR_REQUEST => rules(InOrder, Light, Everyone),
        types::PAIR_ACCEPT => rules(InOrder, Light, Everyone),
        types::PAIR_COMMIT => rules(InOrder, Light, Everyone),
        types::PAIR_NONCE => rules(InOrder, Light, Everyone),
        types::PAIR_REVEAL => rules(InOrder, Light, Everyone),
        types::PAIR_CONFIRM => rules(InOrder, Light, Everyone),
        types::PAIR_DONE => rules(InOrder, Light, Everyone),
        types::PAIR_STORED => rules(InOrder, Light, Everyone),
        types::PAIR_REVOKE => rules(InOrder, Light, Everyone),

        // Notifications, notes and the clipboard: every device shares these.
        types::NOTIFY_SNAPSHOT => rules(InOrder, Light, Everyone).state(),
        types::NOTIFY_POSTED => rules(InOrder, Light, Everyone),
        types::NOTIFY_POSTED_SAME_PICTURES => rules(InOrder, Light, Everyone),
        types::NOTIFY_REMOVED => rules(InOrder, Light, Everyone),
        types::NOTIFY_SYNC => rules(InOrder, Light, Everyone),
        types::NOTIFY_HOLD => rules(InOrder, Light, Everyone).state(),
        types::NOTIFY_HIDE => rules(InOrder, Light, Everyone).state(),

        types::CHAT_MESSAGE => rules(InOrder, Light, Everyone).in_visit(InVisit::IPhone),
        types::CHAT_EDIT => rules(InOrder, Light, Everyone).in_visit(InVisit::IPhone),
        types::CHAT_DELETE => rules(InOrder, Light, Everyone).in_visit(InVisit::IPhone),
        types::CLIP_SET => rules(InOrder, Light, Everyone).in_visit(InVisit::IPhone),
        types::NOTIFY_DISMISS => rules(Beside, Light, Everyone),
        types::NOTIFY_ACTION => rules(Beside, Light, Everyone),

        // Media. What's played goes on streams.
        types::MEDIA_STATE => rules(InOrder, Light, PhoneFromPc).state(),
        types::MEDIA_SYNC => rules(InOrder, Light, PhoneFromPc),
        types::MEDIA_COMMAND => rules(InOrder, Light, PhoneAndPc),
        types::MEDIA_WATCH => rules(InOrder, Heavy, PhoneFromPc),
        types::MEDIA_FILE => rules(InOrder, Heavy, PhoneFromPc),
        types::MEDIA_FILE_META => rules(InOrder, Heavy, PhoneFromPc),

        // A PC's power, sound, radios and Deck answer a phone, not another PC.
        types::PC_POWER => rules(Beside, Light, PcFromPhone),
        types::PC_WAKE_INFO => rules(InOrder, Light, Everyone),
        types::LINK_OPEN => rules(Beside, Light, Everyone).in_visit(InVisit::IPhone),
        types::LINK_REST => rules(InOrder, Light, Everyone),
        types::TASK_NOTIFY => rules(InOrder, Light, Everyone).in_visit(InVisit::IPhone),

        // Photos, calls, contacts and texts: a phone gives them to a PC only. Commands whose order
        // matters (unmute after mute) stay in order.
        types::PHOTOS_NEW => rules(InOrder, Heavy, PhoneFromPc),
        types::PHOTOS_ALBUMS => rules(Beside, Heavy, PhoneFromPc),
        types::PHOTOS_ALBUMS_LIST => rules(InOrder, Heavy, PhoneFromPc),
        types::PHOTOS_LIST => rules(Beside, Heavy, PhoneFromPc),
        types::PHOTOS_ITEMS => rules(InOrder, Heavy, PhoneFromPc),
        types::PHOTOS_THUMBS => rules(Beside, Heavy, PhoneFromPc),
        types::PHOTOS_THUMBS_LIST => rules(InOrder, Heavy, PhoneFromPc),
        types::PHOTOS_GET => rules(Beside, Heavy, PhoneFromPc),
        types::PHOTOS_SENDING => rules(InOrder, Heavy, PhoneFromPc),
        types::PHOTOS_READ => rules(InOrder, Heavy, PhoneFromPc),
        types::PHOTOS_READ_META => rules(InOrder, Heavy, PhoneFromPc),
        types::PHOTOS_CHANGED => rules(InOrder, Heavy, PhoneFromPc),
        types::PHOTOS_BACKUP_NOW => rules(InOrder, Heavy, PhoneFromPc),
        types::PHOTOS_BACKUP_STATE => rules(InOrder, Heavy, PhoneFromPc),
        // Up to 24 photos, each asked of Android by itself.
        types::PHOTOS_DELETE => rules(Beside, Heavy, PhoneFromPc),
        types::PHOTOS_DELETED => rules(InOrder, Heavy, PhoneFromPc),

        types::CALL_STATE => rules(InOrder, Light, PhoneFromPc),
        types::CALL_ACTION => rules(InOrder, Light, PhoneFromPc),
        types::CALL_LOG => rules(Beside, Light, PhoneFromPc),
        types::CALL_LOG_CHANGED => rules(InOrder, Light, PhoneFromPc),
        types::CALL_DIAL => rules(Beside, Light, PhoneFromPc),
        types::CALL_SIMS => rules(Beside, Light, PhoneFromPc),
        // A call's sound goes on streams.
        types::CALL_AUDIO_START => rules(Queued(Line::CallSound), Heavy, PhoneFromPc),
        types::CALL_AUDIO_STOP => rules(Queued(Line::CallSound), Heavy, PhoneFromPc),
        types::CALL_AUDIO_APP_START => rules(Queued(Line::CallSound), Heavy, PhoneFromPc),
        // An app's voice chat can't move over Bluetooth, so no list of them. The phone asks its
        // Elevated helper, which may take 6 s.
        types::CALL_AUDIO_APPS => rules(Beside, Heavy, PhoneFromPc),
        // The call sound check plays sound both ways.
        types::CALL_AUDIO_TEST_START => rules(Queued(Line::CallSound), Heavy, PhoneFromPc),
        types::CALL_AUDIO_TEST_STOP => rules(Queued(Line::CallSound), Heavy, PhoneFromPc),

        types::CONTACTS_LIST => rules(Beside, Light, PhoneFromPc),
        types::CONTACTS_CHANGED => rules(InOrder, Light, PhoneFromPc),

        types::SMS_THREADS => rules(Beside, Light, PhoneFromPc),
        types::SMS_MESSAGES => rules(Beside, Light, PhoneFromPc),
        types::SMS_SEND => rules(Beside, Light, PhoneFromPc),
        // Picture messages: their parts.
        types::SMS_PART => rules(Beside, Heavy, PhoneFromPc),
        types::SMS_CHANGED => rules(InOrder, Light, PhoneFromPc),
        types::SMS_SIMS => rules(Beside, Light, PhoneFromPc),
        types::SMS_MARK_READ => rules(Beside, Light, PhoneFromPc),
        types::SMS_MARK_UNREAD => rules(Beside, Light, PhoneFromPc),
        types::SMS_DELETE => rules(Beside, Light, PhoneFromPc),
        types::SMS_SEARCH => rules(Beside, Light, PhoneFromPc),

        // A backup reads the whole of a phone's messages and call history.
        types::BACKUP_LIST => rules(Beside, Heavy, PhoneFromPc),
        types::BACKUP_PART => rules(Beside, Heavy, PhoneFromPc),
        types::BACKUP_CONTACTS => rules(Beside, Heavy, PhoneFromPc),

        // Screens, windows and the pointer. One phone's screen on another lets a few of these in
        // beside this, for what its user allowed (`crate::phone_screen`).
        types::MIRROR_START => rules(Beside, Heavy, PhoneFromPc),
        types::MIRROR_STOP => rules(InOrder, Heavy, PhoneFromPc),
        types::MIRROR_POWER => rules(InOrder, Heavy, PhoneFromPc),
        types::MIRROR_ROTATE => rules(InOrder, Heavy, PhoneFromPc),
        types::MIRROR_SOUND => rules(InOrder, Heavy, PhoneFromPc),
        types::MIRROR_VOLUME => rules(InOrder, Heavy, PhoneFromPc),
        types::MIRROR_LISTEN_ASK => rules(InOrder, Heavy, PhoneFromPc),
        types::MIRROR_VIEW_ASK => rules(InOrder, Heavy, PhoneAndPc),
        types::MIRROR_KEYFRAME => rules(InOrder, Heavy, PhoneFromPc),
        types::MIRROR_OPEN_NOTIFICATION => rules(InOrder, Heavy, PhoneFromPc),
        types::MIRROR_RESIZE => rules(InOrder, Heavy, PhoneFromPc),
        types::MIRROR_INPUT => rules(Live, Heavy, PhoneFromPc),
        types::MIRROR_APPS => rules(Beside, Heavy, PhoneFromPc),
        // The phone draws a batch of icons.
        types::MIRROR_APP_ICONS => rules(Beside, Heavy, PhoneFromPc),
        types::MIRROR_APP_ICONS_LIST => rules(InOrder, Heavy, PhoneFromPc),
        // The phone waits up to 8 s for the app to be gone.
        types::MIRROR_APP_UNINSTALL => rules(Beside, Heavy, PhoneFromPc),
        // The phone runs a command and checks it worked.
        types::MIRROR_APP_MANAGE => rules(Beside, Heavy, PhoneFromPc),
        types::MIRROR_NOTICE => rules(InOrder, Heavy, PhoneFromPc),
        // A Windows PC captures a preview of each screen or window.
        types::MIRROR_DISPLAYS => rules(Beside, Heavy, PhoneFromPc),
        types::MIRROR_WINDOWS => rules(Beside, Heavy, PhoneFromPc),
        types::MIRROR_MOUSE => rules(Live, Heavy, PhoneFromPc),

        types::POINTER_ENTER => rules(InOrder, Heavy, PhoneFromPc),
        types::POINTER_MOVE => rules(Live, Heavy, PhoneFromPc),
        types::POINTER_MOTION => rules(Live, Heavy, PhoneFromPc),
        types::POINTER_ACT => rules(Live, Heavy, PhoneFromPc),
        // Android's helper can take up to 2 s to say; on the stream that stalled the pointer (#1455).
        types::POINTER_WHERE => rules(Beside, Heavy, PhoneFromPc),
        types::POINTER_LEAVE => rules(InOrder, Heavy, PhoneFromPc),

        types::REMOTE_CHECK => rules(InOrder, Light, Everyone),
        types::REMOTE_INPUT => rules(Live, Light, Everyone),
        types::REMOTE_RUMBLE => rules(InOrder, Light, PhoneFromPc),

        types::PHONE_TOGGLES => rules(InOrder, Light, PhoneFromPc).state(),
        types::PHONE_TOGGLE_SET => rules(Queued(Line::PhoneToggles), Light, PhoneFromPc),

        types::DECK_LAYOUT => rules(InOrder, Light, PhoneFromPc).state(),
        types::DECK_STATE => rules(InOrder, Light, PhoneFromPc).state(),
        types::DECK_PRESS => rules(InOrder, Light, PhoneAndPc),
        types::DECK_IMAGE => rules(InOrder, Light, PhoneAndPc),
        types::DECK_IMAGE_DATA => rules(InOrder, Light, PhoneFromPc),
        types::PC_AUDIO_SET => rules(Queued(Line::Sound), Light, PcFromPhone),

        types::BRIDGE_STATE => rules(InOrder, Light, PhoneFromPc).state(),
        // Starting Bluetooth can take seconds.
        types::DOORBELL_SETUP => rules(Beside, Light, PhoneAndPc),
        types::DOORBELL_OFFER => rules(InOrder, Light, PhoneFromPc),
        types::DOORBELL_FORGET => rules(InOrder, Light, PhoneAndPc),

        types::PC_OUTPUTS_WATCH => rules(InOrder, Light, PhoneAndPc),
        types::PC_OUTPUTS => rules(InOrder, Light, PhoneFromPc),
        types::PC_OUTPUT_SET => rules(Queued(Line::Sound), Light, PcFromPhone),
        types::PC_BACKLIGHTS_WATCH => rules(InOrder, Light, PhoneAndPc),
        types::PC_BACKLIGHTS => rules(InOrder, Light, PhoneFromPc),
        types::PC_BACKLIGHT_SET => rules(Queued(Line::Screens), Light, PcFromPhone),
        types::PC_RADIO_SET => rules(Queued(Line::Radios), Light, PcFromPhone),

        // A device's folders. No kind of device is asked for here: a phone's storage has its own
        // switch, off until turned on, for a paired phone too.
        types::STORAGE_LIST => rules(Folders, Heavy, Everyone),
        types::STORAGE_ENTRIES => rules(InOrder, Heavy, Everyone),
        types::STORAGE_READ => rules(InOrder, Heavy, Everyone),
        types::STORAGE_READ_META => rules(InOrder, Heavy, Everyone),
        types::STORAGE_WRITE => rules(InOrder, Heavy, Everyone),
        types::STORAGE_WRITE_ACCEPT => rules(InOrder, Heavy, Everyone),
        types::STORAGE_WRITE_DONE => rules(InOrder, Heavy, Everyone),
        types::STORAGE_MKDIR => rules(Folders, Heavy, Everyone),
        types::STORAGE_RENAME => rules(Folders, Heavy, Everyone),
        types::STORAGE_DELETE => rules(Folders, Heavy, Everyone),
        types::STORAGE_CHANGED => rules(InOrder, Heavy, Everyone),
        types::STORAGE_THUMB => rules(Folders, Heavy, Everyone),
        types::STORAGE_THUMB_DATA => rules(InOrder, Heavy, Everyone),

        types::ELEVATED_USB_START => rules(Beside, Heavy, PcFromPhone),
        types::ELEVATED_USB_READY => rules(InOrder, Heavy, PhoneFromPc),
        // The PC asks its adb, which may take a while.
        types::ADB_PROVE => rules(Beside, Light, PcFromPhone),
        types::MIC_START => rules(InOrderOrAsks, Heavy, PhoneFromPc),
        types::MIC_STOP => rules(InOrder, Heavy, PhoneFromPc),

        types::DIAG_ASK => rules(Beside, Light, Everyone),
        types::DIAG_PART => rules(InOrder, Light, Everyone),
        types::DIAG_LOG => rules(InOrder, Light, Everyone),
        types::DIAG_LINK_ASK => rules(InOrder, Light, Everyone),
        types::DIAG_LINK_DONE => rules(InOrder, Light, Everyone),

        types::WEBCAM_START => rules(Beside, Heavy, PhoneFromPc),
        types::WEBCAM_STOP => rules(InOrder, Heavy, PhoneFromPc),
        types::WEBCAM_KEYFRAME => rules(InOrder, Heavy, PhoneFromPc),
        types::WEBCAM_OK => rules(InOrder, Heavy, PhoneFromPc),
        types::WEBCAM_CONTROL => rules(InOrder, Heavy, PhoneFromPc),
        types::WEBCAM_CONTROLS => rules(InOrder, Heavy, PcFromPhone),
        types::CAMERA_CAPTURE_REQUEST => rules(Beside, Heavy, PhoneFromPc),
        types::CAMERA_CAPTURE_OK => rules(InOrder, Heavy, PhoneFromPc),
        types::CAMERA_CAPTURE_CANCEL => rules(InOrder, Heavy, PhoneFromPc),

        types::FILES_RESUME => rules(InOrder, Heavy, Everyone),
        types::FILES_CANCEL => rules(InOrder, Heavy, Everyone),
        types::FILES_PAUSED => rules(InOrder, Heavy, Everyone),

        types::WAKE_RELAY => rules(Beside, Light, Everyone),
        types::WIFI_OFFER => rules(InOrder, Light, PhoneAndPc),
        types::WIFI_KEY => rules(InOrder, Light, PhoneFromPc),
        types::WIFI_RESULT => rules(InOrder, Light, PhoneFromPc),
        types::WIFI_CANCEL => rules(InOrder, Light, PhoneFromPc),
        types::AUDIO_PCM => rules(Live, Heavy, PhoneFromPc),
        types::WALLPAPER_WATCH => rules(InOrder, Heavy, PhoneFromPc),
        types::WALLPAPER_IMAGE => rules(InOrder, Heavy, PhoneFromPc).state(),

        // A Windows PC's administrator prompt, shown on the phone: pictures, and taps that are no
        // good late.
        types::SD_HELLO => rules(InOrder, Heavy, PhoneFromPc),
        types::SD_JOIN => rules(InOrder, Heavy, PhoneAndPc),
        types::SD_PACKET => rules(InOrder, Heavy, PhoneAndPc),
        types::SD_END => rules(InOrder, Heavy, PhoneAndPc),
        types::SD_ENROLL_START => rules(InOrder, Heavy, PhoneFromPc),
        types::SD_ENROLL_PHONE => rules(InOrder, Heavy, PhoneAndPc),
        types::SD_ENROLL_HOST => rules(InOrder, Heavy, PhoneFromPc),
        types::SD_ENROLL_DONE => rules(InOrder, Heavy, PhoneAndPc),
        types::SD_ENROLL_END => rules(InOrder, Heavy, PhoneAndPc),

        // The phone judges how near its PC is, and says so. These have their names beside what
        // they carry, not in `types`.
        proximity::STATE => rules(InOrder, Light, PhoneAndPc).state(),
        proximity::WATCH => rules(InOrder, Light, PhoneFromPc).state(),
        proximity::BEACON_STATE => rules(InOrder, Light, PhoneFromPc).state(),
        proximity::ASK => rules(InOrder, Light, PhoneFromPc),
        crate::beacon::KEY_MSG => rules(InOrder, Light, PhoneFromPc),

        _ => return None,
    })
}

/// How message `t` is handled. One this version doesn't know is answered at once, and never
/// gets to a handler.
pub(crate) fn runs(t: &str) -> Runs {
    rules_of(t).map_or(InOrder, |rules| rules.runs)
}
