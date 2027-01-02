// SPDX-License-Identifier: MPL-2.0

use super::*;
use crate::{DeviceId, ErrorCode};
use serde::{Deserialize, Serialize};

/// Message type names (the envelope's `t` field).
pub mod types {
    pub const HELLO: &str = "hello";
    pub const HELLO_UPDATE: &str = "hello.update";
    pub const PING: &str = "ping";
    pub const PONG: &str = "pong";
    pub const OK: &str = "ok";
    pub const ERROR: &str = "error";
    pub const STREAM: &str = "stream";
    pub const EVENT_BATTERY: &str = "event.battery";
    pub const EVENT_DEVICE: &str = "event.device";
    pub const EVENT_UPDATE: &str = "event.update";
    pub const DEVICE_RING: &str = "device.ring";
    pub const DEVICE_RING_STOPPED: &str = "device.ring_stopped";
    /// Asks the other device to show where the user allows something there
    /// (docs/protocol/v0.md §7.5). Sent only to a device offering `perm.ask`.
    pub const PERM_ASK: &str = "perm.ask";
    pub const UNLOCK_ENROLL: &str = "unlock.enroll";
    pub const UNLOCK_WRAPPED: &str = "unlock.wrapped";
    pub const UNLOCK_REQUEST: &str = "unlock.request";
    pub const UNLOCK_RELEASE: &str = "unlock.release";
    pub const UNLOCK_FROM_PHONE: &str = "unlock.from-phone";
    pub const UNLOCK_FORGET: &str = "unlock.forget";
    pub const LINUX_UNLOCK_ENROLL: &str = "unlock.linux.v1.enroll";
    pub const LINUX_UNLOCK_ENROLLED: &str = "unlock.linux.v1.enrolled";
    pub const LINUX_UNLOCK_SIGN: &str = "unlock.linux.v1.sign";
    pub const LINUX_UNLOCK_SIGNED: &str = "unlock.linux.v1.signed";
    pub const LINUX_UNLOCK_FORGET: &str = "unlock.linux.v1.forget";
    pub const LINUX_UNLOCK_CANCEL: &str = "unlock.linux.v1.cancel";
    pub const LINUX_UNLOCK_FROM_PHONE: &str = "unlock.linux.v1.from-phone";
    /// iPhone → PC: take what my share sheet sends with this key. A new one replaces it.
    pub const SEND_HELPER_SET: &str = "send.helper.set";
    /// iPhone → PC: my share sheet has no key any more.
    pub const SEND_HELPER_CLEAR: &str = "send.helper.clear";
    /// iPhone → PC, on a stream of its own: the text or link that follows, by its ID.
    pub const SEND_NOTE: &str = "send.note";
    /// iPhone → PC, over [`crate::ALPN_VISIT`]: what waits for me?
    pub const DOORBELL_VISIT: &str = "doorbell.visit";
    /// The PC's answer to it.
    pub const DOORBELL_WAITING: &str = "doorbell.waiting";
    /// iPhone → PC, in a visit: hand over nothing more. Answered once nothing is under way.
    pub const DOORBELL_ENOUGH: &str = "doorbell.enough";

    pub const PAIR_REQUEST: &str = "pair.request";
    pub const PAIR_ACCEPT: &str = "pair.accept";
    pub const PAIR_COMMIT: &str = "pair.commit";
    pub const PAIR_NONCE: &str = "pair.nonce";
    pub const PAIR_REVEAL: &str = "pair.reveal";
    pub const PAIR_CONFIRM: &str = "pair.confirm";
    pub const PAIR_DONE: &str = "pair.done";
    /// The host's last word: it stored the pairing. Only to an initiator that reads it
    /// (`PairConfirmed::reads_stored`).
    pub const PAIR_STORED: &str = "pair.stored";
    pub const PAIR_REVOKE: &str = "pair.revoke";

    pub const NOTIFY_SNAPSHOT: &str = "notify.snapshot";
    pub const NOTIFY_POSTED: &str = "notify.posted";
    /// A `notify.posted` without its picture and avatars, the same as last
    /// sent for that key on this session: the receiver keeps the ones it has.
    /// Only to a peer that offers this as a capability.
    pub const NOTIFY_POSTED_SAME_PICTURES: &str = "notify.posted.same_pictures";
    pub const NOTIFY_REMOVED: &str = "notify.removed";
    pub const NOTIFY_SYNC: &str = "notify.sync";
    /// PC to phone: send nothing until told otherwise, or carry on.
    pub const NOTIFY_HOLD: &str = "notify.hold";
    /// PC to phone: the apps hidden on the PC, whose notifications stay on the phone.
    pub const NOTIFY_HIDE: &str = "notify.hide";

    /// A note typed in the chat between two paired devices (#698).
    pub const CHAT_MESSAGE: &str = "chat.message";
    /// A note in that chat, changed by the device that wrote it.
    pub const CHAT_EDIT: &str = "chat.edit";
    /// A note in that chat, deleted by either device.
    pub const CHAT_DELETE: &str = "chat.delete";

    pub const CLIP_SET: &str = "clip.set";
    pub const NOTIFY_DISMISS: &str = "notify.dismiss";
    pub const NOTIFY_ACTION: &str = "notify.action";
    pub const MEDIA_STATE: &str = "media.state";
    pub const MEDIA_SYNC: &str = "media.sync";
    pub const MEDIA_COMMAND: &str = "media.command";
    pub const MEDIA_WATCH: &str = "media.watch";
    pub const MEDIA_FILE: &str = "media.file";
    pub const MEDIA_FILE_META: &str = "media.file.meta";
    pub const PC_POWER: &str = "pc.power";
    pub const PC_WAKE_INFO: &str = "pc.wake_info";
    pub const LINK_OPEN: &str = "link.open";
    /// A phone's screen went off or came on, so an idle link can rest
    /// (docs/protocol/v0.md §7.1.1). Sent only to a device offering `link.rest`.
    pub const LINK_REST: &str = "link.rest";
    pub const TASK_NOTIFY: &str = "task.notify";
    pub const PHOTOS_NEW: &str = "photos.new";
    pub const PHOTOS_ALBUMS: &str = "photos.albums";
    pub const PHOTOS_ALBUMS_LIST: &str = "photos.albums.list";
    pub const PHOTOS_LIST: &str = "photos.list";
    pub const PHOTOS_ITEMS: &str = "photos.items";
    pub const PHOTOS_THUMBS: &str = "photos.thumbs";
    pub const PHOTOS_THUMBS_LIST: &str = "photos.thumbs.list";
    pub const PHOTOS_GET: &str = "photos.get";
    pub const PHOTOS_SENDING: &str = "photos.sending";
    pub const PHOTOS_READ: &str = "photos.read";
    pub const PHOTOS_READ_META: &str = "photos.read.meta";
    pub const PHOTOS_CHANGED: &str = "photos.changed";
    pub const PHOTOS_BACKUP_NOW: &str = "photos.backup.now";
    pub const PHOTOS_BACKUP_STATE: &str = "photos.backup.state";
    pub const PHOTOS_DELETE: &str = "photos.delete";
    pub const PHOTOS_DELETED: &str = "photos.deleted";
    pub const CALL_STATE: &str = "call.state";
    pub const CALL_ACTION: &str = "call.action";
    pub const CALL_LOG: &str = "call.log";
    pub const CALL_LOG_CHANGED: &str = "call.log.changed";
    pub const CALL_DIAL: &str = "call.dial";
    pub const CALL_SIMS: &str = "call.sims";
    pub const CALL_AUDIO_START: &str = "call.audio.start";
    pub const CALL_AUDIO_STOP: &str = "call.audio.stop";
    pub const CALL_AUDIO_APP_START: &str = "call.audio.app.start";
    pub const CALL_AUDIO_APPS: &str = "call.audio.apps";
    pub const CALL_AUDIO_TEST_START: &str = "call.audio.test.start";
    pub const CALL_AUDIO_TEST_STOP: &str = "call.audio.test.stop";
    pub const CONTACTS_LIST: &str = "contacts.list";
    pub const CONTACTS_CHANGED: &str = "contacts.changed";
    pub const SMS_THREADS: &str = "sms.threads";
    pub const SMS_MESSAGES: &str = "sms.messages";
    pub const SMS_SEND: &str = "sms.send";
    pub const SMS_PART: &str = "sms.part";
    pub const SMS_CHANGED: &str = "sms.changed";
    pub const SMS_SIMS: &str = "sms.sims";
    pub const SMS_MARK_READ: &str = "sms.mark_read";
    pub const SMS_MARK_UNREAD: &str = "sms.mark_unread";
    pub const SMS_DELETE: &str = "sms.delete";
    pub const SMS_SEARCH: &str = "sms.search";
    /// PC → phone: a page of the phone's texts, picture messages or call
    /// history, whole rows, for a backup on the PC (#755).
    pub const BACKUP_LIST: &str = "backup.list";
    /// PC → phone: a piece of a picture message's attachment, for a backup.
    pub const BACKUP_PART: &str = "backup.part";
    /// PC → phone: a page of the phone's contacts as vCards, for a backup on
    /// the PC (#1591).
    pub const BACKUP_CONTACTS: &str = "backup.contacts";
    pub const MIRROR_START: &str = "mirror.start";
    pub const MIRROR_STOP: &str = "mirror.stop";
    pub const MIRROR_POWER: &str = "mirror.power";
    pub const MIRROR_ROTATE: &str = "mirror.rotate";
    pub const MIRROR_SOUND: &str = "mirror.sound";
    pub const MIRROR_VOLUME: &str = "mirror.volume";
    /// Phone → PC: play my sound (#398). The PC starts its phone sound as
    /// if its user had turned it on; answered `ok`.
    pub const MIRROR_LISTEN_ASK: &str = "mirror.listen.ask";
    /// Phone → PC: show my screen. The PC asks for it with an ordinary
    /// `mirror.start`; answered `ok`.
    pub const MIRROR_VIEW_ASK: &str = "mirror.view.ask";
    pub const MIRROR_KEYFRAME: &str = "mirror.keyframe";
    /// PC → phone: open a notification's screen in an app window that's
    /// already open (`mirror::NOTIFICATION_LINK`); not answered.
    pub const MIRROR_OPEN_NOTIFICATION: &str = "mirror.open_notification";
    pub const MIRROR_RESIZE: &str = "mirror.resize";
    pub const MIRROR_INPUT: &str = "mirror.input";
    pub const MIRROR_APPS: &str = "mirror.apps";
    /// PC → phone: sharper icons for some of its apps (`AppIconsGet`).
    pub const MIRROR_APP_ICONS: &str = "mirror.apps.icons";
    /// Answer to [`MIRROR_APP_ICONS`] (`AppIconsList`).
    pub const MIRROR_APP_ICONS_LIST: &str = "mirror.apps.icons.list";
    /// PC → phone: uninstall this app (`AppUninstall`); answered `ok` once it's gone.
    pub const MIRROR_APP_UNINSTALL: &str = "mirror.apps.uninstall";
    /// PC → phone: do one thing to one of its apps (`AppManage`, #762);
    /// answered `ok` once the phone checked it's done.
    pub const MIRROR_APP_MANAGE: &str = "mirror.apps.manage";
    pub const MIRROR_NOTICE: &str = "mirror.notice";
    /// Phone → PC: its screens (an empty `MirrorDisplays` asks; answered with one).
    pub const MIRROR_DISPLAYS: &str = "mirror.displays";
    pub const MIRROR_WINDOWS: &str = "mirror.windows";
    /// PC → PC: the viewer's mouse on the screen it sees (`MirrorMouse`), not answered.
    pub const MIRROR_MOUSE: &str = "mirror.mouse";
    pub const POINTER_ENTER: &str = "pointer.enter";
    pub const POINTER_MOVE: &str = "pointer.move";
    /// The mouse's moves as totals (`crate::pointer`): a `PointerMotion`, where a
    /// datagram won't do, and a `PointerAct` for a button or the wheel.
    pub const POINTER_MOTION: &str = "pointer.motion";
    pub const POINTER_ACT: &str = "pointer.act";
    pub const POINTER_WHERE: &str = "pointer.where";
    pub const POINTER_LEAVE: &str = "pointer.leave";
    pub const REMOTE_CHECK: &str = "remote.check";
    pub const REMOTE_INPUT: &str = "remote.input";
    /// PC → phone: how its controller vibrates now (`PadRumble`), not answered.
    pub const REMOTE_RUMBLE: &str = "remote.rumble";
    pub const PHONE_TOGGLES: &str = "phone.toggles";
    pub const PHONE_TOGGLE_SET: &str = "phone.toggle.set";
    pub const DECK_LAYOUT: &str = "deck.layout";
    pub const DECK_STATE: &str = "deck.state";
    pub const DECK_PRESS: &str = "deck.press";
    /// Asks a PC for a Deck tile's image (#490); answered with [`DECK_IMAGE_DATA`].
    pub const DECK_IMAGE: &str = "deck.image";
    pub const DECK_IMAGE_DATA: &str = "deck.image.data";
    pub const PC_AUDIO_SET: &str = "pc.audio.set";
    /// PC to an iPhone: how its Bluetooth bridge to it stands.
    pub const BRIDGE_STATE: &str = "bridge.state";
    /// iPhone to PC: let me find you over Bluetooth, and give me a key
    /// (answered with [`DOORBELL_OFFER`]).
    pub const DOORBELL_SETUP: &str = "doorbell.setup";
    pub const DOORBELL_OFFER: &str = "doorbell.offer";
    /// Either way: the doorbell between the two ended.
    pub const DOORBELL_FORGET: &str = "doorbell.forget";
    /// Phone → PC: starts or stops [`PC_OUTPUTS`].
    pub const PC_OUTPUTS_WATCH: &str = "pc.outputs.watch";
    /// PC → phone: the PC's audio outputs with their volumes, not answered.
    pub const PC_OUTPUTS: &str = "pc.outputs";
    /// Phone → PC: changes one output's volume or mute.
    pub const PC_OUTPUT_SET: &str = "pc.output.set";
    /// Phone → PC: starts or stops [`PC_BACKLIGHTS`].
    pub const PC_BACKLIGHTS_WATCH: &str = "pc.backlights.watch";
    /// PC → phone: the PC's screens with their brightness, not answered.
    pub const PC_BACKLIGHTS: &str = "pc.backlights";
    /// Phone → PC: sets one screen's brightness.
    pub const PC_BACKLIGHT_SET: &str = "pc.backlight.set";
    pub const PC_RADIO_SET: &str = "pc.radio.set";
    pub const STORAGE_LIST: &str = "storage.list";
    pub const STORAGE_ENTRIES: &str = "storage.entries";
    pub const STORAGE_READ: &str = "storage.read";
    pub const STORAGE_READ_META: &str = "storage.read.meta";
    pub const STORAGE_WRITE: &str = "storage.write";
    pub const STORAGE_WRITE_ACCEPT: &str = "storage.write.accept";
    pub const STORAGE_WRITE_DONE: &str = "storage.write.done";
    pub const STORAGE_MKDIR: &str = "storage.mkdir";
    pub const STORAGE_RENAME: &str = "storage.rename";
    pub const STORAGE_DELETE: &str = "storage.delete";
    pub const STORAGE_CHANGED: &str = "storage.changed";
    pub const STORAGE_THUMB: &str = "storage.thumb";
    pub const STORAGE_THUMB_DATA: &str = "storage.thumb.data";
    pub const ELEVATED_USB_START: &str = "elevated.usb.start";
    pub const ELEVATED_USB_READY: &str = "elevated.usb.ready";
    pub const ADB_PROVE: &str = "adb.prove";
    pub const MIC_START: &str = "mic.start";
    pub const MIC_STOP: &str = "mic.stop";
    pub const DIAG_ASK: &str = "diag.ask";
    pub const DIAG_PART: &str = "diag.part";
    pub const DIAG_LOG: &str = "diag.log";
    pub const DIAG_LINK_ASK: &str = "diag.link.ask";
    pub const DIAG_LINK_DONE: &str = "diag.link.done";
    pub const WEBCAM_START: &str = "webcam.start";
    pub const WEBCAM_STOP: &str = "webcam.stop";
    pub const WEBCAM_KEYFRAME: &str = "webcam.keyframe";
    pub const WEBCAM_OK: &str = "webcam.ok";
    pub const WEBCAM_CONTROL: &str = "webcam.control";
    pub const WEBCAM_CONTROLS: &str = "webcam.controls";
    pub const CAMERA_CAPTURE_REQUEST: &str = "camera.capture.request";
    pub const CAMERA_CAPTURE_OK: &str = "camera.capture.ok";
    pub const CAMERA_CAPTURE_CANCEL: &str = "camera.capture.cancel";
    pub const FILES_RESUME: &str = "files.resume";
    pub const FILES_CANCEL: &str = "files.cancel";
    pub const FILES_PAUSED: &str = "files.paused";
    pub const WAKE_RELAY: &str = "wake.relay";
    /// One Wi-Fi network for the other device, without its password (docs/protocol/wifi.md).
    /// Sent only to a device offering `wifi.join`.
    pub const WIFI_OFFER: &str = "wifi.offer";
    /// The password of a network offered to this device, once its user agreed; answered with
    /// the same type.
    pub const WIFI_KEY: &str = "wifi.key";
    /// What became of an offered network; not answered.
    pub const WIFI_RESULT: &str = "wifi.result";
    /// The offer is taken back; not answered.
    pub const WIFI_CANCEL: &str = "wifi.cancel";
    pub const AUDIO_PCM: &str = "audio.pcm";
    /// Asks a phone to send its home-screen wallpaper now and again whenever
    /// it changes, or to stop (`docs/protocol/wallpaper.md`). Sent only to a
    /// phone offering [`super::wallpaper::SEND`].
    pub const WALLPAPER_WATCH: &str = "wallpaper.watch";
    /// A phone's home-screen wallpaper, or why it doesn't send it.
    pub const WALLPAPER_IMAGE: &str = "wallpaper.image";
    /// PC to phone: a UAC consent prompt is up (`SdHostHello`), signed by the SYSTEM helper.
    pub const SD_HELLO: &str = "sd.hello";
    /// Phone to PC: joins that session (`SdPhoneHello`), signed by the enrolled phone.
    pub const SD_JOIN: &str = "sd.join";
    /// Either way: one end-to-end encrypted record (`SdPacket`).
    pub const SD_PACKET: &str = "sd.packet";
    /// Either way: the session is over (`SdEnd`).
    pub const SD_END: &str = "sd.end";
    /// PC to phone: the elevated setup step asks the phone to show a code (`SdEnrollStart`).
    pub const SD_ENROLL_START: &str = "sd.enroll.start";
    /// Phone to PC: the phone's half of the code-based exchange (`SdEnrollPhone`).
    pub const SD_ENROLL_PHONE: &str = "sd.enroll.phone";
    /// PC to phone: the setup step's half and confirmation (`SdEnrollHost`).
    pub const SD_ENROLL_HOST: &str = "sd.enroll.host";
    /// Phone to PC: the phone pinned the host key and confirms (`SdEnrollDone`).
    pub const SD_ENROLL_DONE: &str = "sd.enroll.done";
    /// Either way: enrollment stopped or failed (`SdEnrollEnd`).
    pub const SD_ENROLL_END: &str = "sd.enroll.end";
}

/// What kind of device this is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DeviceKind {
    Phone,
    Tablet,
    Desktop,
    Laptop,
    /// A computer without a screen running `nectarlink daemon` (#731): it
    /// offers only what it really does. Apps before 0.1.7 read it as
    /// `Unknown` and, by its `os`, treat it as a PC.
    Server,
    #[serde(other)]
    Unknown,
}

/// A device's power level (see PLAN.md §4.6). Desktops report `NotApplicable`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PowerLevel {
    Basic,
    Assist,
    Elevated,
    #[serde(rename = "n/a")]
    NotApplicable,
    /// Unknown values (e.g. from a newer peer) are treated as Basic.
    #[serde(other)]
    Unknown,
}

impl PowerLevel {
    /// The level to use for capability decisions.
    pub fn effective(self) -> PowerLevel {
        match self {
            PowerLevel::Unknown => PowerLevel::Basic,
            other => other,
        }
    }
}

/// Limits for measured display geometry (`DeviceInfo.screen`, protocol §5.1).
pub mod screen_limits {
    pub const VERSION: u32 = 1;
    pub const MIN_ASPECT: f32 = 0.2;
    pub const MAX_ASPECT: f32 = 5.0;
    pub const MAX_CORNER_RADIUS: f32 = 0.5;
    pub const MAX_CUTOUTS: usize = 8;
    pub const MAX_CUTOUT_PATH_BYTES: usize = 4096;
}

fn approx_eq_f32(a: f32, b: f32) -> bool {
    a.to_bits() == b.to_bits() || (a - b).abs() <= 1e-5
}

fn round_norm(v: f32) -> f32 {
    (v * 10000.0).round() / 10000.0
}

/// Normalized `[0.0, 1.0]` bounding rectangle on the upright portrait display.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct ScreenRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl PartialEq for ScreenRect {
    fn eq(&self, other: &Self) -> bool {
        approx_eq_f32(self.x, other.x)
            && approx_eq_f32(self.y, other.y)
            && approx_eq_f32(self.w, other.w)
            && approx_eq_f32(self.h, other.h)
    }
}

impl ScreenRect {
    pub fn sanitized(self) -> Option<Self> {
        if !self.x.is_finite()
            || !self.y.is_finite()
            || !self.w.is_finite()
            || !self.h.is_finite()
            || self.w <= 0.0
            || self.h <= 0.0
        {
            return None;
        }
        let x = round_norm(self.x.clamp(0.0, 1.0));
        let y = round_norm(self.y.clamp(0.0, 1.0));
        let w = round_norm(self.w.clamp(0.0, (1.0 - x).max(0.0)));
        let h = round_norm(self.h.clamp(0.0, (1.0 - y).max(0.0)));
        (w > 0.0 && h > 0.0).then_some(Self { x, y, w, h })
    }
}

/// Normalized rounded-corner radii `[tl, tr, br, bl]` as fractions of upright screen width (`0.0..=0.5`).
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct ScreenCorners {
    pub tl: f32,
    pub tr: f32,
    pub br: f32,
    pub bl: f32,
}

impl PartialEq for ScreenCorners {
    fn eq(&self, other: &Self) -> bool {
        approx_eq_f32(self.tl, other.tl)
            && approx_eq_f32(self.tr, other.tr)
            && approx_eq_f32(self.br, other.br)
            && approx_eq_f32(self.bl, other.bl)
    }
}

impl ScreenCorners {
    pub fn sanitized(self) -> Option<Self> {
        if !self.tl.is_finite() || !self.tr.is_finite() || !self.br.is_finite() || !self.bl.is_finite() {
            return None;
        }
        Some(Self {
            tl: round_norm(self.tl.clamp(0.0, screen_limits::MAX_CORNER_RADIUS)),
            tr: round_norm(self.tr.clamp(0.0, screen_limits::MAX_CORNER_RADIUS)),
            br: round_norm(self.br.clamp(0.0, screen_limits::MAX_CORNER_RADIUS)),
            bl: round_norm(self.bl.clamp(0.0, screen_limits::MAX_CORNER_RADIUS)),
        })
    }
}

/// Measured front-display geometry of a phone or tablet (`DeviceInfo.screen`, protocol §5.1).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScreenShape {
    /// Schema version (currently `1`).
    pub v: u32,
    /// Upright display aspect ratio (`width / height`, e.g. `0.45` for 9:20).
    pub aspect: f32,
    /// Measured corner radii as fractions of screen width (`Display.getRoundedCorner()` on API 31+).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub corners: Option<ScreenCorners>,
    /// Measured cutout bounding boxes (`DisplayCutout.getBoundingRects()`, normalized `0.0..=1.0`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cutouts: Vec<ScreenRect>,
    /// Measured cutout vector path (`DisplayCutout.getCutoutPath()` on API 31+, normalized SVG path in `0.0..=1.0`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cutout_path: Option<String>,
}

impl PartialEq for ScreenShape {
    fn eq(&self, other: &Self) -> bool {
        self.v == other.v
            && approx_eq_f32(self.aspect, other.aspect)
            && self.corners == other.corners
            && self.cutouts == other.cutouts
            && self.cutout_path == other.cutout_path
    }
}

impl ScreenShape {
    pub fn sanitized(self) -> Option<Self> {
        if self.v != screen_limits::VERSION
            || !self.aspect.is_finite()
            || !(screen_limits::MIN_ASPECT..=screen_limits::MAX_ASPECT).contains(&self.aspect)
        {
            return None;
        }
        let cutout_path = self.cutout_path.and_then(|s| {
            let trimmed = s.trim();
            if trimmed.is_empty() || trimmed.len() > screen_limits::MAX_CUTOUT_PATH_BYTES {
                return None;
            }
            let valid_chars = trimmed.chars().all(|c| {
                c.is_ascii_digit()
                    || c.is_ascii_whitespace()
                    || matches!(
                        c,
                        'M' | 'L'
                            | 'H'
                            | 'V'
                            | 'C'
                            | 'S'
                            | 'Q'
                            | 'T'
                            | 'A'
                            | 'Z'
                            | 'm'
                            | 'l'
                            | 'h'
                            | 'v'
                            | 'c'
                            | 's'
                            | 'q'
                            | 't'
                            | 'a'
                            | 'z'
                            | '.'
                            | '-'
                            | '+'
                            | ','
                    )
            });
            valid_chars.then(|| trimmed.to_owned())
        });
        let cutouts = self
            .cutouts
            .into_iter()
            .filter_map(ScreenRect::sanitized)
            .take(screen_limits::MAX_CUTOUTS)
            .collect();
        Some(Self {
            v: screen_limits::VERSION,
            aspect: round_norm(self.aspect),
            corners: self.corners.and_then(ScreenCorners::sanitized),
            cutouts,
            cutout_path,
        })
    }
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct DeviceInfo {
    pub name: String,
    pub kind: DeviceKind,
    pub os: String,
    pub os_ver: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// Optional ARGB seed color for Material You sync.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accent: Option<u32>,
    /// Optional measured front-display geometry for phones/tablets.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub screen: Option<ScreenShape>,
    /// Identifies the physical device across app reinstalls (a new identity key each
    /// time), so a re-paired device replaces its old entry instead of appearing twice.
    /// From 0.1.7 a device gives each peer its own one, and only in [`PairConfirmed`]
    /// (or a QR host's `pair.accept`), once the pairing is confirmed; it sends none
    /// here otherwise. 0.1.6 and older send one value to every peer here, which is
    /// still read. In the app's own description it's the install's secret, which the
    /// core never sends (`install_id_from`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub install_id: Option<String>,
    /// The version of its app, only in pairing messages and only from versions that
    /// know devices that sleep (`presence.sleeps`): a device that sleeps doesn't pair
    /// with one that leaves this out (protocol §9.7). Everywhere else [`Hello::app`]
    /// says it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app: Option<String>,
}

/// Never prints the install ID: it tells the device apart for good.
impl std::fmt::Debug for DeviceInfo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DeviceInfo")
            .field("name", &self.name)
            .field("kind", &self.kind)
            .field("os", &self.os)
            .field("os_ver", &self.os_ver)
            .field("model", &self.model)
            .field("accent", &self.accent)
            .field("screen", &self.screen)
            .field("install_id", &self.install_id.is_some())
            .field("app", &self.app)
            .finish()
    }
}

/// A device's name or model, at most, in characters.
pub const MAX_DEVICE_NAME_CHARS: usize = 64;
/// A device's OS name or version, at most, in characters.
pub const MAX_DEVICE_OS_CHARS: usize = 32;

/// Whether `c` is one of the invisible marks that reorder text: with one in it, a name can
/// show reversed (`invoice` + U+202E + `fdp.exe` reads as `invoiceexe.pdf`). Joiners aren't
/// among them; some scripts need those.
pub fn is_direction_mark(c: char) -> bool {
    matches!(c, '\u{061C}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
}

/// `text` without control characters or the invisible marks that reorder
/// text (a name could otherwise show reversed or disguised), cut to
/// `max_chars` and trimmed.
fn clean_device_text(text: &str, max_chars: usize) -> String {
    let clean: String =
        text.chars().filter(|c| !c.is_control() && !is_direction_mark(*c)).take(max_chars).collect();
    clean.trim().to_owned()
}

impl DeviceInfo {
    /// What another device says about itself, made safe to store and show.
    pub fn sanitized(mut self) -> Self {
        self.name = clean_device_text(&self.name, MAX_DEVICE_NAME_CHARS);
        self.os = clean_device_text(&self.os, MAX_DEVICE_OS_CHARS);
        self.os_ver = clean_device_text(&self.os_ver, MAX_DEVICE_OS_CHARS);
        self.model =
            self.model.map(|m| clean_device_text(&m, MAX_DEVICE_NAME_CHARS)).filter(|m| !m.is_empty());
        self.screen = self.screen.and_then(ScreenShape::sanitized);
        self.install_id = self.install_id.filter(|id| is_valid_install_id(id));
        // An odd one is still one: that there is a version at all is what counts.
        self.app = self.app.map(|v| clean_device_text(&v, MAX_DEVICE_OS_CHARS));
        self
    }
}

/// Length of an install ID in hex characters (128 bits).
pub const INSTALL_ID_LEN: usize = 32;

/// Whether `id` is a well-formed install ID: lowercase hex, [`INSTALL_ID_LEN`] long.
pub fn is_valid_install_id(id: &str) -> bool {
    id.len() == INSTALL_ID_LEN && id.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Hello {
    pub proto: u32,
    pub min: u32,
    pub app: String,
    pub device: DeviceInfo,
    #[serde(default)]
    pub caps: Vec<String>,
    pub power: PowerLevel,
    /// The sender's LocalSend certificate fingerprint, when it answers
    /// LocalSend, so the receiver can leave it out of its LocalSend nearby
    /// list: it's reached as a paired device already.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub localsend: Option<String>,
    /// Which account on the sender's computer this is, as this receiver sees it
    /// (see [`PairConfirmed::account`]): how a device paired before 0.1.8 learns it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
    /// Which computer the sender runs on, as this receiver sees it (see
    /// [`PairConfirmed::computer`]): how a device paired before 0.1.9 learns it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub computer: Option<String>,
}

impl Hello {
    /// [`Hello::computer`] when it's well formed, else nothing.
    pub fn computer(&self) -> Option<&str> {
        self.computer.as_deref().filter(|id| is_valid_install_id(id))
    }

    /// [`Hello::account`] when it's well formed, else nothing.
    pub fn account(&self) -> Option<&str> {
        self.account.as_deref().filter(|id| is_valid_install_id(id))
    }

    /// [`Hello::localsend`] when it looks like a certificate fingerprint
    /// (hex, as LocalSend writes a SHA-256), else nothing.
    pub fn localsend_fingerprint(&self) -> Option<&str> {
        self.localsend
            .as_deref()
            .filter(|f| (16..=128).contains(&f.len()) && f.bytes().all(|b| b.is_ascii_hexdigit()))
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct HelloUpdate {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caps: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub power: Option<PowerLevel>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device: Option<DeviceInfo>,
    /// The per-device switches the sender has on for the receiver (the names
    /// in `DEVICE_TOGGLES`), so the receiver can show what's waiting on the
    /// sender. Absent from apps before 0.1.7: the receiver then can't tell.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allows: Option<Vec<String>>,
    /// Whether the sender wants only a USB cable: a session that loses its cable then isn't
    /// taken to the network. Absent from apps before 0.1.8.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usb_only: Option<bool>,
    /// Whether the two devices only reach each other over Bluetooth
    /// (docs/protocol/bluetooth.md). Absent when it was never on, and from apps before 0.1.9.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bluetooth_only: Option<BluetoothOnly>,
}

/// How "Bluetooth only" is set on the sender, for the receiver (`hello.update.bluetooth_only`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BluetoothOnly {
    pub on: bool,
    /// Its user changed it there, and the receiver hasn't said yet that it took that over.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub changed: bool,
}

/// A key for an iPhone's share sheet (docs/protocol/send-helper.md).
pub mod send_helper {
    /// Offered by a PC that takes one.
    pub const CAP: &str = "send.helper";
    /// A text or a link that's taken once, on a stream of [`crate::ALPN_SEND`] or of the
    /// app's session. Files use their own service.
    pub const SERVICE: &str = "send";
    pub const OP_NOTE: &str = "note";
    pub const VERSION: u32 = 0;
}

/// `send.helper.set`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SendHelperSet {
    /// The public half: 32 bytes, as a device's ID.
    #[serde(with = "serde_bytes")]
    pub key: [u8; 32],
}

/// Never prints the key.
impl std::fmt::Debug for SendHelperSet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SendHelperSet").finish_non_exhaustive()
    }
}

/// `send.note`: which text or link follows on this stream.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SendNote {
    /// The sender's own ID for it. One that was taken already isn't taken again.
    pub id: String,
}

impl SendNote {
    pub const MAX_ID_BYTES: usize = 100;

    pub fn is_valid(&self) -> bool {
        !self.id.is_empty()
            && self.id.len() <= Self::MAX_ID_BYTES
            && self.id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'/'))
    }
}

/// `doorbell.visit`: an iPhone asks what waits for it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DoorbellVisit {
    /// It takes the chat's notes in a visit. Up to 0.1.7 no iPhone did.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub notes: bool,
}

/// `doorbell.waiting`: what waits on a PC for an iPhone that visits it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DoorbellWaiting {
    /// Texts, links, notes and small files the PC hands over right after this.
    #[serde(default)]
    pub coming: u32,
    /// Files too big for a visit, and their size together.
    #[serde(default)]
    pub files: u32,
    #[serde(default)]
    pub bytes: u64,
    /// The names of the first of them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub names: Vec<String>,
    /// The PC's user looks for the iPhone.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ring: bool,
    /// The PC's lock screen waits for the iPhone.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unlock: bool,
}

impl DoorbellWaiting {
    pub const MAX_NAMES: usize = 3;

    pub fn is_valid(&self) -> bool {
        self.names.len() <= Self::MAX_NAMES && self.names.iter().all(|name| super::is_valid_file_name(name))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ping {
    /// Sender's monotonic clock in milliseconds.
    pub ts: u64,
}

/// Echoes the `ts` of the matching ping.
pub type Pong = Ping;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Battery {
    pub level: u8,
    pub charging: bool,
    /// "ac", "usb" or "wireless".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugged: Option<String>,
    /// Estimated minutes until full when charging (`BatteryManager.computeChargeTimeRemaining()`), if known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub full_in: Option<u16>,
    /// Cellular signal strength in bars (`0..=4`), if known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cell_bars: Option<u8>,
    /// Cellular network generation/type (`"5G"`, `"LTE"`, `"4G"`, `"3G"`, `"2G"`), if known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cell_type: Option<String>,
    /// Wi-Fi signal strength in bars (`0..=4`), if connected to Wi-Fi and known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wifi_bars: Option<u8>,
    /// The phone's own charging limits (#1219), when it has them on and wants
    /// its PCs to alert at the same levels: say "unplug" at or above this
    /// percent while plugged in. Absent from apps before 0.1.7, and when the
    /// phone has no upper limit: the receiver then uses its own level.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unplug_at: Option<u8>,
    /// The lower limit: say "plug in" at or below this percent while unplugged.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plug_in_at: Option<u8>,
    /// The phone's battery saver is on: a PC asks less often for what can
    /// wait, such as a synced folder's listing (#1599). Absent when it's off,
    /// and from apps that don't know it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub saver: bool,
}

impl Battery {
    /// What an upper limit can be: below half it isn't a charging limit.
    pub const UNPLUG_AT: std::ops::RangeInclusive<u8> = 50..=100;
    /// What a lower limit can be.
    pub const PLUG_IN_AT: std::ops::RangeInclusive<u8> = 5..=50;

    pub fn sanitized(mut self) -> Self {
        self.level = self.level.min(100);
        if !self.charging {
            self.full_in = None;
        } else if let Some(mins) = self.full_in
            && (mins == 0 || mins > 24 * 60)
        {
            self.full_in = None;
        }
        self.cell_bars = self.cell_bars.map(|b| b.min(4));
        self.cell_type =
            clean_text(self.cell_type.map(|s| s.chars().filter(|c| !c.is_control()).collect()), 8);
        self.wifi_bars = self.wifi_bars.map(|b| b.min(4));
        self.plugged = self.plugged.filter(|p| matches!(p.as_str(), "ac" | "usb" | "wireless"));
        self.unplug_at = self.unplug_at.filter(|l| Self::UNPLUG_AT.contains(l));
        self.plug_in_at = self.plug_in_at.filter(|l| Self::PLUG_IN_AT.contains(l));
        self
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ring {
    pub on: bool,
    /// Identifies a request across reconnects. Older peers only read `on`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RingStopped {
    pub token: u64,
}

/// `perm.ask`: open the place on the receiving device where the user allows
/// `what` (docs/protocol/v0.md §7.5).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PermAsk {
    /// `"power"`, `"permission:<id>"` (an Android permission, e.g.
    /// `permission:contacts`) or `"allow:<toggle>"` (a per-device switch the
    /// receiver has off for the sender, e.g. `allow:storage`).
    pub what: String,
}

impl PermAsk {
    /// The capability a device offers when it handles `perm.ask`.
    pub const CAP: &'static str = "perm.ask";
    const MAX_LEN: usize = 64;

    /// Whether `what` is well formed: one of the three shapes, with a
    /// lowercase `[a-z0-9_]` name. Receivers ignore anything else.
    pub fn is_valid(&self) -> bool {
        let name = |n: &str| {
            !n.is_empty() && n.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        };
        self.what.len() <= Self::MAX_LEN
            && (self.what == "power"
                || self.what.strip_prefix("permission:").is_some_and(name)
                || self.what.strip_prefix("allow:").is_some_and(name))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ErrorBody {
    pub code: ErrorCode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub msg: Option<String>,
}

/// First frame of every non-control stream.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StreamHeader {
    pub svc: String,
    pub op: String,
    pub v: u32,
}

/// An empty body (`{}`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Empty {}

// ---- Pairing (protocol §9) ----

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct PairRequest {
    pub device: DeviceInfo,
    #[serde(with = "serde_bytes")]
    pub proof: Vec<u8>,
}

/// Never prints the proof.
impl std::fmt::Debug for PairRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PairRequest").field("device", &self.device).field("proof", &self.proof.len()).finish()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PairAccept {
    pub device: DeviceInfo,
    /// See [`PairConfirmed::account`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
    /// See [`PairConfirmed::computer`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub computer: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PairCommit {
    pub device: DeviceInfo,
    #[serde(with = "serde_bytes")]
    pub c: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PairNonce {
    pub device: DeviceInfo,
    #[serde(rename = "nB", with = "serde_bytes")]
    pub n_b: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairReveal {
    #[serde(rename = "nA", with = "serde_bytes")]
    pub n_a: Vec<u8>,
}

/// The body of `pair.done` and of the host's last `pair.confirm` (protocol §9.6):
/// what a device tells the other only once the pairing is confirmed. 0.1.6 and
/// older send both empty and ignore what's in them.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairConfirmed {
    /// The sender's install ID as this receiver sees it (see [`DeviceInfo::install_id`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub install_id: Option<String>,
    /// Which account on the sender's computer this is, in the install ID's form and,
    /// like it, made for this receiver alone. Two accounts on one computer share its
    /// install ID; this tells them apart, so pairing one doesn't replace the other.
    /// Absent from phones, and from computers before 0.1.8.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
    /// Which computer this is by its hardware, in the install ID's form and made for this
    /// receiver alone. Two computers with a copy of one Windows share the install ID and
    /// the account; this tells them apart. Absent where the system doesn't tell, and
    /// before 0.1.9.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub computer: Option<String>,
    /// In an initiator's `pair.done`: it waits for `pair.stored` and closes the connection
    /// itself. A version that doesn't say so (before 0.1.9) knows only the host's close.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub reads_stored: bool,
}

impl PairConfirmed {
    /// What a peer said once confirmed, read leniently: a body that isn't one (or
    /// none, from 0.1.6 and older) says nothing, and a malformed ID is dropped.
    pub fn from_envelope(env: &crate::Envelope) -> Self {
        let mut confirmed: Self = env.body().unwrap_or_default();
        confirmed.install_id = confirmed.install_id.filter(|id| is_valid_install_id(id));
        confirmed.account = confirmed.account.filter(|id| is_valid_install_id(id));
        confirmed.computer = confirmed.computer.filter(|id| is_valid_install_id(id));
        confirmed
    }
}

/// A paired device identity as stored in trust stores and exchanged in tests.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PeerIdentity {
    pub id: DeviceId,
    pub device: DeviceInfo,
}
