// SPDX-License-Identifier: MPL-2.0
//! Message bodies for protocol v0 (protocol §5, §7, §9).

use serde::{Deserialize, Serialize};

use crate::{DeviceId, ErrorCode};

/// Width and height from a JPEG's first start-of-frame header, without decoding
/// its pixels. Compressed size alone does not bound what a decoder allocates.
fn jpeg_dimensions(jpeg: &[u8]) -> Option<(u32, u32)> {
    if !jpeg.starts_with(&[0xFF, 0xD8]) {
        return None;
    }
    let mut at = 2usize;
    while at + 2 <= jpeg.len() {
        if jpeg[at] != 0xFF {
            return None;
        }
        while at < jpeg.len() && jpeg[at] == 0xFF {
            at += 1;
        }
        if at >= jpeg.len() {
            return None;
        }
        let marker = jpeg[at];
        at += 1;
        // Standalone markers carry no length.
        if marker == 0x01 || (0xD0..=0xD8).contains(&marker) {
            continue;
        }
        if marker == 0xDA || marker == 0xD9 || at + 2 > jpeg.len() {
            return None;
        }
        let len = usize::from(u16::from_be_bytes([jpeg[at], jpeg[at + 1]]));
        let end = at.checked_add(len)?;
        if len < 2 || end > jpeg.len() {
            return None;
        }
        // Start-of-frame markers, apart from DHT (C4), JPG (C8) and DAC (CC).
        if matches!(marker, 0xC0..=0xCF) && !matches!(marker, 0xC4 | 0xC8 | 0xCC) {
            let components = usize::from(*jpeg.get(at + 7)?);
            if len != 8 + 3 * components || components == 0 {
                return None;
            }
            let height = u32::from(u16::from_be_bytes([jpeg[at + 3], jpeg[at + 4]]));
            let width = u32::from(u16::from_be_bytes([jpeg[at + 5], jpeg[at + 6]]));
            return (width > 0 && height > 0).then_some((width, height));
        }
        at = end;
    }
    None
}

fn valid_jpeg_within(jpeg: &[u8], max_bytes: usize, max_side: u32) -> bool {
    jpeg.len() <= max_bytes
        && jpeg_dimensions(jpeg).is_some_and(|(width, height)| width <= max_side && height <= max_side)
}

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

    pub const PAIR_REQUEST: &str = "pair.request";
    pub const PAIR_ACCEPT: &str = "pair.accept";
    pub const PAIR_COMMIT: &str = "pair.commit";
    pub const PAIR_NONCE: &str = "pair.nonce";
    pub const PAIR_REVEAL: &str = "pair.reveal";
    pub const PAIR_CONFIRM: &str = "pair.confirm";
    pub const PAIR_DONE: &str = "pair.done";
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
    pub const PHOTOS_CHANGED: &str = "photos.changed";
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
    /// PC → phone: a page of the phone's texts, picture messages or call
    /// history, whole rows, for a backup on the PC (#755).
    pub const BACKUP_LIST: &str = "backup.list";
    /// PC → phone: a piece of a picture message's attachment, for a backup.
    pub const BACKUP_PART: &str = "backup.part";
    pub const MIRROR_START: &str = "mirror.start";
    pub const MIRROR_STOP: &str = "mirror.stop";
    pub const MIRROR_POWER: &str = "mirror.power";
    pub const MIRROR_ROTATE: &str = "mirror.rotate";
    pub const MIRROR_SOUND: &str = "mirror.sound";
    pub const MIRROR_VOLUME: &str = "mirror.volume";
    /// Phone → PC: play my sound (#398). The PC starts its phone sound as
    /// if its user had turned it on; answered `ok`.
    pub const MIRROR_LISTEN_ASK: &str = "mirror.listen.ask";
    pub const MIRROR_KEYFRAME: &str = "mirror.keyframe";
    /// PC → phone: open a notification's screen in an app window that's
    /// already open (`mirror::NOTIFICATION_LINK`); not answered.
    pub const MIRROR_OPEN_NOTIFICATION: &str = "mirror.open_notification";
    pub const MIRROR_RESIZE: &str = "mirror.resize";
    pub const MIRROR_INPUT: &str = "mirror.input";
    pub const MIRROR_APPS: &str = "mirror.apps";
    /// PC → phone: uninstall this app (`AppUninstall`); answered `ok` once it's gone.
    pub const MIRROR_APP_UNINSTALL: &str = "mirror.apps.uninstall";
    /// PC → phone: do one thing to one of its apps (`AppManage`, #762);
    /// answered `ok` once the phone checked it's done.
    pub const MIRROR_APP_MANAGE: &str = "mirror.apps.manage";
    pub const MIRROR_NOTICE: &str = "mirror.notice";
    /// Phone → PC: its screens (an empty `MirrorDisplays` asks; answered with one).
    pub const MIRROR_DISPLAYS: &str = "mirror.displays";
    pub const MIRROR_WINDOWS: &str = "mirror.windows";
    pub const POINTER_ENTER: &str = "pointer.enter";
    pub const POINTER_MOVE: &str = "pointer.move";
    pub const POINTER_WHERE: &str = "pointer.where";
    pub const POINTER_LEAVE: &str = "pointer.leave";
    pub const REMOTE_CHECK: &str = "remote.check";
    pub const REMOTE_INPUT: &str = "remote.input";
    pub const PHONE_TOGGLES: &str = "phone.toggles";
    pub const PHONE_TOGGLE_SET: &str = "phone.toggle.set";
    pub const DECK_LAYOUT: &str = "deck.layout";
    pub const DECK_STATE: &str = "deck.state";
    pub const DECK_PRESS: &str = "deck.press";
    /// Asks a PC for a Deck tile's image (#490); answered with [`DECK_IMAGE_DATA`].
    pub const DECK_IMAGE: &str = "deck.image";
    pub const DECK_IMAGE_DATA: &str = "deck.image.data";
    pub const PC_AUDIO_SET: &str = "pc.audio.set";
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
    /// Requests a paired PC's current per-session LAN FTP/FTPS credentials (#1362).
    pub const STORAGE_FTP_INFO: &str = "storage.ftp_info";
    pub const STORAGE_FTP_INFO_REPLY: &str = "storage.ftp_info.reply";
    pub const ELEVATED_USB_START: &str = "elevated.usb.start";
    pub const ELEVATED_USB_READY: &str = "elevated.usb.ready";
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
    pub const CAMERA_CAPTURE_REQUEST: &str = "camera.capture.request";
    pub const CAMERA_CAPTURE_OK: &str = "camera.capture.ok";
    pub const CAMERA_CAPTURE_CANCEL: &str = "camera.capture.cancel";
    pub const FILES_RESUME: &str = "files.resume";
    pub const FILES_CANCEL: &str = "files.cancel";
    pub const WAKE_RELAY: &str = "wake.relay";
    pub const AUDIO_PCM: &str = "audio.pcm";
    /// Asks a phone to send its home-screen wallpaper now and again whenever
    /// it changes, or to stop (`docs/protocol/wallpaper.md`). Sent only to a
    /// phone offering [`super::wallpaper::SEND`].
    pub const WALLPAPER_WATCH: &str = "wallpaper.watch";
    /// A phone's home-screen wallpaper, or why it doesn't send it.
    pub const WALLPAPER_IMAGE: &str = "wallpaper.image";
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

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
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
}

/// A device's name or model, at most, in characters.
pub const MAX_DEVICE_NAME_CHARS: usize = 64;
/// A device's OS name or version, at most, in characters.
pub const MAX_DEVICE_OS_CHARS: usize = 32;

/// `text` without control characters or the invisible marks that reorder
/// text (a name could otherwise show reversed or disguised), cut to
/// `max_chars` and trimmed.
fn clean_device_text(text: &str, max_chars: usize) -> String {
    let is_direction_mark = |c: char| matches!(c, '\u{061C}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}');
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
}

impl Hello {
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

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PairRequest {
    pub device: DeviceInfo,
    #[serde(with = "serde_bytes")]
    pub proof: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PairAccept {
    pub device: DeviceInfo,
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
}

impl PairConfirmed {
    /// What a peer said once confirmed, read leniently: a body that isn't one (or
    /// none, from 0.1.6 and older) says nothing, and a malformed ID is dropped.
    pub fn from_envelope(env: &crate::Envelope) -> Self {
        let mut confirmed: Self = env.body().unwrap_or_default();
        confirmed.install_id = confirmed.install_id.filter(|id| is_valid_install_id(id));
        confirmed
    }
}

// ---- Notifications (docs/protocol/notifications.md) ----

/// Size limits from the notifications spec (§2); senders and receivers both
/// enforce them with [`Notification::sanitized`].
pub mod notify_limits {
    pub const KEY_BYTES: usize = 256;
    pub const ACTION_ID_BYTES: usize = 64;
    pub const TITLE_CHARS: usize = 256;
    pub const TEXT_CHARS: usize = 4096;
    pub const ACTION_TITLE_CHARS: usize = 64;
    pub const ACTIONS: usize = 5;
    pub const ICON_BYTES: usize = 64 * 1024;
    pub const IMAGE_BYTES: usize = 160 * 1024;
    /// A notification picture's longest side, in pixels.
    pub const IMAGE_SIDE: u32 = 512;
    pub const SNAPSHOT_ITEMS: usize = 100;
    pub const LIVE_VERSION: u32 = 1;
    pub const CHIP_CHARS: usize = 32;
    pub const SEGMENTS: usize = 16;
    pub const POINTS: usize = 16;
    pub const CONVERSATION_VERSION: u32 = 1;
    pub const CONVERSATION_MESSAGES: usize = 25;
    pub const SENDER_CHARS: usize = 128;
    pub const AVATAR_BYTES: usize = 16 * 1024;
    /// Apps in a `notify.hide` list.
    pub const HIDDEN_APPS: usize = 1024;
}

fn default_live_v() -> u32 {
    notify_limits::LIVE_VERSION
}

fn default_conversation_v() -> u32 {
    notify_limits::CONVERSATION_VERSION
}

/// One segment of a segmented progress bar (`Notification.ProgressStyle.Segment` on Android 16+).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct LiveSegment {
    /// Relative length of this segment (`> 0`).
    pub length: u32,
    /// Optional RGB/ARGB color; `None` when using the default theme color.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<u32>,
}

/// One milestone point along a progress bar (`Notification.ProgressStyle.Point` on Android 16+).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct LivePoint {
    /// Position along `0..=max`.
    pub position: u32,
    /// Optional RGB/ARGB color; `None` when using the default theme color.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<u32>,
}

/// Live Update metadata on a mirrored notification (`docs/protocol/notifications.md` §2.2).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotificationLive {
    /// Schema version (currently `1`).
    #[serde(default = "default_live_v")]
    pub v: u32,
    /// Current progress (`0..=max`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub progress: Option<u32>,
    /// Maximum progress (`> 0` when determinate progress is present).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<u32>,
    /// True when progress is indeterminate.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub indeterminate: bool,
    /// Short critical status pill text (`Notification.getShortCriticalText()`, e.g. `"5 min"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chip: Option<String>,
    /// Optional segments of an Android 16 `ProgressStyle` bar.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub segments: Vec<LiveSegment>,
    /// Optional milestone points along an Android 16 `ProgressStyle` bar.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub points: Vec<LivePoint>,
    /// True when the notification shows a live elapsed/countdown timer (`EXTRA_SHOW_CHRONOMETER`)
    /// relative to `Notification.when` (Unix milliseconds).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub chronometer: bool,
    /// True when the chronometer counts down toward `Notification.when` (`EXTRA_CHRONOMETER_COUNT_DOWN`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub countdown: bool,
}

impl Default for NotificationLive {
    fn default() -> Self {
        Self {
            v: notify_limits::LIVE_VERSION,
            progress: None,
            max: None,
            indeterminate: false,
            chip: None,
            segments: Vec::new(),
            points: Vec::new(),
            chronometer: false,
            countdown: false,
        }
    }
}

/// Never prints `chip` text in logs (protocol v0 §11).
impl std::fmt::Debug for NotificationLive {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NotificationLive")
            .field("v", &self.v)
            .field("has_chip", &self.chip.is_some())
            .field("progress", &self.progress)
            .field("max", &self.max)
            .field("indeterminate", &self.indeterminate)
            .field("segments", &self.segments.len())
            .field("points", &self.points.len())
            .field("chronometer", &self.chronometer)
            .field("countdown", &self.countdown)
            .finish()
    }
}

impl NotificationLive {
    /// Applies limits and drops unknown schema versions (`v != 1`) or empty metadata.
    pub fn sanitized(mut self) -> Option<Self> {
        use notify_limits::*;
        if self.v != LIVE_VERSION {
            return None;
        }
        self.chip =
            clean_text(self.chip.map(|s| s.chars().filter(|c| !c.is_control()).collect()), CHIP_CHARS);
        self.segments.retain(|s| s.length > 0);
        self.segments.truncate(SEGMENTS);
        self.points.truncate(POINTS);
        if self.indeterminate {
            self.progress = None;
            self.max = None;
            self.segments.clear();
            self.points.clear();
        } else {
            if !self.segments.is_empty() && self.max.unwrap_or(0) == 0 {
                let sum = self.segments.iter().map(|s| s.length).fold(0u32, u32::saturating_add);
                if sum > 0 {
                    self.max = Some(sum);
                }
            }
            if self.max == Some(0) {
                self.max = None;
                self.progress = None;
            }
            if let Some(max) = self.max {
                self.progress = Some(self.progress.unwrap_or(0).min(max));
                self.points.retain(|p| p.position <= max);
            } else {
                self.progress = None;
                self.points.clear();
            }
        }
        if !self.chronometer {
            self.countdown = false;
        }
        if self.progress.is_none()
            && self.max.is_none()
            && !self.indeterminate
            && self.chip.is_none()
            && self.segments.is_empty()
            && self.points.is_empty()
            && !self.chronometer
        {
            return None;
        }
        Some(self)
    }
}

/// One message in a `Notification.MessagingStyle` conversation (`docs/protocol/notifications.md` §2.3).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotificationChatMessage {
    /// Sender display name (`None` when sent by the phone's user).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sender: Option<String>,
    /// Message text.
    pub text: String,
    /// Message timestamp, Unix milliseconds.
    pub time: i64,
    /// True when sent by the phone's user (`MessagingStyle.user` or `Person == null`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub self_sent: bool,
    /// Optional sender avatar (JPEG/PNG, at most [`notify_limits::AVATAR_BYTES`]).
    #[serde(default, skip_serializing_if = "Option::is_none", with = "serde_bytes")]
    pub avatar: Option<Vec<u8>>,
}

/// Never prints sender names or message text (protocol v0 §11).
impl std::fmt::Debug for NotificationChatMessage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NotificationChatMessage")
            .field("time", &self.time)
            .field("self_sent", &self.self_sent)
            .field("has_avatar", &self.avatar.is_some())
            .finish_non_exhaustive()
    }
}

/// `Notification.MessagingStyle` conversation metadata on a mirrored notification (`docs/protocol/notifications.md` §2.3).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotificationConversation {
    /// Schema version (currently `1`).
    #[serde(default = "default_conversation_v")]
    pub v: u32,
    /// Conversation title (group name or 1:1 contact name).
    pub title: String,
    /// True when `MessagingStyle.isGroupConversation` is true.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub group: bool,
    /// Conversation or contact avatar (JPEG/PNG, at most [`notify_limits::AVATAR_BYTES`]).
    #[serde(default, skip_serializing_if = "Option::is_none", with = "serde_bytes")]
    pub avatar: Option<Vec<u8>>,
    /// Messages in chronological order (oldest first, at most [`notify_limits::CONVERSATION_MESSAGES`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub messages: Vec<NotificationChatMessage>,
}

/// Never prints conversation title or messages (protocol v0 §11).
impl std::fmt::Debug for NotificationConversation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NotificationConversation")
            .field("v", &self.v)
            .field("group", &self.group)
            .field("messages", &self.messages.len())
            .field("has_avatar", &self.avatar.is_some())
            .finish_non_exhaustive()
    }
}

impl NotificationConversation {
    /// Applies limits and drops unknown schema versions (`v != 1`) or empty conversations.
    pub fn sanitized(mut self) -> Option<Self> {
        use notify_limits::*;
        if self.v != CONVERSATION_VERSION {
            return None;
        }
        self.title = clean_text(Some(self.title), TITLE_CHARS)?;
        if self.avatar.as_ref().is_some_and(|a| a.is_empty() || a.len() > AVATAR_BYTES) {
            self.avatar = None;
        }
        let mut cleaned = Vec::with_capacity(self.messages.len().min(CONVERSATION_MESSAGES));
        let skip = self.messages.len().saturating_sub(CONVERSATION_MESSAGES);
        for mut m in self.messages.into_iter().skip(skip) {
            let Some(text) = clean_text(Some(m.text), TEXT_CHARS) else {
                continue;
            };
            m.text = text;
            m.sender = if m.self_sent { None } else { clean_text(m.sender, SENDER_CHARS) };
            if m.avatar.as_ref().is_some_and(|a| a.is_empty() || a.len() > AVATAR_BYTES) {
                m.avatar = None;
            }
            cleaned.push(m);
        }
        if cleaned.is_empty() {
            return None;
        }
        self.messages = cleaned;
        Some(self)
    }
}

/// A button on a notification.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotificationAction {
    /// Opaque to the PC.
    pub id: String,
    pub title: String,
    /// Takes text: shown as an inline reply field.
    #[serde(default)]
    pub reply: bool,
}

/// A phone notification, as mirrored to a PC.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Notification {
    /// The phone's ID for it.
    pub key: String,
    /// Package name, e.g. "com.whatsapp".
    pub app: String,
    /// User-visible app name.
    pub app_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// Secondary line, e.g. a conversation or account name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sub: Option<String>,
    /// When it was posted, Unix milliseconds.
    pub when: i64,
    #[serde(default)]
    pub actions: Vec<NotificationAction>,
    /// Arrived without sound or pop-up on the phone.
    #[serde(default)]
    pub silent: bool,
    /// The sender detected a sound for this post. Absent on older senders.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub sounded: bool,
    /// The phone won't let it be dismissed (ongoing, or marked no-clear):
    /// Clear all leaves it, and it has no dismiss of its own. Phones before
    /// this field say nothing, which reads as dismissable.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ongoing: bool,
    /// The app's icon (PNG), sent with an app's first notification per
    /// session.
    #[serde(default, skip_serializing_if = "Option::is_none", with = "serde_bytes")]
    pub icon: Option<Vec<u8>>,
    /// A picture it shows (a photo in a message, a big picture), JPEG.
    #[serde(default, skip_serializing_if = "Option::is_none", with = "serde_bytes")]
    pub image: Option<Vec<u8>>,
    /// Live Update metadata (ongoing progress, timer, or Android 16 Live Update).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub live: Option<NotificationLive>,
    /// `Notification.MessagingStyle` conversation metadata (RCS, WhatsApp, Telegram, Signal, etc.).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conversation: Option<NotificationConversation>,
}

/// Never prints content: notification text must not reach logs (protocol
/// v0 §11).
impl std::fmt::Debug for Notification {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Notification")
            .field("app", &self.app)
            .field("actions", &self.actions.len())
            .field("silent", &self.silent)
            .field("live", &self.live.is_some())
            .field("conversation", &self.conversation.is_some())
            .finish_non_exhaustive()
    }
}

fn truncate_chars(s: &mut String, max: usize) {
    if let Some((cut, _)) = s.char_indices().nth(max) {
        s.truncate(cut);
    }
}

fn clean_text(s: Option<String>, max: usize) -> Option<String> {
    let mut s = s?.trim().to_owned();
    truncate_chars(&mut s, max);
    (!s.is_empty()).then_some(s)
}

impl Notification {
    /// Applies the spec's limits: truncates text, drops extra actions,
    /// oversized icons and malformed actions. `None` if the notification
    /// can't be shown at all (no key, or neither a title nor a text).
    pub fn sanitized(mut self) -> Option<Notification> {
        use notify_limits::*;
        if self.key.is_empty() || self.key.len() > KEY_BYTES {
            return None;
        }
        self.title = clean_text(self.title, TITLE_CHARS);
        self.text = clean_text(self.text, TEXT_CHARS);
        self.sub = clean_text(self.sub, TITLE_CHARS);
        self.live = self.live.and_then(NotificationLive::sanitized);
        self.conversation = self.conversation.and_then(NotificationConversation::sanitized);
        if self.title.is_none() && self.text.is_none() && self.conversation.is_none() {
            return None;
        }
        if self.title.is_none()
            && let Some(conv) = &self.conversation
        {
            self.title = Some(conv.title.clone());
        }
        if self.text.is_none()
            && let Some(conv) = &self.conversation
            && let Some(last) = conv.messages.last()
        {
            self.text = Some(last.text.clone());
        }
        truncate_chars(&mut self.app, TITLE_CHARS);
        truncate_chars(&mut self.app_name, TITLE_CHARS);
        self.actions.retain_mut(|a| {
            truncate_chars(&mut a.title, ACTION_TITLE_CHARS);
            !a.id.is_empty() && a.id.len() <= ACTION_ID_BYTES && !a.title.trim().is_empty()
        });
        self.actions.truncate(ACTIONS);
        if self.icon.as_ref().is_some_and(|i| i.is_empty() || i.len() > ICON_BYTES) {
            self.icon = None;
        }
        if self.image.as_ref().is_some_and(|i| !valid_jpeg_within(i, IMAGE_BYTES, IMAGE_SIDE)) {
            self.image = None;
        }
        Some(self)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotifySnapshot {
    pub items: Vec<Notification>,
}

/// The chat between two paired devices (#698, docs/protocol/chat.md).
pub mod chat {
    /// Takes `chat.message`, `chat.edit` and `chat.delete`.
    pub const CAP: &str = "chat.messages";
    /// A note's ID: up to 64 ASCII letters, digits and `-`.
    pub const ID_BYTES: usize = 64;
    /// A note's text.
    pub const TEXT_CHARS: usize = 8192;

    pub(crate) fn valid_id(id: &str) -> bool {
        !id.is_empty() && id.len() <= ID_BYTES && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
    }

    pub(crate) fn valid_text(text: &str) -> bool {
        !text.trim().is_empty() && text.chars().count() <= TEXT_CHARS
    }
}

/// Body of `chat.message`: a note, by the ID its writer gave it.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatMessage {
    pub id: String,
    pub text: String,
}

/// Never prints the note's text (protocol v0 §11).
impl std::fmt::Debug for ChatMessage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ChatMessage").field("id", &self.id).finish_non_exhaustive()
    }
}

impl ChatMessage {
    pub fn is_valid(&self) -> bool {
        chat::valid_id(&self.id) && chat::valid_text(&self.text)
    }
}

/// Body of `chat.edit`: a note's new text.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatEdit {
    pub id: String,
    pub text: String,
}

/// Never prints the note's text (protocol v0 §11).
impl std::fmt::Debug for ChatEdit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ChatEdit").field("id", &self.id).finish_non_exhaustive()
    }
}

impl ChatEdit {
    pub fn is_valid(&self) -> bool {
        chat::valid_id(&self.id) && chat::valid_text(&self.text)
    }
}

/// Body of `chat.delete`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatDelete {
    pub id: String,
}

impl ChatDelete {
    pub fn is_valid(&self) -> bool {
        chat::valid_id(&self.id)
    }
}

/// Body of `notify.hide`: the apps (package names) hidden on the PC, whose
/// notifications the phone keeps to itself. The whole list each time; an
/// empty one sends everything again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotifyHide {
    pub apps: Vec<String>,
}

impl NotifyHide {
    /// The list within the spec's limits: names as a notification's `app`
    /// can be (1 to 256 characters, no control characters), at most
    /// [`notify_limits::HIDDEN_APPS`] of them, each once.
    pub fn sanitized(self) -> std::collections::BTreeSet<String> {
        use notify_limits::*;
        self.apps
            .into_iter()
            .filter(|app| {
                !app.is_empty() && app.chars().count() <= TITLE_CHARS && !app.chars().any(char::is_control)
            })
            .take(HIDDEN_APPS)
            .collect()
    }
}

/// Body of `notify.hold`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotifyHold {
    pub held: bool,
}

/// Body of `notify.removed` and `notify.dismiss`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotifyKey {
    pub key: String,
}

/// Never prints the key, which names the app and its conversation (protocol v0 §11).
impl std::fmt::Debug for NotifyKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NotifyKey").finish_non_exhaustive()
    }
}

/// Body of `notify.action`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotifyAction {
    pub key: String,
    pub action: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reply: Option<String>,
}

impl std::fmt::Debug for NotifyAction {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NotifyAction").field("action", &self.action).finish_non_exhaustive()
    }
}

// ---- Media (docs/protocol/media.md) ----

/// Limits from docs/protocol/media.md.
pub mod media_limits {
    pub const PLAYERS: usize = 8;
    pub const ID_BYTES: usize = 256;
    pub const TEXT_CHARS: usize = 256;
    pub const ART_KEY_BYTES: usize = 64;
    pub const ART_BYTES: usize = 256 * 1024;
}

/// What a player can be asked to do (`MediaPlayer::actions`,
/// `MediaCommand::action`).
pub mod media_actions {
    pub const PLAY: &str = "play";
    pub const PAUSE: &str = "pause";
    pub const NEXT: &str = "next";
    pub const PREVIOUS: &str = "previous";
    pub const SEEK: &str = "seek";
    pub const ALL: &[&str] = &[PLAY, PAUSE, NEXT, PREVIOUS, SEEK];
}

/// Something playing (or paused) on a device.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MediaPlayer {
    /// The device's ID for the player, stable while it exists (e.g. the
    /// app's package name).
    pub id: String,
    /// User-visible app name.
    pub app: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artist: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub album: Option<String>,
    #[serde(default)]
    pub playing: bool,
    /// Length, milliseconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration: Option<u64>,
    /// Position when this was sent, milliseconds; it moves on in real time
    /// while `playing`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<u64>,
    /// Commands it takes, from [`media_actions`].
    #[serde(default)]
    pub actions: Vec<String>,
    /// Identifies the artwork; the same key means the same picture.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub art_key: Option<String>,
    /// The artwork (JPEG or PNG), sent once per key and session.
    #[serde(default, skip_serializing_if = "Option::is_none", with = "serde_bytes")]
    pub art: Option<Vec<u8>>,
}

/// Never prints what's playing (protocol v0 §11).
impl std::fmt::Debug for MediaPlayer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MediaPlayer")
            .field("id", &self.id)
            .field("playing", &self.playing)
            .field("actions", &self.actions)
            .finish_non_exhaustive()
    }
}

impl MediaPlayer {
    /// Applies the spec's limits. `None` if it can't be shown (no ID, or
    /// nothing to show it by).
    pub fn sanitized(mut self) -> Option<MediaPlayer> {
        use media_limits::*;
        if self.id.is_empty() || self.id.len() > ID_BYTES {
            return None;
        }
        truncate_chars(&mut self.app, TEXT_CHARS);
        self.title = clean_text(self.title, TEXT_CHARS);
        self.artist = clean_text(self.artist, TEXT_CHARS);
        self.album = clean_text(self.album, TEXT_CHARS);
        if self.title.is_none() && self.app.trim().is_empty() {
            return None;
        }
        let mut seen = std::collections::HashSet::new();
        self.actions.retain(|a| media_actions::ALL.contains(&a.as_str()) && seen.insert(a.clone()));
        if let (Some(position), Some(duration)) = (self.position, self.duration) {
            self.position = Some(position.min(duration));
        }
        if self.art_key.as_ref().is_some_and(|k| k.is_empty() || k.len() > ART_KEY_BYTES) {
            self.art_key = None;
        }
        if self.art_key.is_none() || self.art.as_ref().is_some_and(|a| a.is_empty() || a.len() > ART_BYTES) {
            self.art = None;
        }
        Some(self)
    }
}

/// Body of `media.state`: every player, most relevant first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MediaState {
    pub players: Vec<MediaPlayer>,
}

/// Body of `media.command`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MediaCommand {
    pub player: String,
    pub action: String,
    /// For `seek`: where to, milliseconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<u64>,
}

/// Play on phone (`docs/protocol/media.md` §4).
pub mod media_watch {
    /// Offered by phones that show a PC's playback streamed to them.
    pub const WATCH: &str = "media.watch";
    /// Offered by PCs that stream a player's picture and sound on request.
    pub const STREAM: &str = "media.stream";
    /// Stream service and operation for reading an offered file.
    pub const SERVICE: &str = "media";
    pub const OP_FILE: &str = "file";
    pub const VERSION: u32 = 1;
    /// The most one `media.file` read returns.
    pub const MAX_READ: u64 = 4 * 1024 * 1024;
}

/// A video file a PC player plays, offered with `media.watch` for the phone
/// to play itself (`docs/protocol/media.md` §4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WatchFile {
    /// Its file name, for the phone's player to tell the format by.
    pub name: String,
    /// Its size in bytes.
    pub size: u64,
    /// Where the PC had got to, milliseconds.
    #[serde(default)]
    pub position: u64,
}

impl WatchFile {
    pub fn is_valid(&self) -> bool {
        (1..=media_limits::TEXT_CHARS).contains(&self.name.chars().count())
            && is_valid_file_name(&self.name)
            && self.size > 0
    }
}

/// Body of `media.file` on a `media/file` stream: read `length` bytes of
/// the offered file from `offset`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct MediaFileRead {
    pub offset: u64,
    pub length: u64,
}

/// Body of `media.file.meta`: the file's size and how many bytes follow.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct MediaFileMeta {
    pub size: u64,
    pub length: u64,
}

/// Body of `media.watch`: a PC offers to stream what a player of its own
/// plays to the phone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MediaWatch {
    /// The PC's ID for the player, as in `media.state`.
    pub player: String,
    /// What it plays, to show with the offer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// A video file the phone plays itself, read from the PC, instead of
    /// watching the PC's stream.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<WatchFile>,
}

impl MediaWatch {
    pub fn is_valid(&self) -> bool {
        (1..=media_limits::ID_BYTES).contains(&self.player.len())
            && self.title.as_ref().is_none_or(|t| t.chars().count() <= media_limits::TEXT_CHARS)
            && self.file.as_ref().is_none_or(WatchFile::is_valid)
    }
}

// ---- Actions (docs/protocol/actions.md) ----

/// Body of `pc.power`: `lock`, `sleep`, `hibernate` (only to a PC that
/// offers [`pc_power::HIBERNATE`]) or `shutdown` (only to one offering
/// [`pc_power::SHUTDOWN`]) or `restart` (only to one offering [`pc_power::RESTART`])
/// or `screen_off` (only to one offering [`pc_power::SCREEN_OFF`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PcPower {
    pub action: String,
}

pub mod pc_power {
    /// Offered by PCs that can hibernate right now (it can be turned off, or
    /// have nowhere to save to).
    pub const HIBERNATE: &str = "pc.power.hibernate";
    /// Offered by PCs a phone may shut down (D372).
    pub const SHUTDOWN: &str = "pc.power.shutdown";
    /// Offered by PCs a phone may restart.
    pub const RESTART: &str = "pc.power.restart";
    /// Offered by PCs that can turn their screens off and leave everything
    /// else running; the mouse or keyboard turns them back on.
    pub const SCREEN_OFF: &str = "pc.power.screen-off";
}

/// The longest link sent, in bytes.
pub const LINK_MAX_BYTES: usize = 4096;

/// Constants and limits for Wake-on-LAN (`docs/protocol/actions.md` §2.3).
pub mod wake {
    /// Offered by PCs that share their adapter addresses (`pc.wake_info`).
    pub const CAP: &str = "pc.wake";
    /// Maximum hardware addresses in a `pc.wake_info` message.
    pub const MAX_ADAPTERS: usize = 8;
    /// Maximum directed subnet broadcast addresses in a `pc.wake_info` message.
    pub const MAX_BROADCASTS: usize = 16;
    /// Size of a standard Wake-on-LAN magic packet (`6 + 16 * 6`).
    pub const MAGIC_PACKET_BYTES: usize = 102;
    /// Standard UDP ports for Wake-on-LAN magic packets.
    pub const DEFAULT_PORTS: &[u16] = &[9, 7];
}

/// Parses a 6-byte hardware (MAC) address written as `"aa:bb:cc:dd:ee:ff"` or
/// `"AA-BB-CC-DD-EE-FF"`. Rejects all-zero (`00:00:00:00:00:00`) and broadcast
/// (`ff:ff:ff:ff:ff:ff`) addresses.
pub fn parse_mac(s: &str) -> Option<[u8; 6]> {
    let s = s.trim();
    let sep = if s.contains(':') { ':' } else { '-' };
    let mut bytes = [0u8; 6];
    let mut parts = s.split(sep);
    for slot in &mut bytes {
        let part = parts.next()?;
        if part.len() != 2 || !part.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        *slot = u8::from_str_radix(part, 16).ok()?;
    }
    // A multicast address (first octet's low bit set) is no adapter's own.
    if parts.next().is_some() || bytes == [0; 6] || bytes[0] & 1 == 1 {
        return None;
    }
    Some(bytes)
}

/// Formats a 6-byte hardware (MAC) address as lowercase `"aa:bb:cc:dd:ee:ff"`.
pub fn format_mac(mac: &[u8; 6]) -> String {
    format!("{:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x}", mac[0], mac[1], mac[2], mac[3], mac[4], mac[5])
}

/// Builds the standard 102-byte Wake-on-LAN magic packet: 6 bytes of `0xFF`
/// followed by `mac` repeated 16 times.
pub fn magic_packet(mac: &[u8; 6]) -> [u8; wake::MAGIC_PACKET_BYTES] {
    let mut pkt = [0xffu8; wake::MAGIC_PACKET_BYTES];
    for i in 0..16 {
        let start = 6 + i * 6;
        pkt[start..start + 6].copy_from_slice(mac);
    }
    pkt
}

/// Computes the directed IPv4 subnet broadcast address (`ip | !mask`) from an
/// adapter's IPv4 address and on-link prefix length (`1..=30`). Rejects
/// unspecified, loopback, link-local (`169.254.0.0/16`), multicast and
/// broadcast addresses.
pub fn ipv4_broadcast(ip: std::net::Ipv4Addr, prefix_len: u8) -> Option<std::net::Ipv4Addr> {
    if !(1..=30).contains(&prefix_len)
        || ip.is_unspecified()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_multicast()
        || ip.is_broadcast()
    {
        return None;
    }
    let mask = u32::MAX << (32 - u32::from(prefix_len));
    let bcast = std::net::Ipv4Addr::from(u32::from(ip) | !mask);
    (!bcast.is_unspecified() && !bcast.is_loopback() && !bcast.is_multicast()).then_some(bcast)
}

fn parse_wake_broadcast(s: &str) -> Option<std::net::Ipv4Addr> {
    let ip: std::net::Ipv4Addr = s.trim().parse().ok()?;
    if ip.is_unspecified() || ip.is_loopback() || ip.is_link_local() || ip.is_multicast() {
        return None;
    }
    Some(ip)
}

/// Body of `pc.wake_info` (`docs/protocol/actions.md` §2.3): the PC's
/// wake-capable adapter MAC addresses and directed subnet broadcast addresses.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PcWakeInfo {
    /// Hardware addresses (`"aa:bb:cc:dd:ee:ff"`), preferred adapter first.
    /// Empty when the user turned `pc_actions` off for this phone.
    #[serde(default)]
    pub macs: Vec<String>,
    /// Directed IPv4 subnet broadcast addresses (e.g. `"192.168.1.255"`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub broadcasts: Vec<String>,
}

/// Never prints hardware or IP addresses in logs (protocol v0 §11).
impl std::fmt::Debug for PcWakeInfo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PcWakeInfo")
            .field("macs", &self.macs.len())
            .field("broadcasts", &self.broadcasts.len())
            .finish()
    }
}

impl PcWakeInfo {
    pub fn is_valid(&self) -> bool {
        self.macs.len() <= wake::MAX_ADAPTERS
            && self.broadcasts.len() <= wake::MAX_BROADCASTS
            && self.macs.iter().all(|m| parse_mac(m).is_some())
            && self.broadcasts.iter().all(|b| parse_wake_broadcast(b).is_some())
    }

    /// Normalizes MAC addresses to lowercase `"aa:bb:cc:dd:ee:ff"`, filters out
    /// invalid entries, deduplicates preserving order, and enforces protocol
    /// bounds.
    pub fn sanitized(self) -> Self {
        let mut macs = Vec::new();
        for m in self.macs {
            if let Some(bytes) = parse_mac(&m) {
                let norm = format_mac(&bytes);
                if !macs.contains(&norm) {
                    macs.push(norm);
                    if macs.len() >= wake::MAX_ADAPTERS {
                        break;
                    }
                }
            }
        }
        if macs.is_empty() {
            return Self::default();
        }
        let mut broadcasts = Vec::new();
        for b in self.broadcasts {
            if let Some(ip) = parse_wake_broadcast(&b) {
                let norm = ip.to_string();
                if !broadcasts.contains(&norm) {
                    broadcasts.push(norm);
                    if broadcasts.len() >= wake::MAX_BROADCASTS {
                        break;
                    }
                }
            }
        }
        Self { macs, broadcasts }
    }

    /// Encodes as `"mac1,mac2|bcast1,bcast2"` for the `peers.wake_info` column.
    pub fn to_storage_string(&self) -> String {
        let clean = self.clone().sanitized();
        if clean.macs.is_empty() {
            String::new()
        } else {
            format!("{}|{}", clean.macs.join(","), clean.broadcasts.join(","))
        }
    }

    /// Decodes from the `peers.wake_info` column (`None` when empty or invalid).
    pub fn from_storage_str(s: &str) -> Option<Self> {
        let s = s.trim();
        if s.is_empty() {
            return None;
        }
        let (macs_part, bcasts_part) = s.split_once('|').unwrap_or((s, ""));
        let info = Self {
            macs: macs_part.split(',').filter(|p| !p.is_empty()).map(str::to_owned).collect(),
            broadcasts: bcasts_part.split(',').filter(|p| !p.is_empty()).map(str::to_owned).collect(),
        }
        .sanitized();
        (!info.macs.is_empty()).then_some(info)
    }
}

/// Relayed Wake-on-LAN request (`wake.relay`): sent to an online paired peer on
/// the target LAN asking it to broadcast a UDP magic packet for `mac`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WakeRelay {
    pub mac: [u8; 6],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub broadcast: Option<String>,
}

/// Low-latency PCM audio frame (`audio.pcm`) streamed from a PC to a phone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AudioPcmFrame {
    pub sample_rate: u32,
    pub channels: u8,
    #[serde(with = "serde_bytes")]
    pub pcm: Vec<u8>,
}

// ---- Screen mirroring (docs/protocol/mirror.md) ----

pub mod mirror {
    /// Offered by phones that share their screen (with the user's consent).
    pub const CAPTURE: &str = "mirror.capture";
    /// Offered by PCs that show a phone's screen.
    pub const VIEW: &str = "mirror.view";
    pub const SERVICE: &str = "mirror";
    pub const OP_VIDEO: &str = "video";
    pub const VERSION: u32 = 1;
    /// Stream reset code: mirroring stopped.
    pub const STOPPED: u32 = 11;
    /// Offered by phones that take input from the PC while mirrored.
    pub const INPUT: &str = "mirror.input";
    /// Typed text in one message: at most this many bytes.
    pub const MAX_TEXT_BYTES: usize = 4096;
    pub const H264: &str = "h264";
    pub const H265: &str = "h265";
    pub const AV1: &str = "av1";
    /// Offered by a device that can decode HEVC video streams.
    pub const HEVC: &str = "mirror.decode.hevc";
    /// Offered by phones that stream all their sound while mirrored.
    pub const AUDIO: &str = "mirror.audio";
    /// Offered by phones that stream the sound of apps that allow it.
    pub const AUDIO_PLAYBACK: &str = "mirror.audio.playback";
    /// Offered by PCs that play a mirrored phone's sound.
    pub const LISTEN: &str = "mirror.listen";
    /// Offered by PCs a phone may ask to play its sound (`mirror.listen.ask`, #398).
    pub const LISTEN_ASK: &str = "mirror.listen.ask";
    /// Offered by devices that report each video packet as it arrives, and
    /// use those reports to keep what they send from getting ahead of the link.
    pub const PACE: &str = "mirror.pace";
    /// Offered by phones that share their sound on its own, without the
    /// screen (`MirrorStart::sound_only`).
    pub const SOUND: &str = "mirror.sound";
    /// Offered by devices that keep the phone's sound on the PC at its own
    /// volume and share it both ways (`mirror.volume`, #577): the PC's slider,
    /// and the phone's volume keys while its sound plays on the PC.
    pub const VOLUME: &str = "mirror.volume";
    pub const OP_AUDIO: &str = "audio";
    /// 16-bit little-endian PCM, channels interleaved.
    pub const PCM: &str = "pcm_s16le";
    /// Offered by PCs that play a phone's sound sent as Opus ([`OPUS`], #1043).
    /// A phone sends Opus only to a PC that offers it; any other PC gets PCM.
    pub const AUDIO_OPUS: &str = "mirror.audio.opus";
    /// Opus: each frame packet is one Opus packet (RFC 6716), at [`OPUS_RATE`].
    pub const OPUS: &str = "opus";
    /// The rate an Opus sound stream declares and plays at.
    pub const OPUS_RATE: u32 = 48_000;
    /// Offered by phones that run an app on a display of its own, shown in
    /// a window of its own (Elevated).
    pub const VIRTUAL_DISPLAY: &str = "mirror.virtual_display";
    /// Offered with [`VIRTUAL_DISPLAY`] by phones that open a notification's
    /// own screen in an app window: `notification_key` on `mirror.start` and
    /// `mirror.open_notification` (#879). A PC sends neither to a phone
    /// without it.
    pub const NOTIFICATION_LINK: &str = "mirror.notification_link";
    /// Offered by both devices that distinguish secondary Android app profiles
    /// (`user_id` and `profile_kind` on `mirror.apps`, `app_user` on `mirror.start`).
    pub const APP_PROFILES: &str = "mirror.app_profiles";
    /// Android work profile (`profile_kind` on `PhoneApp`).
    pub const PROFILE_WORK: &str = "work";
    /// Cloned or OEM twin profile (`profile_kind` on `PhoneApp`).
    pub const PROFILE_CLONE: &str = "clone";

    /// Whether `kind` is a known secondary app profile kind.
    pub fn is_profile_kind(kind: &str) -> bool {
        matches!(kind, PROFILE_WORK | PROFILE_CLONE)
    }
    /// Offered by phones that uninstall an app a PC asks for (Elevated, D349).
    pub const APP_UNINSTALL: &str = "mirror.apps.uninstall";
    /// Offered with [`APP_UNINSTALL`] by phones that ask the user first, in
    /// Android's own dialog (the Google Play build): the PC says to confirm
    /// on the phone, and the answer may come only after the user did.
    pub const APP_UNINSTALL_ASKS: &str = "mirror.apps.uninstall.ask";
    /// Offered by phones that look after their apps for a PC (Elevated,
    /// #762): `mirror.apps.manage`, and turned-off apps in `mirror.apps`
    /// when a PC asks for them (`AppsQuery::off`).
    pub const APP_MANAGE: &str = "mirror.apps.manage";
    /// Offered with [`APP_MANAGE`] by phones that list every app of their
    /// main user when a PC asks (`AppsQuery::all`): preinstalled ones and
    /// ones without an icon too, and ones removed for the user. They also
    /// take the [`super::app_manage::NEEDS_ALL`] actions: removing an app
    /// for the user, with or without its data, and restoring a preinstalled
    /// one (#762).
    pub const APP_LIST_ALL: &str = "mirror.apps.all";
    /// Apps in a `mirror.apps` answer to a PC that asked for all of them
    /// (`AppsQuery::all`), at most.
    pub const MAX_ALL_APPS: usize = 2000;
    /// Offered by phones that hold several of the PC's fingers down at once
    /// (`pointer` on a `mirror.input` touch, #739): only with the Elevated
    /// shell helper, which injects them as one multi-touch gesture.
    pub const TOUCH_MULTI: &str = "mirror.touch.multi";
    /// The highest finger a `mirror.input` touch may name (ten in all).
    pub const MAX_POINTER: u8 = 9;
    /// Offered by PCs that take the stylus of a phone viewing their screen
    /// as a pen tablet: pressure, tilt, hover, side buttons and eraser, in
    /// pen datagrams (`crate::pen`, docs/protocol/mirror.md §4.2).
    pub const PEN: &str = "mirror.pen";
    /// The session of the phone's own screen; app windows have others.
    pub const SCREEN: u32 = 0;
    /// Apps in a `mirror.apps` answer, at most.
    pub const MAX_APPS: usize = 500;
    /// An app's icon (PNG), at most.
    pub const MAX_ICON_BYTES: usize = 8 * 1024;
    /// Offered by phones that take the PC's mouse over the edge of its screen,
    /// with a pointer of their own (`pointer.*`, docs/protocol/mirror.md).
    pub const POINTER: &str = "mirror.pointer";
    /// `mirror.notice`: the phone refuses the PC's taps and keys (on Xiaomi,
    /// until USB debugging (Security settings) is on).
    pub const NOTICE_INPUT_BLOCKED: &str = "input_blocked";
    /// `mirror.notice`: the PC could not start or continue sharing its screen.
    pub const NOTICE_PC_CAPTURE_FAILED: &str = "pc_capture_failed";
    /// `mirror.notice`: Windows shows its secure desktop on the PC (a UAC
    /// prompt or Ctrl+Alt+Del), which no app running as the user can share or
    /// control. The picture holds and input waits until it's answered on the
    /// PC; `pc_desktop_back` follows (#1110).
    pub const NOTICE_PC_SECURE_SCREEN: &str = "pc_secure_screen";
    /// `mirror.notice`: as `pc_secure_screen`, for the PC's lock screen.
    pub const NOTICE_PC_LOCKED: &str = "pc_locked";
    /// `mirror.notice`: the PC's own desktop is back after `pc_secure_screen`
    /// or `pc_locked`: the picture and input carry on.
    pub const NOTICE_PC_DESKTOP_BACK: &str = "pc_desktop_back";
    /// `mirror.notice` for session 0: the phone's own screen, turned off for
    /// this mirroring (`MirrorStart::screen_off`, `mirror.power`), lit again
    /// because someone touched the phone or pressed a volume key. It stays
    /// on for the rest of this mirroring unless the PC turns it off again
    /// (#1424). The phone also sends it when it went to sleep while dark (its
    /// power button, say): it lights as usual when it wakes. Only from phones
    /// offering [`SCREEN_PICKUP`].
    pub const NOTICE_SCREEN_LIT_HERE: &str = "screen_lit_here";
    /// `mirror.notice` for session 0: as `screen_lit_here`, because a call
    /// rang or an alarm went off on the phone.
    pub const NOTICE_SCREEN_LIT_ALERT: &str = "screen_lit_alert";
    /// Offered by phones whose screen, turned off while mirroring, lights
    /// again when it's touched (or a volume key is pressed), and that say
    /// so with `screen_lit_here` (#1424). A PC tells its user how to get the
    /// phone back only when the phone offers it.
    pub const SCREEN_PICKUP: &str = "mirror.screen.pickup";
    /// Offered by PCs that list their screens (`mirror.displays`) and share
    /// the one a phone picks (`MirrorStart::display`).
    pub const DISPLAYS: &str = "mirror.displays";
    /// Offered by PCs that send their sound with their screen to a phone that
    /// asks for it (`MirrorStart::audio` on a view of the PC's screen), as
    /// Play on phone and Phone speaker send it.
    pub const CAPTURE_SOUND: &str = "mirror.capture.sound";
    /// Screens in a `mirror.displays` answer, at most.
    pub const MAX_DISPLAYS: usize = 16;
    /// Highest secondary Android user profile id (`user_id` / `app_user`).
    pub const MAX_APP_USER: u32 = 100_000;
    pub const WINDOWS: &str = "mirror.windows";
    pub const MAX_WINDOWS: usize = 64;
    /// Offered by PCs that stream their webcam to a phone viewing them
    /// instead of their screen (`MirrorStart::camera`).
    pub const CAMERA: &str = "mirror.camera";
    pub const MAX_PREVIEW_BYTES: usize = 48 * 1024;
}

/// What a phone says about the system it runs on, as capabilities
/// (docs/protocol/capabilities.md). Older peers ignore them.
pub mod platform {
    /// Offered by phones that run on Huawei's HarmonyOS (#541): the
    /// Android-based versions (4 and older) and the Android app layer of
    /// HarmonyOS 5 and later.
    pub const HARMONY: &str = "os.harmony";
    /// Offered by phones where the system doesn't let NectarLink's
    /// accessibility service (Assist) run, so `mirror.input` can't come
    /// from Assist: HarmonyOS 5 and later (#541).
    pub const ASSIST_BLOCKED: &str = "input.assist_blocked";
}

/// What a PC may ask a phone to do to one of its apps (`mirror.apps.manage`,
/// #762), and the phone's reasons for saying no.
pub mod app_manage {
    /// Opens the app's App info screen on the phone.
    pub const INFO: &str = "info";
    /// Stops the app, as App info's Force stop does.
    pub const FORCE_STOP: &str = "force_stop";
    /// Clears all the app's data on the phone, as Clear storage does.
    pub const CLEAR_DATA: &str = "clear_data";
    /// Turns the app off (Android's Disable): it stays on the phone, but
    /// doesn't run or show up.
    pub const OFF: &str = "off";
    /// Turns a turned-off app on again.
    pub const ON: &str = "on";
    /// Removes the app for the phone's user and its data with it. A
    /// preinstalled app stays on the phone, so [`RESTORE`] brings it back.
    pub const REMOVE: &str = "remove";
    /// Uninstalls the app but keeps its data on the phone: installing it
    /// again (or [`RESTORE`] for a preinstalled one) brings it back as it was.
    pub const REMOVE_KEEP_DATA: &str = "remove_keep_data";
    /// Puts a preinstalled app removed for the phone's user back.
    pub const RESTORE: &str = "restore";
    /// Every action this version knows. A phone answers others `UNSUPPORTED`.
    pub const ACTIONS: [&str; 8] = [INFO, FORCE_STOP, CLEAR_DATA, OFF, ON, REMOVE, REMOVE_KEEP_DATA, RESTORE];
    /// The actions only phones offering [`super::mirror::APP_LIST_ALL`] take;
    /// phones before it answer them `UNSUPPORTED`.
    pub const NEEDS_ALL: [&str; 3] = [REMOVE, REMOVE_KEEP_DATA, RESTORE];

    /// Error code: the phone's "Manage apps from this PC" switch is off for
    /// that PC (it's needed for every action but [`INFO`] and [`FORCE_STOP`]).
    pub const SWITCH_OFF: &str = "APP_MANAGE_OFF";
    /// Error code: the phone never does that to this app (NectarLink, the
    /// home screen, the keyboard, parts of Android itself).
    pub const PROTECTED: &str = "APP_PROTECTED";

    /// Whether this version knows `action`.
    pub fn is_action(action: &str) -> bool {
        ACTIONS.contains(&action)
    }

    /// Whether `action` needs the phone's "Manage apps from this PC" switch:
    /// all but opening App info and stopping the app, which lose nothing.
    pub fn needs_switch(action: &str) -> bool {
        !matches!(action, INFO | FORCE_STOP)
    }

    /// Whether `action` is one only phones offering
    /// [`super::mirror::APP_LIST_ALL`] take.
    pub fn needs_all(action: &str) -> bool {
        NEEDS_ALL.contains(&action)
    }
}

/// Whether `name` looks like an Android package name.
pub fn is_package_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 255
        && name.split('.').count() >= 2
        && name.split('.').all(|part| {
            part.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
                && part.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        })
}

/// Canonical identifier for a phone app on this PC: `"pkg"` for the main
/// user (`0`), or `"pkg.<user_id>"` for a cloned/secondary Android profile
/// (`1..=mirror::MAX_APP_USER`). Disjoint from [`is_package_name`] because Java
/// package segments cannot start with a digit.
pub fn app_key(pkg: &str, user_id: Option<u32>) -> String {
    match user_id.filter(|&u| (1..=mirror::MAX_APP_USER).contains(&u)) {
        Some(u) => format!("{pkg}.{u}"),
        None => pkg.to_owned(),
    }
}

/// Splits an app key (`"pkg"` or `"pkg.<user_id>"`) into `(pkg, user_id)`.
pub fn parse_app_key(key: &str) -> Option<(&str, Option<u32>)> {
    if is_package_name(key) {
        return Some((key, None));
    }
    let (pkg, uid_str) = key.rsplit_once('.')?;
    if !is_package_name(pkg)
        || uid_str.is_empty()
        || uid_str.starts_with('0')
        || !uid_str.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let uid: u32 = uid_str.parse().ok()?;
    (1..=mirror::MAX_APP_USER).contains(&uid).then_some((pkg, Some(uid)))
}

/// Whether `key` is a valid phone app key (`"pkg"` or `"pkg.<user_id>"`).
pub fn is_app_key(key: &str) -> bool {
    parse_app_key(key).is_some()
}

/// Body of `mirror.start`: show me your screen.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MirrorStart {
    /// The longer side, in pixels, at most (the phone scales down).
    pub max_size: u32,
    /// Frames per second, at most.
    pub fps: u32,
    /// Bits per second to aim for.
    pub bitrate: u32,
    /// Also stream the phone's sound, when it can. From a phone viewing a
    /// PC's screen: the PC's sound too, sent only to a PC that offers
    /// [`mirror::CAPTURE_SOUND`].
    #[serde(default)]
    pub audio: bool,
    /// The PC's number for this mirroring: [`mirror::SCREEN`] for the
    /// phone's screen, any other for an app window.
    #[serde(default)]
    pub session: u32,
    /// An app (package name) to run on a display of its own and show,
    /// instead of the phone's screen (with a session other than SCREEN).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app: Option<String>,
    /// Keep the phone awake while mirroring its screen (`session == SCREEN`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub stay_awake: bool,
    /// Turn the phone's physical screen off while mirroring (`session == SCREEN`, Elevated).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub screen_off: bool,
    /// Play on phone: show what this PC player (its ID, as in `media.state`)
    /// plays instead of the PC's screen (`session == SCREEN`, sent to a PC
    /// that offered it with `media.watch`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub watch: Option<String>,
    /// Only the phone's sound, no picture (`session == SCREEN`, sent to a
    /// phone that offers [`mirror::SOUND`]). The PC plays it without a window.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub sound_only: bool,
    /// Which of the PC's screens to share (an id from `mirror.displays`), sent
    /// to a PC that offers [`mirror::DISPLAYS`]; its default source when `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display: Option<u32>,
    /// Secondary Android user profile that runs [`MirrorStart::app`]
    /// (`1..=mirror::MAX_APP_USER` for cloned/twin/work profiles; main user `0`
    /// when `None`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app_user: Option<u32>,
    /// An opaque PC window id from `mirror.windows`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window: Option<String>,
    /// With [`MirrorStart::sound_only`]: the sound is only nice to have (the
    /// PC's app windows work without it), so a phone that can't share it
    /// without asking (Android's screen-capture prompt) goes without it
    /// instead (#1061). Phones from before it ignore it and may still ask.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub no_prompt: bool,
    /// The notification (its Android `StatusBarNotification.key`) whose
    /// click opened [`MirrorStart::app`]: the phone opens its screen in the
    /// window once the app is there, or leaves the app as it starts (#879).
    /// Only with `app`, and only to a phone offering
    /// [`mirror::NOTIFICATION_LINK`]; others ignore it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notification_key: Option<String>,
    /// The PC's webcam instead of its screen (`session == SCREEN`, view
    /// only, no sound), sent to a PC that offers [`mirror::CAMERA`].
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub camera: bool,
}

/// Never prints the notification key (protocol v0 §11).
impl std::fmt::Debug for MirrorStart {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MirrorStart")
            .field("max_size", &self.max_size)
            .field("fps", &self.fps)
            .field("bitrate", &self.bitrate)
            .field("audio", &self.audio)
            .field("session", &self.session)
            .field("app", &self.app)
            .field("stay_awake", &self.stay_awake)
            .field("screen_off", &self.screen_off)
            .field("watch", &self.watch)
            .field("sound_only", &self.sound_only)
            .field("display", &self.display)
            .field("app_user", &self.app_user)
            .field("window", &self.window)
            .field("no_prompt", &self.no_prompt)
            .field("notification_key", &self.notification_key.is_some())
            .field("camera", &self.camera)
            .finish()
    }
}

impl MirrorStart {
    /// The screen without an app, or an app with a session of its own.
    pub fn is_valid(&self) -> bool {
        if self.camera {
            return self.session == mirror::SCREEN
                && self.app.is_none()
                && self.app_user.is_none()
                && self.notification_key.is_none()
                && self.watch.is_none()
                && self.display.is_none()
                && self.window.is_none()
                && !self.audio
                && !self.sound_only
                && !self.stay_awake
                && !self.screen_off;
        }
        if let Some(window) = &self.window {
            return valid_mirror_window_id(window)
                && self.session == mirror::SCREEN
                && self.app.is_none()
                && self.app_user.is_none()
                && self.notification_key.is_none()
                && self.watch.is_none()
                && self.display.is_none()
                && !self.audio
                && !self.sound_only
                && !self.stay_awake
                && !self.screen_off;
        }
        if self.sound_only {
            // The phone's own sound: no app, no player, nothing about the screen.
            return self.session == mirror::SCREEN
                && self.audio
                && self.app.is_none()
                && self.app_user.is_none()
                && self.notification_key.is_none()
                && self.watch.is_none()
                && !self.stay_awake
                && !self.screen_off;
        }
        let watch_ok = self
            .watch
            .as_ref()
            .is_none_or(|p| self.app.is_none() && (1..=media_limits::ID_BYTES).contains(&p.len()));
        watch_ok
            && match &self.app {
                None => {
                    self.session == mirror::SCREEN
                        && self.app_user.is_none()
                        && self.notification_key.is_none()
                }
                Some(app) => {
                    self.session != mirror::SCREEN
                        && is_package_name(app)
                        && self.app_user.is_none_or(|u| (1..=mirror::MAX_APP_USER).contains(&u))
                        && self
                            .notification_key
                            .as_ref()
                            .is_none_or(|k| (1..=notify_limits::KEY_BYTES).contains(&k.len()))
                        && !self.stay_awake
                        && !self.screen_off
                }
            }
    }
}

/// Body of `mirror.power`: change `stay_awake` or `screen_off` while mirroring
/// the phone's screen (`session == SCREEN`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MirrorPower {
    #[serde(default)]
    pub stay_awake: bool,
    #[serde(default)]
    pub screen_off: bool,
}

/// Body of `mirror.rotate`: turn the mirrored phone's screen (`session ==
/// SCREEN`) to landscape or back to portrait (#473). The phone keeps it there
/// while it's mirrored, then lets its own rotation take over again. Phones
/// from before this ignore it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MirrorRotate {
    #[serde(default)]
    pub landscape: bool,
}

/// Body of `mirror.sound`: send the phone's sound to the PC, or leave it on the
/// phone, while mirroring its screen. Phones from before this ignore it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct MirrorSound {
    pub on: bool,
}

/// Body of `mirror.volume`: how loud the phone's sound plays on the PC,
/// `0..=100`, set on either side (the PC's slider, the phone's volume keys).
/// Not answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct MirrorVolume {
    pub level: u8,
}

impl MirrorVolume {
    pub fn is_valid(&self) -> bool {
        self.level <= 100
    }
}

/// Which mirroring a `mirror.stop`, `mirror.keyframe` or `mirror.input` is
/// about (its body, or part of it; missing means the screen).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MirrorSession {
    #[serde(default)]
    pub session: u32,
}

/// Body of `mirror.stop`: which mirroring, and from the phone, why it ended
/// when that's worth telling the viewer's user (an app window's app
/// couldn't start). Older devices ignore `reason`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MirrorStop {
    #[serde(default)]
    pub session: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

impl MirrorStop {
    /// The longest `reason`, in bytes.
    pub const MAX_REASON: usize = 300;

    pub fn is_valid(&self) -> bool {
        self.reason.as_ref().is_none_or(|r| r.len() <= Self::MAX_REASON)
    }
}

/// Body of `mirror.notice`: something the viewer should tell its user
/// about a mirroring, by a code it knows (`mirror::NOTICE_*`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MirrorNotice {
    #[serde(default)]
    pub session: u32,
    pub code: String,
}

impl MirrorNotice {
    pub fn is_valid(&self) -> bool {
        (1..=32).contains(&self.code.len()) && self.code.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')
    }
}

/// One of a PC's screens (`mirror.displays`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MirrorDisplay {
    /// What `MirrorStart::display` names it by; may expire when the sharing session ends.
    pub id: u32,
    /// Source width in pixels, or in logical units when reported by a screen-sharing portal.
    pub width: u32,
    /// Source height in the same units. The encoded frame size comes from `MirrorConfig`.
    pub height: u32,
    /// The PC's main screen, when known.
    #[serde(default)]
    pub primary: bool,
    /// A small monitor snapshot when the requester asks for previews.
    #[serde(default, with = "serde_bytes", skip_serializing_if = "Vec::is_empty")]
    pub preview: Vec<u8>,
}

/// Answer to `mirror.displays` (an empty body asks): available screens, the
/// default one first. May be empty until the user allows sharing.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MirrorDisplays {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub want_previews: bool,
    #[serde(default)]
    pub displays: Vec<MirrorDisplay>,
}

impl MirrorDisplays {
    pub fn is_valid(&self) -> bool {
        self.displays.len() <= mirror::MAX_DISPLAYS
            && self.displays.iter().all(|d| {
                d.width > 0
                    && d.height > 0
                    && d.width <= 65_536
                    && d.height <= 65_536
                    && d.preview.len() <= mirror::MAX_PREVIEW_BYTES
            })
    }
}

/// A selectable window on a paired PC.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MirrorWindow {
    pub id: String,
    pub title: String,
    #[serde(default, with = "serde_bytes", skip_serializing_if = "Vec::is_empty")]
    pub preview: Vec<u8>,
}

/// Never prints the window's title or picture (protocol v0 §11).
impl std::fmt::Debug for MirrorWindow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MirrorWindow")
            .field("id", &self.id)
            .field("preview", &self.preview.len())
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MirrorWindows {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub want_previews: bool,
    #[serde(default)]
    pub windows: Vec<MirrorWindow>,
}

fn valid_mirror_window_id(id: &str) -> bool {
    (1..=64).contains(&id.len()) && id.bytes().all(|c| c.is_ascii_hexdigit() || c == b':')
}

impl MirrorWindows {
    pub fn is_valid(&self) -> bool {
        self.windows.len() <= mirror::MAX_WINDOWS
            && self.windows.iter().all(|w| {
                valid_mirror_window_id(&w.id)
                    && (1..=1024).contains(&w.title.len())
                    && w.preview.len() <= mirror::MAX_PREVIEW_BYTES
            })
    }
}

/// Body of `mirror.open_notification`: open the screen of a notification
/// (its `StatusBarNotification.key`) in the app window `session` (#879).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MirrorOpenNotification {
    pub session: u32,
    pub key: String,
}

// Without the key: a notification's tag can name the person it's about.
impl std::fmt::Debug for MirrorOpenNotification {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MirrorOpenNotification").field("session", &self.session).finish_non_exhaustive()
    }
}

impl MirrorOpenNotification {
    /// An app window (never the phone's screen) and a key of a sensible size.
    pub fn is_valid(&self) -> bool {
        self.session != mirror::SCREEN && (1..=notify_limits::KEY_BYTES).contains(&self.key.len())
    }
}

/// Body of `mirror.resize`: resize an app window's display (`session != 0`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct MirrorResize {
    pub session: u32,
    pub width: u32,
    pub height: u32,
    /// How big the app draws, in percent of the display's usual density
    /// (100 from PCs that don't say; phones from before this ignore it).
    #[serde(default = "MirrorResize::usual_zoom")]
    pub zoom: u32,
}

impl MirrorResize {
    pub const ZOOM: std::ops::RangeInclusive<u32> = 50..=200;

    fn usual_zoom() -> u32 {
        100
    }

    pub fn is_valid(&self) -> bool {
        self.session != mirror::SCREEN
            && (64..=4096).contains(&self.width)
            && (64..=4096).contains(&self.height)
            && Self::ZOOM.contains(&self.zoom)
    }
}

/// An app a PC can open in a window (in a `mirror.apps` answer).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhoneApp {
    /// Package name.
    pub pkg: String,
    pub label: String,
    /// A small icon (PNG), at most [`mirror::MAX_ICON_BYTES`].
    #[serde(default, skip_serializing_if = "Option::is_none", with = "serde_bytes")]
    pub icon: Option<Vec<u8>>,
    /// Android user profile owning this app (`None` for the main user `0`;
    /// `Some(u)` with `1..=mirror::MAX_APP_USER` for cloned/twin/work profiles).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_id: Option<u32>,
    /// Kind of secondary Android profile owning this app (`"work"` or `"clone"`),
    /// or `None` for main-user apps.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile_kind: Option<String>,
    /// Turned off on the phone: it can't open, only be turned on again. Only
    /// in answers to a PC that asked for them (`AppsQuery::off`, #762).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub off: bool,
    /// Came with the phone (a system app): it can't be uninstalled, only
    /// removed for the user and restored. Only in answers to a PC that asked
    /// for all apps (`AppsQuery::all`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub system: bool,
    /// Removed for the phone's user: a preinstalled app the phone keeps a
    /// copy of, or an app uninstalled with its data kept. It can't open or be
    /// turned on. Only with `AppsQuery::all`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub removed: bool,
    /// Has no icon on the phone's home screen, so it doesn't open in a
    /// window. Only with `AppsQuery::all`: the other lists hold only apps
    /// with one.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub no_launcher: bool,
}

impl std::fmt::Debug for PhoneApp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PhoneApp")
            .field("pkg", &self.pkg)
            .field("user_id", &self.user_id)
            .field("profile_kind", &self.profile_kind)
            .field("off", &self.off)
            .field("system", &self.system)
            .field("removed", &self.removed)
            .field("no_launcher", &self.no_launcher)
            .field("icon", &self.icon.as_ref().map(Vec::len))
            .finish_non_exhaustive()
    }
}

/// Body of `mirror.apps.uninstall`: the app to remove from the phone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppUninstall {
    pub pkg: String,
}

impl AppUninstall {
    pub fn is_valid(&self) -> bool {
        is_package_name(&self.pkg)
    }
}

/// Body of `mirror.apps.manage`: one action (one of [`app_manage::ACTIONS`])
/// on one of the phone's apps, for its main user.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppManage {
    pub pkg: String,
    pub action: String,
}

impl AppManage {
    /// A real package name. An action this version doesn't know is still a
    /// valid message: the phone answers it `UNSUPPORTED`, so newer PCs can
    /// ask older phones.
    pub fn is_valid(&self) -> bool {
        is_package_name(&self.pkg)
            && !self.action.is_empty()
            && self.action.len() <= 32
            && self.action.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')
    }
}

/// Body of a `mirror.apps` request. PCs before 0.1.7 send none, which reads
/// as all defaults; phones before it ignore it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct AppsQuery {
    /// Also list the apps turned off on the phone (`PhoneApp::off`), for a
    /// PC that can turn them on again. Only phones offering
    /// [`mirror::APP_MANAGE`] do.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub off: bool,
    /// List every app of the phone's main user instead, without icons, up
    /// to [`mirror::MAX_ALL_APPS`]: preinstalled ones, ones without an icon,
    /// turned off and removed ones, each marked. Only phones offering
    /// [`mirror::APP_LIST_ALL`] do; others answer the usual list.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub all: bool,
}

/// Body of a `mirror.apps` answer: the phone's apps, by name.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct PhoneApps {
    pub apps: Vec<PhoneApp>,
}

/// Body of `mirror.input`: the PC's mouse, keyboard, and gamepad on the mirrored
/// screen. Positions are fractions of the screen (0 at the left or top, 1
/// at the right or bottom), so they hold at any size.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum MirrorInput {
    /// A finger: down, moved, up (the phone turns these into taps, long
    /// presses and swipes). `pointer` says which finger, for several at once
    /// (#739): 0, the one there always was, unless the phone offers
    /// [`mirror::TOUCH_MULTI`]. Phones before it read every touch as finger 0.
    Touch {
        action: TouchAction,
        x: f32,
        y: f32,
        #[serde(default, skip_serializing_if = "is_first_finger")]
        pointer: u8,
    },
    /// The mouse wheel at a point, in notches (positive: down / right).
    Scroll { x: f32, y: f32, dx: f32, dy: f32 },
    /// A key with no text: one of [`mirror_keys`].
    Key { key: String },
    /// Typed text, into what has the focus.
    Text { text: String },
    /// Gamepad controller state (XInput-style buttons bitmask, stick axes, and triggers).
    Gamepad { buttons: u16, lx: i16, ly: i16, rx: i16, ry: i16, lt: u8, rt: u8 },
}

fn is_first_finger(pointer: &u8) -> bool {
    *pointer == 0
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TouchAction {
    Down,
    Move,
    Up,
}

/// Keys `mirror.input` can send.
pub mod mirror_keys {
    pub const BACK: &str = "back";
    pub const HOME: &str = "home";
    pub const RECENTS: &str = "recents";
    pub const ENTER: &str = "enter";
    pub const BACKSPACE: &str = "backspace";
    pub const DELETE: &str = "delete";
    pub const LEFT: &str = "left";
    pub const RIGHT: &str = "right";
    pub const UP: &str = "up";
    pub const DOWN: &str = "down";
    pub const TAB: &str = "tab";
    pub const NOTIFICATIONS: &str = "notifications";
    pub const KEYBOARD_ON: &str = "keyboard_on";
    pub const KEYBOARD_OFF: &str = "keyboard_off";
    /// Copy, cut and select all in the focused text field (the PC's Ctrl+C,
    /// Ctrl+X and Ctrl+A). Phones from before these drop them.
    pub const COPY: &str = "copy";
    pub const CUT: &str = "cut";
    pub const SELECT_ALL: &str = "select_all";
    /// Locks the phone. Phones from before this drop it.
    pub const LOCK: &str = "lock";
    /// Presses the focused chat box's Send (the PC's Enter, with "Enter sends
    /// messages" on). Phones from before this drop it.
    pub const SEND: &str = "send";
    pub const ALL: &[&str] = &[
        BACK,
        HOME,
        RECENTS,
        ENTER,
        BACKSPACE,
        DELETE,
        LEFT,
        RIGHT,
        UP,
        DOWN,
        TAB,
        NOTIFICATIONS,
        KEYBOARD_ON,
        KEYBOARD_OFF,
        COPY,
        CUT,
        SELECT_ALL,
        LOCK,
        SEND,
    ];
}

/// `mirror.input`: the input's fields, and the session when it isn't the
/// screen (phones that predate sessions ignore it).
pub fn mirror_input_envelope(
    input: &MirrorInput,
    session: u32,
) -> Result<crate::Envelope, crate::ProtocolError> {
    let mut env = crate::Envelope::new(types::MIRROR_INPUT, input)?;
    if session != mirror::SCREEN {
        env.push_map_entry("session", session);
    }
    Ok(env)
}

/// Never prints typed text (protocol v0 §11).
impl std::fmt::Debug for MirrorInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MirrorInput::Touch { action, pointer: 0, .. } => write!(f, "Touch({action:?})"),
            MirrorInput::Touch { action, pointer, .. } => write!(f, "Touch({action:?}, {pointer})"),
            MirrorInput::Scroll { .. } => f.write_str("Scroll"),
            MirrorInput::Key { key } => write!(f, "Key({key})"),
            MirrorInput::Text { text } => write!(f, "Text({} bytes)", text.len()),
            MirrorInput::Gamepad { buttons, .. } => write!(f, "Gamepad({buttons:#06x})"),
        }
    }
}

impl MirrorInput {
    pub fn is_valid(&self) -> bool {
        let on_screen = |v: f32| v.is_finite() && (0.0..=1.0).contains(&v);
        match self {
            MirrorInput::Touch { x, y, pointer, .. } => {
                on_screen(*x) && on_screen(*y) && *pointer <= mirror::MAX_POINTER
            }
            MirrorInput::Scroll { x, y, dx, dy } => {
                on_screen(*x)
                    && on_screen(*y)
                    && dx.is_finite()
                    && dy.is_finite()
                    && dx.abs() <= 100.0
                    && dy.abs() <= 100.0
            }
            MirrorInput::Key { key } => mirror_keys::ALL.contains(&key.as_str()),
            MirrorInput::Text { text } => !text.is_empty() && text.len() <= mirror::MAX_TEXT_BYTES,
            MirrorInput::Gamepad { .. } => true,
        }
    }
}

// ---- The PC's mouse on the phone (`pointer.*`) ----

/// Which edge of the phone's screen the PC's mouse comes in at, or goes out
/// of: the one facing the PC.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PointerEdge {
    Left,
    Right,
}

/// Body of `pointer.enter` (PC → phone, a request): the PC's mouse went over
/// the edge of its screen towards the phone, `y` of the way down (0 to 1).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PointerEnter {
    pub edge: PointerEdge,
    pub y: f32,
}

impl PointerEnter {
    pub fn is_valid(&self) -> bool {
        self.y.is_finite() && (0.0..=1.0).contains(&self.y)
    }
}

/// The answer to `pointer.enter` (and to `pointer.where`'s size): the screen
/// as the phone's pointer sees it, in pixels, and how far one count of
/// `pointer.move` moves it. The PC follows the pointer from these and asks
/// `pointer.where` only near the edge it leaves by.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PointerScreen {
    pub width: u32,
    pub height: u32,
    /// Pixels per count.
    pub scale: f32,
}

impl PointerScreen {
    pub fn is_valid(&self) -> bool {
        (1..=16_384).contains(&self.width)
            && (1..=16_384).contains(&self.height)
            && self.scale.is_finite()
            && (0.05..=64.0).contains(&self.scale)
    }
}

/// Body of `pointer.move` (PC → phone): the mouse moved by `dx`, `dy` counts,
/// with `buttons` held (bits: 1 left, 2 right, 4 middle), and the wheel turned
/// `wheel` notches (positive: up, as a mouse reports it).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PointerMove {
    pub dx: i32,
    pub dy: i32,
    #[serde(default)]
    pub buttons: u8,
    #[serde(default)]
    pub wheel: i8,
}

impl PointerMove {
    /// Counts in one move, at most (a fast flick between two sends).
    pub const MAX_COUNTS: i32 = 4096;

    pub fn is_valid(&self) -> bool {
        // `unsigned_abs`: `i32::MIN.abs()` overflows (and wraps to itself in release).
        self.dx.unsigned_abs() <= Self::MAX_COUNTS.unsigned_abs()
            && self.dy.unsigned_abs() <= Self::MAX_COUNTS.unsigned_abs()
            && self.buttons <= 7
    }
}

/// The answer to `pointer.where` (PC → phone, a request): where the phone's
/// pointer is, in pixels of [`PointerScreen`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PointerAt {
    pub x: f32,
    pub y: f32,
}

impl PointerAt {
    pub fn is_valid(&self) -> bool {
        self.x.is_finite() && self.y.is_finite() && self.x >= 0.0 && self.y >= 0.0
    }
}

/// The format of a mirroring stream (a config packet's data, in CBOR).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MirrorConfig {
    /// `h264`, `h265`, or `av1`.
    pub codec: String,
    pub width: u32,
    pub height: u32,
    /// Which mirroring this stream is (see [`MirrorStart::session`]).
    #[serde(default)]
    pub session: u32,
    /// A PC sharing its screen: which of its screens this stream shows
    /// (`MirrorDisplay::id`), so a phone that swiped on past it can tell its
    /// frames from the next one's. Older PCs leave it out; older phones
    /// ignore it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display: Option<u32>,
}

impl MirrorConfig {
    pub fn to_cbor(&self) -> Vec<u8> {
        let mut out = Vec::new();
        let _ = ciborium::into_writer(self, &mut out);
        out
    }

    pub fn from_cbor(bytes: &[u8]) -> Result<MirrorConfig, crate::ProtocolError> {
        ciborium::from_reader(bytes).map_err(|e| crate::ProtocolError::BadMessage(e.to_string()))
    }

    /// A format this version can show: H.264, H.265, or AV1, 1-8192 pixels a side.
    pub fn is_valid(&self) -> bool {
        matches!(self.codec.as_str(), mirror::H264 | mirror::H265 | mirror::AV1)
            && (1..=8192).contains(&self.width)
            && (1..=8192).contains(&self.height)
    }
}

/// The format of a mirrored phone's sound (an audio stream's config
/// packet, in CBOR).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MirrorAudioConfig {
    /// `pcm_s16le`, or `opus` to a PC that offers [`mirror::AUDIO_OPUS`].
    pub codec: String,
    /// Samples per second.
    pub rate: u32,
    pub channels: u8,
}

impl MirrorAudioConfig {
    pub fn to_cbor(&self) -> Vec<u8> {
        let mut out = Vec::new();
        let _ = ciborium::into_writer(self, &mut out);
        out
    }

    pub fn from_cbor(bytes: &[u8]) -> Result<MirrorAudioConfig, crate::ProtocolError> {
        ciborium::from_reader(bytes).map_err(|e| crate::ProtocolError::BadMessage(e.to_string()))
    }

    /// A format this version can play: PCM, 8-96 kHz, mono or stereo.
    pub fn is_valid(&self) -> bool {
        self.codec == mirror::PCM && (8_000..=96_000).contains(&self.rate) && (1..=2).contains(&self.channels)
    }

    /// Opus sound a PC that offers [`mirror::AUDIO_OPUS`] can play: 48 kHz,
    /// mono or stereo (#1043). Only a phone's sound comes as Opus; the
    /// microphone and calls stay PCM ([`Self::is_valid`]).
    pub fn is_opus(&self) -> bool {
        self.codec == mirror::OPUS && self.rate == mirror::OPUS_RATE && (1..=2).contains(&self.channels)
    }

    /// Bytes in one sample frame (a sample for each channel).
    pub fn frame_bytes(&self) -> usize {
        2 * usize::from(self.channels)
    }
}

// ---- Phone as webcam (docs/protocol/webcam.md) ----

/// Phone as microphone (`docs/protocol/mic.md`).
/// Elevated over USB (`docs/protocol/elevated-usb.md`): a phone without
/// wireless debugging asks the PC it's plugged into to start its Elevated
/// helper over USB debugging.
pub mod elevated {
    /// Offered by PCs that can start a USB-connected phone's helper.
    pub const USB: &str = "elevated.usb";
    /// The only package the PC runs anything for.
    pub const PACKAGE: &str = "app.nectarlink";
    /// The helper the PC starts, with `app_process`.
    pub const HELPER_CLASS: &str = "app.nectarlink.android.elevated.InputServer";
    /// Grants a request may carry, at most.
    pub const MAX_GRANTS: usize = 8;
}

/// Body of `elevated.usb.start`: start the helper from `apk` with `token`,
/// after running `grants` (each one of the phone's own, see [`is_valid_grant`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ElevatedUsbStart {
    pub apk: String,
    pub token: String,
    #[serde(default)]
    pub grants: Vec<String>,
}

impl ElevatedUsbStart {
    pub fn is_valid(&self) -> bool {
        is_valid_app_apk(&self.apk)
            && (32..=64).contains(&self.token.len())
            && self.token.bytes().all(|b| b.is_ascii_hexdigit())
            && self.grants.len() <= elevated::MAX_GRANTS
            && self.grants.iter().all(|g| is_valid_grant(g))
    }
}

/// Body of `elevated.usb.ready`: the helper listens on this loopback port.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ElevatedUsbReady {
    pub port: u16,
}

/// Characters a path or command the PC passes to the phone's shell may use:
/// nothing the shell would read as more than a word.
fn is_shell_word(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"._/=~+-:".contains(&b))
}

/// The app's own installed APK: `/data/app/<package>-<random>/base.apk`, or
/// since Android 11 `/data/app/~~<random>/<package>-<random>/base.apk`. Android
/// names the folder after the package, and package names never contain `-`, so
/// the folder's name up to its first `-` is the package. That has to be
/// NectarLink's own ([`is_own_package`]): another app whose name merely contains
/// it (`com.x.app.nectarlink.y`) would otherwise get its code run as the shell.
/// The path becomes `CLASSPATH`, which `:` splits into several entries, so it
/// may not hold one (Android's folder names never do).
pub fn is_valid_app_apk(apk: &str) -> bool {
    if apk.len() > 512 || apk.contains("..") || apk.contains(':') || !is_shell_word(apk) {
        return false;
    }
    let Some(dirs) = apk.strip_prefix("/data/app/").and_then(|p| p.strip_suffix("/base.apk")) else {
        return false;
    };
    let package_dir = match dirs.split('/').collect::<Vec<_>>().as_slice() {
        [dir] => *dir,
        [random, dir] if random.starts_with("~~") && random.len() > 2 => *dir,
        _ => return false,
    };
    package_dir.split_once('-').is_some_and(|(package, random)| is_own_package(package) && !random.is_empty())
}

/// NectarLink's package. Debug builds of the PC app also accept its local
/// test build (`app.nectarlink.dev`, the `applicationIdSuffix` of a
/// side-by-side build); release builds accept no other package.
pub fn is_own_package(p: &str) -> bool {
    p == elevated::PACKAGE || (cfg!(debug_assertions) && p.strip_prefix(elevated::PACKAGE) == Some(".dev"))
}

/// A grant the phone may ask for itself, and nothing else: a permission or
/// app op for NectarLink's own package, or its own notification listener.
pub fn is_valid_grant(grant: &str) -> bool {
    let words: Vec<&str> = grant.split(' ').collect();
    if !words.iter().all(|w| is_shell_word(w)) {
        return false;
    }
    match words.as_slice() {
        ["pm", "grant", p, perm] => is_own_package(p) && perm.starts_with("android.permission."),
        ["appops", "set", p, op, "allow"] => {
            is_own_package(p) && op.bytes().all(|b| b.is_ascii_uppercase() || b == b'_')
        }
        ["cmd", "notification", "allow_dnd", p] => is_own_package(p),
        ["cmd", "notification", "allow_listener", component] => {
            component.split_once('/').is_some_and(|(p, rest)| is_own_package(p) && !rest.is_empty())
        }
        _ => false,
    }
}

pub mod mic {
    /// Offered by phones that stream their microphone.
    pub const STREAM: &str = "mic.stream";
    /// Offered by PCs that take a phone's microphone.
    pub const LISTEN: &str = "mic.listen";
    pub const SERVICE: &str = "mic";
    pub const OP_PCM: &str = "pcm";
    pub const VERSION: u32 = 1;
    /// Stream reset code: the microphone stopped.
    pub const STOPPED: u32 = 13;
}

pub mod webcam {
    /// Offered by phones that stream their camera as a webcam.
    pub const STREAM: &str = "camera.stream";
    /// Offered by PCs that can feed a phone's screen mirroring stream into
    /// their virtual webcam (#1351). Phones don't offer it: the PC asks any
    /// phone that offers `mirror.capture` for its screen as usual.
    pub const SCREEN: &str = "camera.screen";
    /// Offered by PCs that receive and decode a phone's webcam stream.
    pub const VIRTUAL: &str = "camera.virtual";
    /// Receiver can decode HEVC webcam streams. Absence means H.264 only.
    pub const HEVC: &str = "camera.virtual.hevc";
    /// Offered by PCs where the Windows virtual camera COM add-on is registered.
    pub const ADDON_VCAM: &str = "addon.vcam";
    pub const SERVICE: &str = "webcam";
    pub const OP_VIDEO: &str = "video";
    pub const VERSION: u32 = 1;
    /// Stream reset code: webcam stopped.
    pub const STOPPED: u32 = 12;
    pub const H264: &str = "h264";
    pub const H265: &str = "h265";
    pub const CAMERA_BACK: &str = "back";
    pub const CAMERA_FRONT: &str = "front";
}

fn default_webcam_camera() -> String {
    webcam::CAMERA_BACK.to_owned()
}

fn default_webcam_fps() -> u32 {
    30
}

fn default_webcam_bitrate() -> u32 {
    6_000_000
}

/// Body of `webcam.start`: ask a paired phone to stream its camera (or update
/// camera/resolution while already streaming).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebcamStart {
    /// `"back"` or `"front"`.
    #[serde(default = "default_webcam_camera")]
    pub camera: String,
    /// Requested frame width in pixels (e.g. 1280, 1920, 3840).
    pub width: u32,
    /// Requested frame height in pixels (e.g. 720, 1080, 2160).
    pub height: u32,
    /// Target frames per second (`1..=60`).
    #[serde(default = "default_webcam_fps")]
    pub fps: u32,
    /// Target bitrate in bits per second (`100_000..=50_000_000`).
    #[serde(default = "default_webcam_bitrate")]
    pub bitrate: u32,
}

impl Default for WebcamStart {
    fn default() -> Self {
        Self {
            camera: default_webcam_camera(),
            width: 1280,
            height: 720,
            fps: default_webcam_fps(),
            bitrate: default_webcam_bitrate(),
        }
    }
}

impl WebcamStart {
    pub fn is_valid(&self) -> bool {
        (self.camera == webcam::CAMERA_BACK || self.camera == webcam::CAMERA_FRONT)
            && (320..=3840).contains(&self.width)
            && (240..=2160).contains(&self.height)
            && (1..=60).contains(&self.fps)
            && (100_000..=50_000_000).contains(&self.bitrate)
    }
}

/// The format of a webcam stream (a `PacketKind::Config` packet's payload, in CBOR).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebcamConfig {
    /// `"h264"` or `"h265"` (only when the receiver advertises webcam::HEVC).
    pub codec: String,
    pub width: u32,
    pub height: u32,
    /// `"back"` or `"front"`.
    #[serde(default = "default_webcam_camera")]
    pub camera: String,
    /// Frames per second.
    #[serde(default = "default_webcam_fps")]
    pub fps: u32,
    /// The highest resolution the camera in use can stream, by its short
    /// side: 2160 when it can do 4K, else 1080. Phones before 0.1.5 don't
    /// say, and fall back to 1080p themselves when asked for 4K it can't do.
    #[serde(default = "default_webcam_max_height")]
    pub max_height: u32,
    /// Where the picture sits inside the frame, when the phone fits it inside
    /// the canvas with bars around it (a portrait picture in a landscape
    /// frame). Absent when the picture fills the frame, and from phones that
    /// don't say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture: Option<WebcamPicture>,
}

/// The part of a webcam frame that holds the camera's picture, in pixels from
/// the frame's top left; the rest of the frame is letterbox bars.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebcamPicture {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl WebcamPicture {
    /// Whether the rectangle is non-empty and inside a `width` x `height` frame.
    pub fn fits(&self, width: u32, height: u32) -> bool {
        self.width > 0
            && self.height > 0
            && self.x.checked_add(self.width).is_some_and(|right| right <= width)
            && self.y.checked_add(self.height).is_some_and(|bottom| bottom <= height)
    }
}

fn default_webcam_max_height() -> u32 {
    2160
}

impl WebcamConfig {
    pub fn to_cbor(&self) -> Vec<u8> {
        let mut out = Vec::new();
        let _ = ciborium::into_writer(self, &mut out);
        out
    }

    pub fn from_cbor(bytes: &[u8]) -> Result<WebcamConfig, crate::ProtocolError> {
        ciborium::from_reader(bytes).map_err(|e| crate::ProtocolError::BadMessage(e.to_string()))
    }

    pub fn is_valid(&self) -> bool {
        matches!(self.codec.as_str(), webcam::H264 | webcam::H265)
            && (1..=8192).contains(&self.width)
            && (1..=8192).contains(&self.height)
            && (self.camera == webcam::CAMERA_BACK || self.camera == webcam::CAMERA_FRONT)
            && (1..=120).contains(&self.fps)
            && self.picture.is_none_or(|p| p.fits(self.width, self.height))
    }
}

// ---- Continuity Camera (docs/protocol/v0.md §Continuity Camera) ----

pub mod continuity_camera {
    /// Offered by phones that can capture a still photo or scan a document on request.
    pub const CAPTURE: &str = "camera.capture";
    /// Offered by PCs that can request and receive Continuity Camera captures.
    pub const RECEIVE: &str = "camera.continuity";

    /// The `stream` header's `svc` for a Continuity Camera result upload.
    pub const SERVICE: &str = "camera";
    /// The `stream` header's `op` for sending a captured photo or scanned document.
    pub const OP_RESULT: &str = "result";
    pub const VERSION: u32 = 1;

    /// Stream frame type sent before the raw image bytes on a `camera` / `result` stream.
    pub const RESULT_META: &str = "camera.capture.meta";

    /// Capture mode string values.
    pub const MODE_PHOTO: &str = "photo";
    pub const MODE_SCAN: &str = "scan";

    /// Maximum image payload size for a Continuity Camera capture (32 MiB).
    pub const MAX_IMAGE_BYTES: u64 = 32 * 1024 * 1024;
    /// Maximum length of a request ID in bytes.
    pub const MAX_ID_BYTES: usize = 64;
    /// Maximum length of a file name in bytes.
    pub const MAX_NAME_BYTES: usize = 255;
}

/// Mode requested for a Continuity Camera capture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CameraCaptureMode {
    /// Capture a single high-resolution photo.
    Photo,
    /// Capture and perspective-crop / contrast-enhance a document scan.
    Scan,
}

impl CameraCaptureMode {
    /// Wire/display string (`"photo"` or `"scan"`).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Photo => continuity_camera::MODE_PHOTO,
            Self::Scan => continuity_camera::MODE_SCAN,
        }
    }

    /// Parses `"photo"` or `"scan"` (case-insensitive).
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            continuity_camera::MODE_PHOTO => Some(Self::Photo),
            continuity_camera::MODE_SCAN => Some(Self::Scan),
            _ => None,
        }
    }
}

/// `camera.capture.request`: PC asks a paired phone to open its camera UI and capture a photo or scan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CameraCaptureRequest {
    pub request_id: String,
    pub mode: CameraCaptureMode,
}

/// `camera.capture.ok`: Phone acknowledges that the capture UI was launched.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CameraCaptureOk {
    pub request_id: String,
}

/// `camera.capture.cancel`: Either side cancels an in-flight capture request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CameraCaptureCancel {
    pub request_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// `camera.capture.meta`: Header frame sent on a `camera` / `result` stream before the raw image bytes.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CameraCaptureResultMeta {
    pub request_id: String,
    pub mode: CameraCaptureMode,
    pub file_name: String,
    /// `"image/jpeg"` or `"image/png"`.
    pub mime: String,
    pub size: u64,
    #[serde(default)]
    pub width: u32,
    #[serde(default)]
    pub height: u32,
}

/// Never prints the file name (protocol v0 §11).
impl std::fmt::Debug for CameraCaptureResultMeta {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CameraCaptureResultMeta")
            .field("request_id", &self.request_id)
            .field("mode", &self.mode)
            .field("mime", &self.mime)
            .field("size", &self.size)
            .field("width", &self.width)
            .field("height", &self.height)
            .finish_non_exhaustive()
    }
}

// ---- Messages (docs/protocol/sms.md) ----

pub mod sms {
    /// Offered by phones that share their text messages.
    pub const READ: &str = "sms.read";
    /// Offered by phones that send texts when a PC asks.
    pub const SEND: &str = "sms.send";
    /// Offered by PCs that show text messages.
    pub const SHOW: &str = "sms.show";
    /// Offered by phones that list the SIMs they text from (`sms.sims`) and
    /// send on the one a PC picks (`sms.send`'s `sim`).
    pub const SIMS: &str = "sms.sims";
    /// Offered by phones that mark a conversation's texts read in the phone's
    /// own messages when a PC asks (`sms.mark_read`).
    pub const MARK_READ: &str = "sms.mark_read";
    /// Offered by phones that send one group text (MMS) to several numbers
    /// when `sms.send` asks with `group` (#720). Phones without it send a
    /// separate text to each number.
    pub const GROUP: &str = "sms.group";
    /// Offered by phones that mark a conversation's latest received text
    /// unread in the phone's own messages when a PC asks (`sms.mark_unread`).
    pub const MARK_UNREAD: &str = "sms.mark_unread";
    /// Offered by phones that delete a conversation or messages from the
    /// phone's own messages when a PC asks (`sms.delete`).
    pub const DELETE: &str = "sms.delete";
    /// Most messages one `sms.delete` names.
    pub const MAX_DELETE: usize = 100;
    /// Most conversations or messages in one answer.
    pub const MAX_PAGE: u32 = 100;
    /// A text sent from a PC: at most this many bytes.
    pub const MAX_SEND_BYTES: usize = 8 * 1024;
    /// At most this many recipients.
    pub const MAX_RECIPIENTS: usize = 20;
    /// A picture in a message, fetched with `sms.part`: at most this many bytes.
    pub const MAX_PART_BYTES: usize = 900 * 1024;
    /// Most image attachments in one `sms.send` message.
    pub const MAX_ATTACHMENTS: usize = 1;
    /// An image sent with `sms.send` (MMS): at most this many bytes.
    pub const MAX_ATTACHMENT_BYTES: usize = MAX_PART_BYTES;
    /// A contact's photo with a conversation: a JPEG of at most this many bytes.
    pub const MAX_PHOTO_BYTES: usize = 16 * 1024;
}

/// A conversation, as `sms.threads` lists it.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SmsThread {
    pub id: String,
    /// The other people's numbers (more than one: a group).
    pub addresses: Vec<String>,
    /// Their contact names, in the same order (empty when not a contact).
    #[serde(default)]
    pub names: Vec<String>,
    /// The latest message's text (or a description, like "Photo").
    #[serde(default)]
    pub snippet: String,
    /// The latest message, in Unix milliseconds.
    pub date: i64,
    /// Unread messages.
    #[serde(default)]
    pub unread: u32,
    /// Of the unread, the new ones the phone hasn't shown as seen yet (those with a
    /// notification, as against a conversation that is only left unread). Missing from a
    /// phone that doesn't tell them apart: every unread one counts then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fresh: Option<u32>,
    /// The contact's photo (one-person conversations), a JPEG.
    #[serde(default, skip_serializing_if = "Option::is_none", with = "serde_bytes")]
    pub photo: Option<Vec<u8>>,
}

/// Never prints numbers, names or text (protocol v0 §11).
impl std::fmt::Debug for SmsThread {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SmsThread")
            .field("id", &self.id)
            .field("people", &self.addresses.len())
            .field("unread", &self.unread)
            .finish_non_exhaustive()
    }
}

/// A picture (or other attachment) in a message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SmsPart {
    /// Fetched with `sms.part`.
    pub id: String,
    pub mime: String,
    #[serde(default)]
    pub size: u64,
}

/// A message in a conversation.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SmsMessage {
    pub id: String,
    pub thread: String,
    /// Who sent it (incoming), or the recipient (sent).
    #[serde(default)]
    pub address: String,
    #[serde(default)]
    pub body: String,
    /// Unix milliseconds.
    pub date: i64,
    /// Sent from this phone (false: received).
    #[serde(default)]
    pub outgoing: bool,
    /// For sent messages: `sent`, `pending` or `failed`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<SmsPart>,
    /// The SIM it came in on or went out from (an id from `sms.sims`), when
    /// the phone knows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sim: Option<String>,
}

/// Never prints numbers or text (protocol v0 §11).
impl std::fmt::Debug for SmsMessage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SmsMessage")
            .field("id", &self.id)
            .field("thread", &self.thread)
            .field("outgoing", &self.outgoing)
            .field("parts", &self.parts.len())
            .finish_non_exhaustive()
    }
}

/// Body of `sms.threads`: the latest conversations, newest first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SmsThreadsGet {
    pub limit: u32,
}

/// Answer to `sms.threads`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SmsThreads {
    pub threads: Vec<SmsThread>,
}

/// Body of `sms.messages`: a conversation's messages before `before`
/// (Unix milliseconds; the latest when missing), newest first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SmsMessagesGet {
    pub thread: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<i64>,
    pub limit: u32,
}

/// Answer to `sms.messages`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SmsMessages {
    pub messages: Vec<SmsMessage>,
}

/// An image attachment sent with `sms.send` (MMS).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SmsAttachment {
    /// `"image/jpeg"` or `"image/png"`.
    pub mime: String,
    #[serde(with = "serde_bytes")]
    pub data: Vec<u8>,
}

impl std::fmt::Debug for SmsAttachment {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SmsAttachment").field("mime", &self.mime).field("bytes", &self.data.len()).finish()
    }
}

impl SmsAttachment {
    pub fn is_valid(&self) -> bool {
        matches!(
            self.mime.as_str(),
            "image/jpeg"
                | "image/png"
                | "image/gif"
                | "image/webp"
                | "audio/mp4"
                | "audio/m4a"
                | "audio/aac"
                | "audio/mpeg"
                | "audio/ogg"
                | "audio/wav"
                | "audio/amr"
                | "audio/3gpp"
        ) && !self.data.is_empty()
            && self.data.len() <= sms::MAX_ATTACHMENT_BYTES
    }
}

/// Body of `sms.send`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SmsSend {
    pub to: Vec<String>,
    #[serde(default)]
    pub body: String,
    /// Optional image attachment(s) to send as MMS.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attachments: Vec<SmsAttachment>,
    /// The SIM to send on (an id from `sms.sims`); the phone's default when
    /// missing. Phones from before this send on their default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sim: Option<String>,
    /// One group text to everyone in `to` (MMS, so replies go to the group),
    /// not a text to each (#720). Only to a phone offering `sms.group`: one
    /// from before it ignores this and texts each number.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub group: bool,
}

/// Never prints numbers or text (protocol v0 §11).
impl std::fmt::Debug for SmsSend {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SmsSend")
            .field("to", &self.to.len())
            .field("bytes", &self.body.len())
            .field("attachments", &self.attachments.len())
            .field("sim", &self.sim)
            .field("group", &self.group)
            .finish()
    }
}

impl SmsSend {
    pub fn is_valid(&self) -> bool {
        self.sim.as_deref().is_none_or(is_valid_sim_id)
            && (1..=sms::MAX_RECIPIENTS).contains(&self.to.len())
            && self.to.iter().all(|a| (1..=64).contains(&a.trim().len()) && !a.chars().any(char::is_control))
            && (!self.body.trim().is_empty() || !self.attachments.is_empty())
            && self.body.len() <= sms::MAX_SEND_BYTES
            && self.attachments.len() <= sms::MAX_ATTACHMENTS
            && self.attachments.iter().all(SmsAttachment::is_valid)
    }
}

/// Body of `sms.part`: send this attachment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SmsPartGet {
    pub id: String,
}

/// Answer to `sms.part`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SmsPartData {
    pub mime: String,
    #[serde(with = "serde_bytes")]
    pub data: Vec<u8>,
}

impl std::fmt::Debug for SmsPartData {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SmsPartData").field("mime", &self.mime).field("bytes", &self.data.len()).finish()
    }
}

/// Body of `sms.mark_read`: mark this conversation's received texts read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SmsMarkRead {
    pub thread: String,
}

impl SmsMarkRead {
    /// A conversation is the phone's number for it: digits only.
    pub fn is_valid(&self) -> bool {
        (1..=18).contains(&self.thread.len()) && self.thread.bytes().all(|b| b.is_ascii_digit())
    }
}

/// A message's id as `sms.messages` lists it: `sms:` for a text, `mms:` for a
/// picture message, then its number in digits.
fn is_message_id(id: &str) -> bool {
    let digits = id.strip_prefix("sms:").or_else(|| id.strip_prefix("mms:")).unwrap_or_default();
    (1..=18).contains(&digits.len()) && digits.bytes().all(|b| b.is_ascii_digit())
}

/// Body of `sms.mark_unread`: mark this conversation's latest received text
/// unread, or the received text `message` (an id from `sms.messages`) names.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SmsMarkUnread {
    pub thread: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

impl SmsMarkUnread {
    /// Numbers only: nothing but digits (and `mms:`) reaches the phone's shell.
    pub fn is_valid(&self) -> bool {
        SmsMarkRead { thread: self.thread.clone() }.is_valid()
            && self.message.as_deref().is_none_or(is_message_id)
    }
}

/// Body of `sms.delete`: delete a conversation, or only the messages named,
/// from the phone's own messages. Not undoable.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SmsDelete {
    pub thread: String,
    /// Message ids from `sms.messages`; none: the whole conversation.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub messages: Vec<String>,
    /// For a whole conversation, and required for it: the date (ms) of its newest message the
    /// PC showed, so a text that arrived since isn't deleted unseen. The phone keeps everything
    /// dated after the end of that second. Never sent with `messages`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<i64>,
}

impl SmsDelete {
    /// Numbers only, and not a long list: nothing but digits (and `mms:`)
    /// reaches the phone's shell. A whole conversation always has its
    /// `before`, so nothing deletes a conversation without a bound; named
    /// messages never have one.
    pub fn is_valid(&self) -> bool {
        let bounded = if self.messages.is_empty() {
            self.before.is_some_and(|before| before > 0)
        } else {
            self.before.is_none()
        };
        SmsMarkRead { thread: self.thread.clone() }.is_valid()
            && bounded
            && self.messages.len() <= sms::MAX_DELETE
            && self.messages.iter().all(|id| is_message_id(id))
    }
}

/// Body of `sms.changed`: messages changed in this conversation (or in
/// any, when missing).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SmsChanged {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread: Option<String>,
}

// ---- Backup (docs/protocol/backup.md) ----

pub mod backup {
    /// Offered by phones that let a PC read their texts, picture messages and
    /// call history whole, for a backup (`backup.list`, `backup.part`).
    pub const READ: &str = "backup.read";
    /// Offered by PCs that keep such a backup.
    pub const SHOW: &str = "backup.show";
    /// Most rows asked for in one `backup.list`.
    pub const MAX_PAGE: u32 = 500;
    /// Most columns in one row.
    pub const MAX_COLUMNS: usize = 128;
    /// A column's name: at most this many bytes.
    pub const MAX_COLUMN_NAME: usize = 64;
    /// A column's value: at most this many bytes.
    pub const MAX_VALUE_BYTES: usize = 256 * 1024;
    /// Most addresses or parts in one picture message.
    pub const MAX_ENTRIES: usize = 64;
    /// Most bytes of an attachment in one `backup.part` answer.
    pub const MAX_CHUNK: usize = 512 * 1024;
    /// An attachment larger than this isn't backed up.
    pub const MAX_PART_BYTES: u64 = 64 * 1024 * 1024;
}

/// What a backup reads: the phone's texts, its picture messages, or its call history.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BackupSet {
    Sms,
    Mms,
    Calls,
}

impl BackupSet {
    pub const ALL: [BackupSet; 3] = [BackupSet::Sms, BackupSet::Mms, BackupSet::Calls];

    pub fn as_str(self) -> &'static str {
        match self {
            BackupSet::Sms => "sms",
            BackupSet::Mms => "mms",
            BackupSet::Calls => "calls",
        }
    }
}

/// One row of the phone's messages or call history: each column Android has
/// for it, as text, by the column's name. Empty columns are left out.
pub type BackupColumns = std::collections::BTreeMap<String, String>;

fn columns_valid(cols: &BackupColumns) -> bool {
    cols.len() <= backup::MAX_COLUMNS
        && cols.iter().all(|(name, value)| {
            (1..=backup::MAX_COLUMN_NAME).contains(&name.len())
                && !name.chars().any(char::is_control)
                && value.len() <= backup::MAX_VALUE_BYTES
        })
}

/// Body of `backup.list`: up to `limit` rows of `set` whose phone number for
/// the row is greater than `after`, in that order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupListGet {
    pub set: BackupSet,
    #[serde(default)]
    pub after: i64,
    pub limit: u32,
}

impl BackupListGet {
    pub fn is_valid(&self) -> bool {
        self.after >= 0 && (1..=backup::MAX_PAGE).contains(&self.limit)
    }
}

/// A picture message's attachment (or text, or slide layout), as a row.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupPartRow {
    /// The phone's number for the part: its bytes come with `backup.part`.
    pub id: i64,
    pub cols: BackupColumns,
}

/// Never prints what the part holds (protocol v0 §11).
impl std::fmt::Debug for BackupPartRow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BackupPartRow").field("id", &self.id).field("columns", &self.cols.len()).finish()
    }
}

/// One text, picture message or call.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupRow {
    /// The phone's number for the row (Android's `_id`), increasing: the
    /// next page starts after the last one. Not the same on another phone.
    pub id: i64,
    pub cols: BackupColumns,
    /// Picture messages: who sent it and who it went to, as rows.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub addrs: Vec<BackupColumns>,
    /// Picture messages: its parts.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<BackupPartRow>,
}

/// Never prints numbers or text (protocol v0 §11).
impl std::fmt::Debug for BackupRow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BackupRow")
            .field("id", &self.id)
            .field("columns", &self.cols.len())
            .field("addrs", &self.addrs.len())
            .field("parts", &self.parts.len())
            .finish()
    }
}

impl BackupRow {
    pub fn is_valid(&self) -> bool {
        self.id > 0
            && columns_valid(&self.cols)
            && self.addrs.len() <= backup::MAX_ENTRIES
            && self.parts.len() <= backup::MAX_ENTRIES
            && self.addrs.iter().all(columns_valid)
            && self.parts.iter().all(|p| p.id > 0 && columns_valid(&p.cols))
    }
}

/// Answer to `backup.list`: rows in increasing `id`. None left: an empty list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupList {
    pub rows: Vec<BackupRow>,
}

/// Body of `backup.part`: an attachment's bytes from `offset` on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupPartGet {
    pub id: i64,
    #[serde(default)]
    pub offset: u64,
}

impl BackupPartGet {
    pub fn is_valid(&self) -> bool {
        self.id > 0 && self.offset <= backup::MAX_PART_BYTES
    }
}

/// Answer to `backup.part`: the attachment's whole `size`, and its bytes
/// from the asked offset (at most [`backup::MAX_CHUNK`]; none at the end).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupPartData {
    pub size: u64,
    #[serde(with = "serde_bytes")]
    pub data: Vec<u8>,
}

impl std::fmt::Debug for BackupPartData {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BackupPartData").field("size", &self.size).field("bytes", &self.data.len()).finish()
    }
}

impl BackupPartData {
    pub fn is_valid(&self) -> bool {
        self.size <= backup::MAX_PART_BYTES && self.data.len() <= backup::MAX_CHUNK
    }
}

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
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CallAction {
    pub id: String,
    pub action: String,
    /// With `dtmf`: the key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub digit: Option<String>,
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

fn is_valid_sim_id(id: &str) -> bool {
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

// ---- Photos (docs/protocol/photos.md) ----

pub mod photos {
    /// Offered by phones that announce new photos (and can read them).
    pub const READ: &str = "photos.read";
    /// Offered by PCs that show announced photos and the phone's gallery.
    pub const SHOW: &str = "photos.show";
    /// Offered by phones that move photos a PC deletes to the trash only after
    /// the user confirms on the phone (the Google Play build): `photos.delete`
    /// then answers `0` at once, and the PC says to look at the phone.
    pub const DELETE_ASKS: &str = "photos.delete.ask";
    /// A photo's ID: at most this many bytes.
    pub const MAX_ID_BYTES: usize = 64;
    /// A preview or thumbnail: a JPEG of at most this many bytes.
    pub const MAX_THUMB_BYTES: usize = 96 * 1024;
    /// A new-photo preview is at most 512 pixels a side. Batch thumbnails are
    /// documented as about 256.
    pub const MAX_THUMB_SIDE: u32 = 512;
    /// The most pixels a side a receiver takes before decoding either kind.
    /// Larger than [`MAX_THUMB_SIDE`] because phones before 0.1.7 sent
    /// Android's thumbnails as they came: `loadThumbnail` samples down by whole
    /// steps, so a tall screenshot comes back 270x600 and a 4:3 photo 1000x750.
    pub const MAX_RECEIVED_THUMB_SIDE: u32 = 2048;

    /// Whether `jpeg` is a photo preview/thumbnail within the protocol's byte
    /// bound and the pixel bound receivers take.
    pub fn is_valid_thumb(jpeg: &[u8]) -> bool {
        super::valid_jpeg_within(jpeg, MAX_THUMB_BYTES, MAX_RECEIVED_THUMB_SIDE)
    }
    /// Most items in one `photos.list` answer.
    pub const MAX_PAGE: u32 = 200;
    /// Most thumbnails requested in one `photos.thumbs` batch.
    pub const MAX_THUMB_BATCH: usize = 24;
    /// Most full items requested in one `photos.get` transfer.
    pub const MAX_GET_ITEMS: usize = 200;
    /// Most formats a `photos.get` lists in `shows`, and the longest one.
    pub const MAX_SHOWS: usize = 64;
    pub const MAX_SHOW_BYTES: usize = 16;
}

/// Body of `photos.new`: a photo or screenshot just appeared on the phone.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhotoNew {
    /// The phone's ID for it; asks for the photo with `photos.get`.
    pub id: String,
    pub name: String,
    pub size: u64,
    /// When it was taken, in Unix seconds.
    pub taken: i64,
    /// A screenshot rather than a photo.
    #[serde(default)]
    pub screenshot: bool,
    /// A small JPEG preview.
    #[serde(with = "serde_bytes")]
    pub thumb: Vec<u8>,
}

/// Never prints the name or picture (protocol v0 §11).
impl std::fmt::Debug for PhotoNew {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PhotoNew")
            .field("id", &self.id)
            .field("size", &self.size)
            .field("screenshot", &self.screenshot)
            .field("thumb", &self.thumb.len())
            .finish_non_exhaustive()
    }
}

impl PhotoNew {
    pub fn is_valid(&self) -> bool {
        is_valid_photo_id(&self.id)
            && is_valid_file_name(&self.name)
            // Empty is deliberate on phones that can't make a preview; a
            // preview that is present must still be the bounded JPEG the
            // protocol describes.
            && (self.thumb.is_empty() || photos::is_valid_thumb(&self.thumb))
    }

    /// The photo with a preview that breaks the bounds dropped rather than the
    /// whole photo: phones before 0.1.7 sent previews as Android made them,
    /// which can be larger than [`photos::MAX_THUMB_SIDE`] (kept up to
    /// [`photos::MAX_RECEIVED_THUMB_SIDE`]). `None` when the ID or name itself
    /// is invalid.
    pub fn with_valid_thumb(mut self) -> Option<Self> {
        if !self.thumb.is_empty() && !photos::is_valid_thumb(&self.thumb) {
            self.thumb = Vec::new();
        }
        self.is_valid().then_some(self)
    }
}

/// Whether a photo ID is 1-64 printable ASCII characters without path separators or `..`.
pub fn is_valid_photo_id(id: &str) -> bool {
    (1..=photos::MAX_ID_BYTES).contains(&id.len())
        && !id.contains("..")
        && id.bytes().all(|b| b.is_ascii_graphic() && b != b'/' && b != b'\\')
}

/// One album on the phone (`photos.albums.list`).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhotoAlbum {
    /// Album bucket identifier on the phone.
    pub id: String,
    /// Display name, e.g. `"Camera"`, `"Screenshots"`.
    pub name: String,
    /// Number of photos and videos in the album.
    pub count: u32,
    /// Newest item's ID, for its cover thumbnail.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover: Option<String>,
}

/// Never prints the album's name (protocol v0 §11).
impl std::fmt::Debug for PhotoAlbum {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PhotoAlbum").field("id", &self.id).field("count", &self.count).finish_non_exhaustive()
    }
}

/// Body of `photos.albums` request.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhotoAlbumsGet {}

/// Answer to `photos.albums` (`photos.albums.list`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhotoAlbumsList {
    #[serde(default)]
    pub albums: Vec<PhotoAlbum>,
}

/// Body of `photos.list`: photos and videos on the phone (or in `album`),
/// newest first, after the item at (`before`, `before_id`) when given (the
/// last item of the previous page), else from the latest.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhotoListGet {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub album: Option<String>,
    /// The previous page's last `date` (Unix milliseconds).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<i64>,
    /// The previous page's last `id`, so items sharing its date aren't
    /// skipped or repeated.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before_id: Option<String>,
    pub limit: u32,
}

impl std::fmt::Debug for PhotoListGet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PhotoListGet")
            .field("has_album", &self.album.is_some())
            .field("before", &self.before)
            .field("before_id", &self.before_id)
            .field("limit", &self.limit)
            .finish()
    }
}

/// One photo or video in `photos.items`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhotoItem {
    pub id: String,
    pub name: String,
    /// When it was taken (Unix milliseconds), or else when it was saved.
    pub date: i64,
    pub size: u64,
    #[serde(default)]
    pub width: u32,
    #[serde(default)]
    pub height: u32,
    /// Video duration in milliseconds (`None` for photos).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration: Option<u32>,
    /// Album bucket identifier.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub album: Option<String>,
}

/// Never prints the file name (protocol v0 §11).
impl std::fmt::Debug for PhotoItem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PhotoItem")
            .field("id", &self.id)
            .field("date", &self.date)
            .field("size", &self.size)
            .field("video", &self.duration.is_some())
            .finish_non_exhaustive()
    }
}

/// Answer to `photos.list` (`photos.items`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhotoItems {
    #[serde(default)]
    pub items: Vec<PhotoItem>,
}

/// Body of `photos.thumbs`: ask for small JPEG thumbnails for these IDs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhotoThumbsGet {
    pub ids: Vec<String>,
}

/// Body of `photos.delete`: move these to the phone's trash.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhotoDelete {
    pub ids: Vec<String>,
}

/// Body of `photos.deleted`: how many of them went.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhotosDeleted {
    pub count: u32,
}

/// One thumbnail in `photos.thumbs.list`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhotoThumb {
    pub id: String,
    #[serde(with = "serde_bytes")]
    pub data: Vec<u8>,
}

/// Never prints thumbnail bytes (protocol v0 §11).
impl std::fmt::Debug for PhotoThumb {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PhotoThumb").field("id", &self.id).field("bytes", &self.data.len()).finish()
    }
}

/// Answer to `photos.thumbs` (`photos.thumbs.list`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhotoThumbsList {
    #[serde(default)]
    pub thumbs: Vec<PhotoThumb>,
}

/// Body of `photos.get`: send one (`id`) or several (`ids`) photos or videos.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhotoGet {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub id: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ids: Vec<String>,
    /// Asked to be shown, not kept: the still image formats the asker can
    /// show, as lowercase file extensions (`jpg`, `png`). A photo in another
    /// one comes as a JPEG of it, where the phone can make one. Empty (and
    /// from apps before 0.1.6): the files as they are.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub shows: Vec<String>,
}

impl PhotoGet {
    /// [`shows`](Self::shows) cleaned up: lowercase, without a leading dot,
    /// short ASCII words only, each once, at most [`photos::MAX_SHOWS`].
    pub fn shown_formats(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for format in &self.shows {
            let format = format.trim().trim_start_matches('.').to_ascii_lowercase();
            let fine = !format.is_empty()
                && format.len() <= photos::MAX_SHOW_BYTES
                && format.bytes().all(|b| b.is_ascii_alphanumeric());
            if fine && !out.contains(&format) {
                out.push(format);
            }
            if out.len() == photos::MAX_SHOWS {
                break;
            }
        }
        out
    }

    /// Requested item IDs in order: `id` (when set), then `ids`, each once.
    pub fn requested_ids(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::with_capacity(self.ids.len() + 1);
        for id in std::iter::once(&self.id).chain(&self.ids) {
            if !id.is_empty() && !out.contains(id) {
                out.push(id.clone());
            }
        }
        out
    }
}

/// Body of `photos.sending`, the answer to `photos.get`: the files
/// transfer that brings it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhotoSending {
    pub transfer: String,
}

/// Body of `photos.changed`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhotosChanged {}

/// Capability: tells and hears of new NectarLink builds (`event.update`).
pub const UPDATE_HINT: &str = "update.hint";

/// Body of `event.update`: a new build of NectarLink is out on `channel`.
/// A device that checks for updates (usually the PC, which is plugged in)
/// tells its peers, so a phone needn't check on its own. Only a hint: the
/// receiver checks the channel's feed itself before installing anything.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateHint {
    /// `stable` or `nightly`.
    pub channel: String,
    pub version: String,
}

impl UpdateHint {
    /// The hint if it's well formed: a known channel, and a short version
    /// of digits, letters, dots and dashes.
    pub fn sanitized(self) -> Option<Self> {
        let channel_ok = matches!(self.channel.as_str(), "stable" | "nightly");
        let version_ok = !self.version.is_empty()
            && self.version.len() <= 64
            && self.version.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+'));
        (channel_ok && version_ok).then_some(self)
    }
}

/// Body of `link.open`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkOpen {
    pub url: String,
    /// Optional human-readable title (e.g. the active video's title from the sender's media player).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

/// Never prints the link or title (protocol v0 §11).
impl std::fmt::Debug for LinkOpen {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LinkOpen")
            .field("bytes", &self.url.len())
            .field("has_title", &self.title.is_some())
            .finish()
    }
}

/// Limits for `task.notify` (`docs/protocol/actions.md`).
pub mod task_notify {
    /// Maximum UTF-8 bytes in a task identifier.
    pub const MAX_ID_BYTES: usize = 64;
    /// Maximum Unicode scalar values in a task title.
    pub const MAX_TITLE_CHARS: usize = 120;
    /// Maximum concurrent active tasks tracked per Node.
    pub const MAX_ACTIVE: usize = 32;
}

/// Body of `task.notify`: live or completed PC task status sent to the phone.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskNotify {
    /// Stable identifier for this watched task on the sender.
    pub id: String,
    /// Human-readable task name (e.g. `"cargo build --release"`).
    pub title: String,
    /// `true` while the task is running; `false` when it has finished or been dismissed.
    pub active: bool,
    /// Elapsed wall-clock time in milliseconds since the task started.
    #[serde(default)]
    pub elapsed_ms: u64,
    /// Process exit code when the task has finished (`active == false`).
    /// When `active == false` and `exit_code == None`, the ongoing notification is dismissed silently.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i32>,
}

/// Never prints the task title in logs (protocol v0 §11).
impl std::fmt::Debug for TaskNotify {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TaskNotify")
            .field("id", &self.id)
            .field("active", &self.active)
            .field("elapsed_ms", &self.elapsed_ms)
            .field("exit_code", &self.exit_code)
            .finish_non_exhaustive()
    }
}

impl TaskNotify {
    /// Whether `id` and `title` satisfy protocol bounds.
    pub fn is_valid(&self) -> bool {
        let id_ok = (1..=task_notify::MAX_ID_BYTES).contains(&self.id.len())
            && self.id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b':'));
        let title_trimmed = self.title.trim();
        let title_ok = !title_trimmed.is_empty()
            && self.title.chars().count() <= task_notify::MAX_TITLE_CHARS
            && !self.title.chars().any(char::is_control);
        id_ok && title_ok && (!self.active || self.exit_code.is_none())
    }

    /// Clamps and sanitizes a [`TaskNotify`] within protocol bounds, or returns `None` if invalid.
    pub fn sanitized(mut self) -> Option<Self> {
        let id: String = self
            .id
            .bytes()
            .filter(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b':'))
            .take(task_notify::MAX_ID_BYTES)
            .map(char::from)
            .collect();
        if id.is_empty() {
            return None;
        }
        let filtered_title: String = self.title.chars().filter(|c| !c.is_control()).collect();
        let mut title = filtered_title.trim().to_owned();
        truncate_chars(&mut title, task_notify::MAX_TITLE_CHARS);
        if title.is_empty() {
            return None;
        }
        self.id = id;
        self.title = title;
        if self.active {
            self.exit_code = None;
        }
        Some(self)
    }

    /// Formats `elapsed_ms` as `"Took 38s"`, `"Took 4m 12s"`, or `"Took 1h 04m"`.
    pub fn format_took(elapsed_ms: u64) -> String {
        let total_secs = elapsed_ms / 1000;
        let hours = total_secs / 3600;
        let mins = (total_secs % 3600) / 60;
        let secs = total_secs % 60;
        if hours > 0 {
            format!("Took {hours}h {mins:02}m")
        } else if mins > 0 {
            format!("Took {mins}m {secs:02}s")
        } else {
            format!("Took {secs}s")
        }
    }
}

// ---- Files (docs/protocol/files.md) ----

/// The files service and its one operation, for stream headers.
pub mod files {
    pub const SERVICE: &str = "files";
    pub const OP_SEND: &str = "send";
    pub const VERSION: u32 = 1;
    pub const OFFER: &str = "files.offer";
    pub const ACCEPT: &str = "files.accept";
    pub const DONE: &str = "files.done";
    pub const RESUME: &str = "files.resume";
    pub const CANCEL: &str = "files.cancel";
    /// Stream reset code for a cancelled transfer.
    pub const CANCELLED: u32 = 10;
    /// Stream reset code for a manually paused transfer (receiver keeps `.part` files).
    pub const PAUSED: u32 = 11;
    pub const MAX_FILES: usize = 5000;
    pub const MAX_NAME_BYTES: usize = 255;
    /// A file's folder: at most this many bytes and this many levels.
    pub const MAX_FOLDER_BYTES: usize = 1024;
    pub const MAX_FOLDER_DEPTH: usize = 32;
    /// Offered by PCs that save and convert voice recordings (`docs/protocol/recorder.md`).
    pub const RECORDER: &str = "recorder";
    /// Most markers on one voice recording.
    pub const MAX_MARKERS: usize = 256;
    /// Most UTF-8 bytes in a marker's label.
    pub const MAX_MARKER_LABEL_BYTES: usize = 256;
}

/// A timestamped marker placed during a voice recording (`docs/protocol/recorder.md`).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordingMarker {
    /// Elapsed milliseconds from the start of the recording (excluding pauses).
    pub at_ms: u64,
    /// Optional user label for the marker.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

/// Never prints the marker's label (protocol v0 §11).
impl std::fmt::Debug for RecordingMarker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RecordingMarker")
            .field("at_ms", &self.at_ms)
            .field("has_label", &self.label.is_some())
            .finish()
    }
}

impl RecordingMarker {
    pub fn is_valid(&self) -> bool {
        self.label.as_ref().is_none_or(|l| {
            !l.trim().is_empty()
                && l.len() <= files::MAX_MARKER_LABEL_BYTES
                && !l.chars().any(char::is_control)
        })
    }
}

/// One file of an offer.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileEntry {
    pub name: String,
    pub size: u64,
    /// The folder the file is in when a folder is sent: `/`-separated
    /// names, starting with the sent folder's own (`Trip/Day 1`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    /// Optional lowercase 64-character hex BLAKE3 digest of the file's full bytes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blake3: Option<String>,
}

/// Never prints the name (protocol v0 §11).
impl std::fmt::Debug for FileEntry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FileEntry").field("size", &self.size).finish_non_exhaustive()
    }
}

impl FileEntry {
    pub fn is_valid(&self) -> bool {
        is_valid_file_name(&self.name)
            && self.folder.as_deref().is_none_or(is_valid_folder)
            && self.blake3.as_deref().is_none_or(is_valid_blake3_hex)
    }
}

/// Body of `files.offer`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FilesOffer {
    pub id: String,
    pub files: Vec<FileEntry>,
    /// True when this transfer is a voice recording (`docs/protocol/recorder.md`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub recording: bool,
    /// Timestamped markers placed during the recording.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub markers: Vec<RecordingMarker>,
    /// True when the sender asked the receiver to open this single safe document
    /// with the OS default application once it finishes arriving (Rich Handoff).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub open_on_arrival: bool,
    /// Asks the receiver to show its share chooser after the files are saved.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub share_on_arrival: bool,
}

/// Never prints file names (protocol v0 §11).
impl std::fmt::Debug for FilesOffer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FilesOffer")
            .field("id", &self.id)
            .field("files", &self.files.len())
            .field("recording", &self.recording)
            .field("markers", &self.markers.len())
            .field("open_on_arrival", &self.open_on_arrival)
            .field("share_on_arrival", &self.share_on_arrival)
            .finish()
    }
}

/// Body of `files.accept`: bytes already received, per file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FilesAccept {
    pub have: Vec<u64>,
}

/// Body of `files.resume` and `files.cancel` control messages.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FilesControl {
    pub id: String,
}

impl FilesControl {
    pub fn is_valid(&self) -> bool {
        is_valid_transfer_id(&self.id)
    }
}

/// Whether a name is a plain file name the spec allows (no path, no
/// control characters, not `.` or `..`).
pub fn is_valid_file_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= files::MAX_NAME_BYTES
        && name != "."
        && name != ".."
        && !name.chars().any(|c| c == '/' || c == '\\' || c.is_control())
}

/// Whether a folder is 1-32 valid names joined by `/`, in at most
/// [`files::MAX_FOLDER_BYTES`].
pub fn is_valid_folder(folder: &str) -> bool {
    folder.len() <= files::MAX_FOLDER_BYTES
        && folder.split('/').count() <= files::MAX_FOLDER_DEPTH
        && folder.split('/').all(is_valid_file_name)
}

/// Whether a string is a 64-character ASCII hexadecimal BLAKE3 digest.
pub fn is_valid_blake3_hex(hex: &str) -> bool {
    hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Whether a transfer ID is 16-64 of `[A-Za-z0-9_-]`.
pub fn is_valid_transfer_id(id: &str) -> bool {
    (16..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

impl FilesOffer {
    pub fn is_valid(&self) -> bool {
        let files_ok = if self.recording {
            self.files.len() == 1
                && self.files[0].folder.is_none()
                && self.markers.len() <= files::MAX_MARKERS
                && self.markers.iter().all(RecordingMarker::is_valid)
        } else {
            (1..=files::MAX_FILES).contains(&self.files.len()) && self.markers.is_empty()
        };
        let handoff_ok = !self.open_on_arrival
            || (!self.recording && self.files.len() == 1 && self.files[0].folder.is_none());
        is_valid_transfer_id(&self.id) && files_ok && handoff_ok && self.files.iter().all(FileEntry::is_valid)
    }

    pub fn total_size(&self) -> u64 {
        self.files.iter().map(|f| f.size).fold(0, u64::saturating_add)
    }
}

// ---- Clipboard (docs/protocol/clipboard.md) ----

/// Largest clipboard text sent or accepted, in UTF-8 bytes.
pub const CLIP_MAX_BYTES: usize = 512 * 1024;

/// Body of `clip.set`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClipSet {
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub html: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rtf: Option<String>,
    /// A password or the like: the receiver marks it private on its clipboard and
    /// keeps no record of it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub sensitive: bool,
    /// Kept out of clipboard history on both devices while still landing on the
    /// receiver's clipboard (#1279).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub no_history: bool,
}

impl ClipSet {
    /// Whether the text and optional rich-text fields are within the spec's limits.
    pub fn is_valid(&self) -> bool {
        if self.text.is_empty() {
            return false;
        }
        let html_len = self.html.as_ref().map_or(0, String::len);
        let rtf_len = self.rtf.as_ref().map_or(0, String::len);
        self.text.len().saturating_add(html_len).saturating_add(rtf_len) <= CLIP_MAX_BYTES
    }
}

/// Never prints content (protocol v0 §11).
impl std::fmt::Debug for ClipSet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ClipSet")
            .field("bytes", &self.text.len())
            .field("has_html", &self.html.is_some())
            .field("has_rtf", &self.rtf.is_some())
            .field("no_history", &self.no_history)
            .finish()
    }
}

/// Clipboard images, which travel on their own stream.
pub mod clip {
    pub const SERVICE: &str = "clip";
    pub const OP_IMAGE: &str = "image";
    pub const VERSION: u32 = 1;
    pub const IMAGE: &str = "clip.image";
    /// The largest image sent or accepted.
    pub const MAX_IMAGE_BYTES: u64 = 32 * 1024 * 1024;
    /// Image types a receiver accepts.
    pub const IMAGE_TYPES: &[&str] = &["image/png", "image/jpeg"];
}

/// Body of `clip.image`: what follows on the stream.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClipImage {
    /// `image/png` or `image/jpeg`.
    pub mime: String,
    pub size: u64,
    /// Kept out of clipboard history on both devices while still landing on the
    /// receiver's clipboard (#1279).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub no_history: bool,
}

impl ClipImage {
    /// Whether the type and size are within the spec's limits.
    pub fn is_valid(&self) -> bool {
        clip::IMAGE_TYPES.contains(&self.mime.as_str()) && (1..=clip::MAX_IMAGE_BYTES).contains(&self.size)
    }
}

/// A paired device identity as stored in trust stores and exchanged in tests.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PeerIdentity {
    pub id: DeviceId,
    pub device: DeviceInfo,
}

/// Limits and wire constants for `remote.*` (`docs/protocol/remote.md`).
pub mod remote {
    /// One-byte QUIC datagram channel tag (`docs/protocol/v0.md` §4).
    pub const DATAGRAM_TAG: u8 = 0x01;
    /// Largest datagram body accepted after [`DATAGRAM_TAG`].
    pub const MAX_DATAGRAM_BYTES: usize = 256;
    /// Largest relative pointer step (`dx` or `dy`), in logical pixels.
    pub const MAX_MOVE_DELTA: f32 = 4000.0;
    /// Largest scroll step (`dx` or `dy`), in wheel notches.
    pub const MAX_SCROLL_DELTA: f32 = 200.0;
    /// Most UTF-8 bytes in one `Text` event.
    pub const MAX_TEXT_BYTES: usize = 256;
    /// Most modifiers on a key press.
    pub const MAX_MODS: usize = 4;
    /// Stream service and operation when falling back from datagrams.
    pub const SERVICE: &str = "remote";
    pub const OP_MOTION: &str = "motion";
    pub const VERSION: u32 = 1;
    /// The buttons a [`super::PadState`] may hold: the Xbox layout's, so
    /// `0x0800` (unused there) is never set.
    pub const PAD_BUTTONS: u16 = 0xF7FF;
}

/// A whole game controller at one moment, in the Xbox layout
/// (`docs/protocol/remote.md` §3.1). Each update carries everything, so one
/// lost on the way is made up for by the next.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PadState {
    /// Pressed buttons, XInput bits: `0x0001` up, `0x0002` down, `0x0004`
    /// left, `0x0008` right, `0x0010` start, `0x0020` back, `0x0040` left
    /// stick, `0x0080` right stick, `0x0100` LB, `0x0200` RB, `0x0400`
    /// guide, `0x1000` A, `0x2000` B, `0x4000` X, `0x8000` Y.
    #[serde(default)]
    pub buttons: u16,
    /// Left and right triggers, 0 (released) to 255 (all the way).
    #[serde(default)]
    pub lt: u8,
    #[serde(default)]
    pub rt: u8,
    /// Sticks, -32768 to 32767; `y` positive is up, as in XInput.
    #[serde(default)]
    pub lx: i16,
    #[serde(default)]
    pub ly: i16,
    #[serde(default)]
    pub rx: i16,
    #[serde(default)]
    pub ry: i16,
}

impl PadState {
    pub const A: u16 = 0x1000;
    pub const B: u16 = 0x2000;
    pub const X: u16 = 0x4000;
    pub const Y: u16 = 0x8000;
    pub const UP: u16 = 0x0001;
    pub const DOWN: u16 = 0x0002;
    pub const LEFT: u16 = 0x0004;
    pub const RIGHT: u16 = 0x0008;
    pub const START: u16 = 0x0010;
    pub const BACK: u16 = 0x0020;
    pub const LTHUMB: u16 = 0x0040;
    pub const RTHUMB: u16 = 0x0080;
    pub const LB: u16 = 0x0100;
    pub const RB: u16 = 0x0200;
    pub const GUIDE: u16 = 0x0400;

    pub fn is_valid(&self) -> bool {
        self.buttons & !remote::PAD_BUTTONS == 0
    }
}

/// A mouse button on the PC (`docs/protocol/remote.md` §3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MouseButton {
    Left,
    Right,
    Middle,
}

/// What to do with a [`MouseButton`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ButtonAction {
    Down,
    Up,
    Click,
}

/// A modifier held during a [`RemoteInput::Key`] press.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum KeyMod {
    Ctrl,
    Alt,
    Shift,
    Win,
}

/// A presentation remote action (`docs/protocol/remote.md` §3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SlideAction {
    Next,
    Previous,
    Start,
    Stop,
    Black,
}

/// Keys and shortcuts accepted by [`RemoteInput::Key`].
pub mod remote_keys {
    use super::KeyMod;

    pub const ENTER: &str = "enter";
    pub const BACKSPACE: &str = "backspace";
    pub const TAB: &str = "tab";
    pub const ESCAPE: &str = "escape";
    pub const SPACE: &str = "space";
    pub const LEFT: &str = "left";
    pub const RIGHT: &str = "right";
    pub const UP: &str = "up";
    pub const DOWN: &str = "down";
    pub const HOME: &str = "home";
    pub const END: &str = "end";
    pub const PAGE_UP: &str = "page_up";
    pub const PAGE_DOWN: &str = "page_down";
    pub const DELETE: &str = "delete";
    pub const F1: &str = "f1";
    pub const F2: &str = "f2";
    pub const F3: &str = "f3";
    pub const F4: &str = "f4";
    pub const F5: &str = "f5";
    pub const F6: &str = "f6";
    pub const F7: &str = "f7";
    pub const F8: &str = "f8";
    pub const F9: &str = "f9";
    pub const F10: &str = "f10";
    pub const F11: &str = "f11";
    pub const F12: &str = "f12";
    pub const WIN: &str = "win";

    pub const NAMED: &[&str] = &[
        ENTER, BACKSPACE, TAB, ESCAPE, SPACE, LEFT, RIGHT, UP, DOWN, HOME, END, PAGE_UP, PAGE_DOWN, DELETE,
        F1, F2, F3, F4, F5, F6, F7, F8, F9, F10, F11, F12, WIN,
    ];

    /// Common shortcut aliases (`mods` must be empty when using an alias).
    pub const COPY: &str = "copy";
    pub const PASTE: &str = "paste";
    pub const CUT: &str = "cut";
    pub const UNDO: &str = "undo";
    pub const SELECT_ALL: &str = "select_all";
    pub const TASK_VIEW: &str = "task_view";
    pub const LOCK: &str = "lock";

    pub const SHORTCUTS: &[&str] = &[COPY, PASTE, CUT, UNDO, SELECT_ALL, TASK_VIEW, LOCK];

    /// Whether `key` and `mods` form a valid [`super::RemoteInput::Key`].
    pub fn is_valid(key: &str, mods: &[KeyMod]) -> bool {
        if mods.len() > super::remote::MAX_MODS {
            return false;
        }
        // Reject duplicate modifiers.
        for (i, m) in mods.iter().enumerate() {
            if mods[i + 1..].contains(m) {
                return false;
            }
        }
        if NAMED.contains(&key) {
            return true;
        }
        if SHORTCUTS.contains(&key) {
            return mods.is_empty();
        }
        // Single ASCII lowercase letter or digit is valid when combined with at
        // least one modifier (e.g. Ctrl+C, Win+L, Alt+1).
        if let [b] = key.as_bytes() {
            return !mods.is_empty() && (b.is_ascii_lowercase() || b.is_ascii_digit());
        }
        false
    }
}

/// A touchpad gesture with more than two fingers, or a pinch, done the way
/// the PC's own touchpad would (`input.gestures`, `docs/protocol/remote.md`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TouchGesture {
    /// Three-finger tap.
    Search,
    /// Four-finger tap.
    Notifications,
    /// Three or four fingers up.
    TaskView,
    /// Three or four fingers down.
    ShowDesktop,
    /// Three fingers sideways: the app switcher opens and stays open until
    /// [`TouchGesture::SwitcherDone`], moving one app each time.
    SwitcherNext,
    SwitcherPrevious,
    /// The fingers lifted: the app picked in the switcher comes up.
    SwitcherDone,
    /// Four fingers sideways.
    DesktopNext,
    DesktopPrevious,
    /// Two fingers spreading or closing, one step each.
    ZoomIn,
    ZoomOut,
}

/// A step for the PC's screen magnifier (`input.magnifier`,
/// `docs/protocol/remote.md` §3.3): the whole screen zoomed around the pointer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MagnifyAction {
    /// Zoom in one step, turning the magnifier on if it's off.
    In,
    /// Zoom out one step; the last step turns it off.
    Out,
    /// Back to the normal size at once.
    Off,
}

/// An input event sent from a phone to a PC (`docs/protocol/remote.md`).
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum RemoteInput {
    /// Relative pointer motion in logical pixels (`dx` right, `dy` down).
    /// Travels in QUIC datagrams (or the `remote/motion` stream), never on the
    /// control stream.
    Move { dx: f32, dy: f32 },
    /// Mouse button press, release or click.
    Button { button: MouseButton, action: ButtonAction },
    /// Smooth or stepped scroll in wheel notches (`dx` right, `dy` vertical).
    Scroll { dx: f32, dy: f32 },
    /// Typed Unicode text.
    Text { text: String },
    /// A named key, modified key, or shortcut.
    Key {
        key: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        mods: Vec<KeyMod>,
    },
    /// A presentation remote action.
    Slide { action: SlideAction },
    /// Laser pointer position on the PC's primary screen (`0.0..=1.0`).
    Laser {
        on: bool,
        #[serde(default)]
        x: f32,
        #[serde(default)]
        y: f32,
    },
    /// The phone's game controller as it is now. Only to PCs that offer
    /// `input.gamepad`; repeated while the controller is open, so the PC lets
    /// go of everything when updates stop.
    Pad { pad: PadState },
    /// The phone closed its game controller: the PC unplugs it.
    #[serde(rename = "pad_off")]
    PadOff,
    /// A touchpad gesture. Only to PCs that offer `input.gestures`.
    Gesture { gesture: TouchGesture },
    /// The PC's screen magnifier. Only to PCs that offer `input.magnifier`.
    Magnify { action: MagnifyAction },
}

/// Never prints typed text (protocol v0 §11).
impl std::fmt::Debug for RemoteInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RemoteInput::Move { dx, dy } => write!(f, "Move({dx}, {dy})"),
            RemoteInput::Button { button, action } => write!(f, "Button({button:?}, {action:?})"),
            RemoteInput::Scroll { dx, dy } => write!(f, "Scroll({dx}, {dy})"),
            RemoteInput::Text { text } => write!(f, "Text({} bytes)", text.len()),
            RemoteInput::Key { key, mods } if mods.is_empty() => write!(f, "Key({key})"),
            RemoteInput::Key { key, mods } => write!(f, "Key({mods:?}+{key})"),
            RemoteInput::Slide { action } => write!(f, "Slide({action:?})"),
            RemoteInput::Laser { on: false, .. } => f.write_str("Laser(off)"),
            RemoteInput::Laser { on: true, x, y } => write!(f, "Laser({x}, {y})"),
            RemoteInput::Pad { pad } => write!(f, "Pad({pad:?})"),
            RemoteInput::PadOff => f.write_str("PadOff"),
            RemoteInput::Gesture { gesture } => write!(f, "Gesture({gesture:?})"),
            RemoteInput::Magnify { action } => write!(f, "Magnify({action:?})"),
        }
    }
}

impl RemoteInput {
    pub fn is_valid(&self) -> bool {
        match self {
            RemoteInput::Move { dx, dy } => {
                dx.is_finite()
                    && dy.is_finite()
                    && dx.abs() <= remote::MAX_MOVE_DELTA
                    && dy.abs() <= remote::MAX_MOVE_DELTA
            }
            RemoteInput::Button { .. } => true,
            RemoteInput::Scroll { dx, dy } => {
                dx.is_finite()
                    && dy.is_finite()
                    && dx.abs() <= remote::MAX_SCROLL_DELTA
                    && dy.abs() <= remote::MAX_SCROLL_DELTA
            }
            RemoteInput::Text { text } => {
                !text.is_empty()
                    && text.len() <= remote::MAX_TEXT_BYTES
                    && !text.chars().any(char::is_control)
            }
            RemoteInput::Key { key, mods } => remote_keys::is_valid(key, mods),
            RemoteInput::Slide { .. } => true,
            RemoteInput::Laser { on, x, y } => {
                x.is_finite()
                    && y.is_finite()
                    && (!*on || ((0.0..=1.0).contains(x) && (0.0..=1.0).contains(y)))
            }
            RemoteInput::Pad { pad } => pad.is_valid(),
            RemoteInput::PadOff => true,
            RemoteInput::Gesture { .. } | RemoteInput::Magnify { .. } => true,
        }
    }

    /// Whether this event may travel in a lossy QUIC datagram.
    pub fn is_datagram_allowed(&self) -> bool {
        matches!(
            self,
            RemoteInput::Move { .. }
                | RemoteInput::Scroll { .. }
                | RemoteInput::Laser { .. }
                | RemoteInput::Pad { .. }
        )
    }

    /// Whether this event may travel in a `remote.input` control request.
    /// Pointer motion (`Move`) never uses the control stream.
    pub fn is_control_allowed(&self) -> bool {
        !matches!(self, RemoteInput::Move { .. })
    }

    /// Encodes a datagram prefixed with [`remote::DATAGRAM_TAG`].
    pub fn to_datagram(&self) -> Vec<u8> {
        // Room for the largest one up front: no regrowing for each move.
        let mut out = Vec::with_capacity(1 + remote::MAX_DATAGRAM_BYTES);
        out.push(remote::DATAGRAM_TAG);
        let _ = ciborium::into_writer(self, &mut out);
        out
    }

    /// Decodes and validates a datagram prefixed with [`remote::DATAGRAM_TAG`].
    pub fn from_datagram(bytes: &[u8]) -> Result<Self, crate::ProtocolError> {
        if bytes.first().copied() != Some(remote::DATAGRAM_TAG) {
            return Err(crate::ProtocolError::BadMessage("unknown datagram channel tag".into()));
        }
        let body = &bytes[1..];
        if body.is_empty() {
            return Err(crate::ProtocolError::BadMessage("empty remote input datagram".into()));
        }
        if body.len() > remote::MAX_DATAGRAM_BYTES {
            return Err(crate::ProtocolError::FrameTooLarge(body.len()));
        }
        let input: Self =
            ciborium::from_reader(body).map_err(|e| crate::ProtocolError::BadMessage(e.to_string()))?;
        if !input.is_valid() || !input.is_datagram_allowed() {
            return Err(crate::ProtocolError::BadMessage("invalid remote input datagram".into()));
        }
        Ok(input)
    }
}

// ---- Phone toggles (docs/protocol/toggles.md) ----

/// Capability IDs for `phone.toggles` and `phone.toggle.set`.
pub mod toggles {
    pub const READ: &str = "toggles.read";
    pub const RINGER: &str = "toggles.ringer";
    pub const VOLUME: &str = "toggles.volume";
    pub const FLASHLIGHT: &str = "toggles.flashlight";
    pub const DND: &str = "toggles.dnd";
    pub const BRIGHTNESS: &str = "toggles.brightness";
    pub const WIFI: &str = "toggles.wifi";
    pub const BLUETOOTH: &str = "toggles.bluetooth";
    /// Turns location on or off (#746). Newer phones only: a PC shows the
    /// switch only when the phone offers it.
    pub const LOCATION: &str = "toggles.location";
    /// Phone advertises `PC_ACTIVE_WANT` when "Quiet while you use the PC" is on,
    /// and clears `pc_active` itself on disconnect so PCs only send transitions
    /// instead of refreshing `pc_active` every 30 s (#852).
    pub const PC_ACTIVE_OPT_IN: &str = "toggles.pc_active.opt_in";
    /// Phone wants `pc_active` updates right now ("Quiet while you use the PC" is on).
    pub const PC_ACTIVE_WANT: &str = "toggles.pc_active.want";
    pub const SHOW: &str = "toggles.show";
}

/// Toggle IDs in `phone.toggle.set`.
pub mod toggle_ids {
    pub const DND: &str = "dnd";
    pub const RINGER: &str = "ringer";
    pub const FLASHLIGHT: &str = "flashlight";
    pub const VOLUME: &str = "volume";
    pub const BRIGHTNESS: &str = "brightness";
    pub const WIFI: &str = "wifi";
    pub const BLUETOOTH: &str = "bluetooth";
    pub const LOCATION: &str = "location";
    pub const HOTSPOT: &str = "hotspot";
    pub const PC_ACTIVE: &str = "pc_active";
    pub const ALL: &[&str] =
        &[DND, RINGER, FLASHLIGHT, VOLUME, BRIGHTNESS, WIFI, BLUETOOTH, LOCATION, HOTSPOT, PC_ACTIVE];
}

/// Ringer modes for [`PhoneToggles::ringer`] and `phone.toggle.set` (`id = "ringer"`).
pub mod ringer_modes {
    pub const RING: &str = "ring";
    pub const VIBRATE: &str = "vibrate";
    pub const SILENT: &str = "silent";
}

/// Body of `phone.toggles` (`docs/protocol/toggles.md` §2.1): a phone's
/// current quick settings state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhoneToggles {
    pub dnd: bool,
    /// `"ring"`, `"vibrate"` or `"silent"`.
    pub ringer: String,
    /// `None` when the phone has no flash unit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flashlight: Option<bool>,
    /// Media volume, `0..=100`.
    pub volume: u8,
    /// Screen brightness, `0..=100`.
    pub brightness: u8,
    pub wifi: bool,
    pub bluetooth: bool,
    /// Location is on (#746); `None` from phones that don't share it, and
    /// left out on the wire then, so older apps on either side are unaffected.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub location: Option<bool>,
}

impl PhoneToggles {
    pub fn is_valid(&self) -> bool {
        matches!(self.ringer.as_str(), ringer_modes::RING | ringer_modes::VIBRATE | ringer_modes::SILENT)
            && self.volume <= 100
            && self.brightness <= 100
    }

    /// Validates `ringer` and clamps `volume` and `brightness` to `0..=100`.
    pub fn sanitized(mut self) -> Option<Self> {
        if !matches!(self.ringer.as_str(), ringer_modes::RING | ringer_modes::VIBRATE | ringer_modes::SILENT)
        {
            return None;
        }
        self.volume = self.volume.min(100);
        self.brightness = self.brightness.min(100);
        Some(self)
    }
}

/// A toggle value in [`PhoneToggleSet`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum PhoneToggleValue {
    Bool(bool),
    Level(u8),
    Mode(String),
}

/// Body of `phone.toggle.set` (`docs/protocol/toggles.md` §2.2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhoneToggleSet {
    pub id: String,
    pub value: PhoneToggleValue,
}

impl PhoneToggleSet {
    /// Checks that `id` is a known toggle and `value` has the type and range
    /// that toggle accepts.
    pub fn is_valid(&self) -> bool {
        match (self.id.as_str(), &self.value) {
            (
                toggle_ids::DND
                | toggle_ids::FLASHLIGHT
                | toggle_ids::WIFI
                | toggle_ids::BLUETOOTH
                | toggle_ids::LOCATION
                | toggle_ids::HOTSPOT
                | toggle_ids::PC_ACTIVE,
                PhoneToggleValue::Bool(_),
            ) => true,
            (toggle_ids::VOLUME | toggle_ids::BRIGHTNESS, PhoneToggleValue::Level(n)) => *n <= 100,
            (toggle_ids::RINGER, PhoneToggleValue::Mode(m)) => {
                matches!(m.as_str(), ringer_modes::RING | ringer_modes::VIBRATE | ringer_modes::SILENT)
            }
            _ => false,
        }
    }
}

// ---- Deck (docs/protocol/deck.md) ----

pub mod deck {
    /// Offered by PCs that share their Deck layout and live state and run Deck actions.
    pub const ACTIONS: &str = "deck.actions";
    /// Offered by PCs that share their active audio output devices and accept `pc.audio.set`.
    pub const PC_AUDIO: &str = "pc.audio";
    /// Offered by PCs that report their Wi-Fi and Bluetooth in `deck.state`
    /// and turn them on or off for `pc.radio.set` (#636).
    pub const PC_RADIOS: &str = "pc.radios";
    /// Maximum pages in a `DeckLayout`.
    pub const MAX_PAGES: usize = 8;
    /// Maximum tiles on a single `DeckPage`.
    pub const MAX_TILES_PER_PAGE: usize = 24;
    /// Maximum bytes in a page or tile ID.
    pub const MAX_ID_BYTES: usize = 64;
    /// Maximum UTF-8 bytes in a page name or tile label.
    pub const MAX_LABEL_BYTES: usize = 64;
    /// Maximum active audio output devices in a `DeckState`.
    pub const MAX_OUTPUT_DEVICES: usize = 32;
    /// Maximum `toggle` tiles on at once in a `DeckState`: every tile of every page.
    pub const MAX_TOGGLES_ON: usize = MAX_PAGES * MAX_TILES_PER_PAGE;
    /// Maximum bytes in an audio endpoint ID.
    pub const MAX_DEVICE_ID_BYTES: usize = 256;
    /// Maximum UTF-8 bytes in an audio endpoint friendly name.
    pub const MAX_DEVICE_NAME_BYTES: usize = 128;
}

/// Action kinds for [`DeckTile::kind`] (`docs/protocol/deck.md` §2.4).
pub mod deck_kinds {
    pub const MEDIA_PLAY_PAUSE: &str = "media_play_pause";
    pub const MEDIA_NEXT: &str = "media_next";
    pub const MEDIA_PREVIOUS: &str = "media_previous";
    pub const VOLUME_UP: &str = "volume_up";
    pub const VOLUME_DOWN: &str = "volume_down";
    pub const VOLUME_MUTE: &str = "volume_mute";
    pub const MIC_MUTE: &str = "mic_mute";
    pub const LOCK_PC: &str = "lock_pc";
    pub const SCREEN_OFF: &str = "screen_off";
    pub const SHOW_DESKTOP: &str = "show_desktop";
    pub const SWITCH_WINDOW: &str = "switch_window";
    pub const SCREENSHOT: &str = "screenshot";
    pub const SHORTCUT: &str = "shortcut";
    pub const OPEN_URL: &str = "open_url";
    pub const TYPE_TEXT: &str = "type_text";
    pub const LAUNCH_APP: &str = "launch_app";
    pub const RUN_COMMAND: &str = "run_command";
    /// Restarts the PC; phones ask first (#490).
    pub const RESTART_PC: &str = "restart_pc";
    /// Shuts the PC down; phones ask first (#490).
    pub const SHUT_DOWN_PC: &str = "shut_down_pc";
    /// Several actions in a row, with pauses between them (#490).
    pub const MACRO: &str = "macro";
    /// On and off in turn: one action turns it on, another off, and the
    /// tile shows which it is (`DeckState::toggles_on`, #640).
    pub const TOGGLE: &str = "toggle";
    /// The PC's screen magnifier one step in, one step out, or off.
    pub const ZOOM_IN: &str = "zoom_in";
    pub const ZOOM_OUT: &str = "zoom_out";
    pub const MAGNIFIER_OFF: &str = "magnifier_off";

    /// Kinds a phone asks about before pressing: they end what's running on the PC.
    pub fn needs_confirmation(kind: &str) -> bool {
        matches!(kind, RESTART_PC | SHUT_DOWN_PC)
    }

    pub const ALL: &[&str] = &[
        MEDIA_PLAY_PAUSE,
        MEDIA_NEXT,
        MEDIA_PREVIOUS,
        VOLUME_UP,
        VOLUME_DOWN,
        VOLUME_MUTE,
        MIC_MUTE,
        LOCK_PC,
        SCREEN_OFF,
        SHOW_DESKTOP,
        SWITCH_WINDOW,
        SCREENSHOT,
        SHORTCUT,
        OPEN_URL,
        TYPE_TEXT,
        LAUNCH_APP,
        RUN_COMMAND,
        RESTART_PC,
        SHUT_DOWN_PC,
        MACRO,
        TOGGLE,
        ZOOM_IN,
        ZOOM_OUT,
        MAGNIFIER_OFF,
    ];

    /// Default icon for an action kind.
    pub fn default_icon(kind: &str) -> &'static str {
        use super::deck_icons::*;
        match kind {
            MEDIA_PLAY_PAUSE => PLAY,
            MEDIA_NEXT => SKIP_NEXT,
            MEDIA_PREVIOUS => SKIP_PREVIOUS,
            VOLUME_UP => VOLUME_UP,
            VOLUME_DOWN => VOLUME_DOWN,
            VOLUME_MUTE => VOLUME_OFF,
            MIC_MUTE => MIC,
            LOCK_PC => LOCK,
            SCREEN_OFF | SHOW_DESKTOP => DESKTOP,
            SWITCH_WINDOW => SWITCH_WINDOW,
            SCREENSHOT => SCREENSHOT,
            SHORTCUT => SHORTCUT,
            OPEN_URL => GLOBE,
            TYPE_TEXT => TEXT,
            LAUNCH_APP => APP,
            RUN_COMMAND => TERMINAL,
            RESTART_PC => RESTART,
            SHUT_DOWN_PC => POWER,
            MACRO => BOLT,
            TOGGLE => super::deck_icons::TOGGLE,
            ZOOM_IN => super::deck_icons::ZOOM_IN,
            ZOOM_OUT => super::deck_icons::ZOOM_OUT,
            MAGNIFIER_OFF => super::deck_icons::MAGNIFIER_OFF,
            _ => SPARKLE,
        }
    }

    /// Default color for an action kind.
    pub fn default_color(kind: &str) -> &'static str {
        use super::deck_colors::*;
        match kind {
            MEDIA_PLAY_PAUSE => AMBER,
            MEDIA_NEXT | MEDIA_PREVIOUS => SLATE,
            VOLUME_UP | VOLUME_DOWN | VOLUME_MUTE => TEAL,
            MIC_MUTE => CORAL,
            LOCK_PC => RED,
            SCREEN_OFF | SHOW_DESKTOP | SWITCH_WINDOW => BLUE,
            SCREENSHOT => VIOLET,
            SHORTCUT => AMBER,
            OPEN_URL => BLUE,
            TYPE_TEXT => GREEN,
            LAUNCH_APP => TEAL,
            RUN_COMMAND => CORAL,
            RESTART_PC => AMBER,
            SHUT_DOWN_PC => RED,
            MACRO => VIOLET,
            TOGGLE => GREEN,
            ZOOM_IN | ZOOM_OUT | MAGNIFIER_OFF => SLATE,
            _ => AMBER,
        }
    }

    /// Default label for an action kind.
    pub fn default_label(kind: &str) -> &'static str {
        match kind {
            MEDIA_PLAY_PAUSE => "Play / pause",
            MEDIA_NEXT => "Next",
            MEDIA_PREVIOUS => "Previous",
            VOLUME_UP => "Volume up",
            VOLUME_DOWN => "Volume down",
            VOLUME_MUTE => "Mute audio",
            MIC_MUTE => "Mic mute",
            LOCK_PC => "Lock PC",
            SCREEN_OFF => "Turn the screens off",
            SHOW_DESKTOP => "Show desktop",
            SWITCH_WINDOW => "Switch window",
            SCREENSHOT => "Screenshot",
            SHORTCUT => "Shortcut",
            OPEN_URL => "Open website",
            TYPE_TEXT => "Type text",
            LAUNCH_APP => "Launch app",
            RUN_COMMAND => "Run command",
            RESTART_PC => "Restart",
            SHUT_DOWN_PC => "Shut down",
            MACRO => "Macro",
            TOGGLE => "On / off",
            ZOOM_IN => "Zoom in",
            ZOOM_OUT => "Zoom out",
            MAGNIFIER_OFF => "Magnifier off",
            _ => "Action",
        }
    }
}

/// Fixed icon identifiers for [`DeckTile::icon`] (`docs/protocol/deck.md` §2.4).
pub mod deck_icons {
    pub const PLAY: &str = "play";
    pub const PAUSE: &str = "pause";
    pub const SKIP_NEXT: &str = "skip_next";
    pub const SKIP_PREVIOUS: &str = "skip_previous";
    pub const VOLUME_UP: &str = "volume_up";
    pub const VOLUME_DOWN: &str = "volume_down";
    pub const VOLUME_OFF: &str = "volume_off";
    pub const MIC: &str = "mic";
    pub const MIC_OFF: &str = "mic_off";
    pub const LOCK: &str = "lock";
    pub const DESKTOP: &str = "desktop";
    pub const SWITCH_WINDOW: &str = "switch_window";
    pub const SCREENSHOT: &str = "screenshot";
    pub const SHORTCUT: &str = "shortcut";
    pub const GLOBE: &str = "globe";
    pub const TEXT: &str = "text";
    pub const APP: &str = "app";
    pub const TERMINAL: &str = "terminal";
    pub const SPARKLE: &str = "sparkle";
    pub const STAR: &str = "star";
    pub const POWER: &str = "power";
    pub const RESTART: &str = "restart";
    pub const BOLT: &str = "bolt";
    /// A switch: for on/off tiles (#640).
    pub const TOGGLE: &str = "toggle";
    /// A magnifying glass with a plus, with a minus, and struck through.
    pub const ZOOM_IN: &str = "zoom_in";
    pub const ZOOM_OUT: &str = "zoom_out";
    pub const MAGNIFIER_OFF: &str = "magnifier_off";

    pub const ALL: &[&str] = &[
        PLAY,
        PAUSE,
        SKIP_NEXT,
        SKIP_PREVIOUS,
        VOLUME_UP,
        VOLUME_DOWN,
        VOLUME_OFF,
        MIC,
        MIC_OFF,
        LOCK,
        DESKTOP,
        SWITCH_WINDOW,
        SCREENSHOT,
        SHORTCUT,
        GLOBE,
        TEXT,
        APP,
        TERMINAL,
        SPARKLE,
        STAR,
        POWER,
        RESTART,
        BOLT,
        TOGGLE,
        ZOOM_IN,
        ZOOM_OUT,
        MAGNIFIER_OFF,
    ];
}

/// Fixed color identifiers for [`DeckTile::color`] (`docs/protocol/deck.md` §2.4).
pub mod deck_colors {
    pub const AMBER: &str = "amber";
    pub const CORAL: &str = "coral";
    pub const RED: &str = "red";
    pub const TEAL: &str = "teal";
    pub const GREEN: &str = "green";
    pub const BLUE: &str = "blue";
    pub const VIOLET: &str = "violet";
    pub const SLATE: &str = "slate";

    pub const ALL: &[&str] = &[AMBER, CORAL, RED, TEAL, GREEN, BLUE, VIOLET, SLATE];
}

/// Whether a Deck page or tile ID is 1..=64 ASCII alphanumeric, `_`, `-`, or `.` characters.
pub fn is_valid_deck_id(id: &str) -> bool {
    (1..=deck::MAX_ID_BYTES).contains(&id.len())
        && id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
}

fn is_valid_deck_label(s: &str) -> bool {
    let trimmed = s.trim();
    !trimmed.is_empty() && s.len() <= deck::MAX_LABEL_BYTES && !s.chars().any(char::is_control)
}

fn sanitize_deck_label(s: &str) -> Option<String> {
    let filtered: String = s.chars().filter(|c| !c.is_control()).collect();
    let trimmed = filtered.trim();
    if trimmed.is_empty() {
        return None;
    }
    let mut end = trimmed.len().min(deck::MAX_LABEL_BYTES);
    while end > 0 && !trimmed.is_char_boundary(end) {
        end -= 1;
    }
    let out = trimmed[..end].trim().to_owned();
    (!out.is_empty()).then_some(out)
}

/// One tile in a [`DeckPage`] (`docs/protocol/deck.md` §2.1).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeckTile {
    pub id: String,
    pub label: String,
    pub icon: String,
    pub color: String,
    pub kind: String,
    /// Pressing it runs a shell command on the PC, so it needs the
    /// `commands` toggle like a `run_command` tile (a macro with a command
    /// step, #490). Left out when false.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub needs_commands: bool,
    /// The ID of the picture the user gave it, shown instead of its icon;
    /// the phone gets it with `deck.image` (#490). Left out when none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
}

/// Never prints the user label (protocol v0 §11).
impl std::fmt::Debug for DeckTile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DeckTile")
            .field("id", &self.id)
            .field("icon", &self.icon)
            .field("color", &self.color)
            .field("kind", &self.kind)
            .finish_non_exhaustive()
    }
}

impl DeckTile {
    pub fn is_valid(&self) -> bool {
        is_valid_deck_id(&self.id)
            && is_valid_deck_label(&self.label)
            && deck_icons::ALL.contains(&self.icon.as_str())
            && deck_colors::ALL.contains(&self.color.as_str())
            && deck_kinds::ALL.contains(&self.kind.as_str())
            && self.image.as_deref().is_none_or(deck_image::is_valid_id)
    }

    pub fn sanitized(self) -> Option<Self> {
        if !is_valid_deck_id(&self.id) || !deck_kinds::ALL.contains(&self.kind.as_str()) {
            return None;
        }
        let raw_label = sanitize_deck_label(&self.label)?;
        let label = match (self.kind.as_str(), raw_label.as_str()) {
            (deck_kinds::MEDIA_PLAY_PAUSE, "Play / Pause") => "Play / pause".into(),
            (deck_kinds::VOLUME_UP, "Volume Up") => "Volume up".into(),
            (deck_kinds::VOLUME_DOWN, "Volume Down") => "Volume down".into(),
            (deck_kinds::VOLUME_MUTE, "Mute Audio") => "Mute audio".into(),
            (deck_kinds::MIC_MUTE, "Mic Mute") => "Mic mute".into(),
            (deck_kinds::SHOW_DESKTOP, "Show Desktop") => "Show desktop".into(),
            (deck_kinds::SWITCH_WINDOW, "Switch Window") => "Switch window".into(),
            (deck_kinds::OPEN_URL, "Open Website") => "Open website".into(),
            (deck_kinds::TYPE_TEXT, "Type Text") => "Type text".into(),
            (deck_kinds::LAUNCH_APP, "Launch App") => "Launch app".into(),
            (deck_kinds::RUN_COMMAND, "Run Command") => "Run command".into(),
            _ => raw_label,
        };
        let icon = if deck_icons::ALL.contains(&self.icon.as_str()) {
            self.icon
        } else {
            deck_kinds::default_icon(&self.kind).into()
        };
        let color = if deck_colors::ALL.contains(&self.color.as_str()) {
            self.color
        } else {
            deck_kinds::default_color(&self.kind).into()
        };
        Some(DeckTile {
            id: self.id,
            label,
            icon,
            color,
            kind: self.kind,
            needs_commands: self.needs_commands,
            // A picture that can't be fetched is no picture: the icon shows.
            image: self.image.filter(|id| deck_image::is_valid_id(id)),
        })
    }
}

/// One page of tiles in [`DeckLayout`] (`docs/protocol/deck.md` §2.1).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeckPage {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub tiles: Vec<DeckTile>,
}

/// Never prints the page name (protocol v0 §11).
impl std::fmt::Debug for DeckPage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DeckPage")
            .field("id", &self.id)
            .field("tiles", &self.tiles.len())
            .finish_non_exhaustive()
    }
}

/// Body of `deck.layout`: pages and tiles configured on the PC (`docs/protocol/deck.md` §2.1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeckLayout {
    pub pages: Vec<DeckPage>,
}

impl DeckLayout {
    pub fn is_valid(&self) -> bool {
        if !(1..=deck::MAX_PAGES).contains(&self.pages.len()) {
            return false;
        }
        let mut page_ids = std::collections::BTreeSet::new();
        let mut tile_ids = std::collections::BTreeSet::new();
        for page in &self.pages {
            if !is_valid_deck_id(&page.id)
                || !is_valid_deck_label(&page.name)
                || page.tiles.len() > deck::MAX_TILES_PER_PAGE
                || !page_ids.insert(page.id.as_str())
            {
                return false;
            }
            for tile in &page.tiles {
                if !tile.is_valid() || !tile_ids.insert(tile.id.as_str()) {
                    return false;
                }
            }
        }
        true
    }

    pub fn sanitized(self) -> Option<Self> {
        let mut page_ids = std::collections::BTreeSet::new();
        let mut tile_ids = std::collections::BTreeSet::new();
        let mut pages = Vec::new();
        for page in self.pages {
            if pages.len() >= deck::MAX_PAGES {
                break;
            }
            if !is_valid_deck_id(&page.id) || !page_ids.insert(page.id.clone()) {
                continue;
            }
            let Some(name) = sanitize_deck_label(&page.name) else {
                continue;
            };
            let mut tiles = Vec::new();
            for tile in page.tiles {
                if tiles.len() >= deck::MAX_TILES_PER_PAGE {
                    break;
                }
                if let Some(clean) = tile.sanitized()
                    && tile_ids.insert(clean.id.clone())
                {
                    tiles.push(clean);
                }
            }
            pages.push(DeckPage { id: page.id, name, tiles });
        }
        (!pages.is_empty()).then_some(DeckLayout { pages })
    }

    /// Finds a tile by ID across all pages.
    pub fn tile(&self, id: &str) -> Option<&DeckTile> {
        self.pages.iter().flat_map(|p| p.tiles.iter()).find(|t| t.id == id)
    }

    /// The default single-page Deck layout (`docs/protocol/deck.md`).
    pub fn default_layout() -> Self {
        let tile = |id: &str, kind: &str| DeckTile {
            id: id.into(),
            label: deck_kinds::default_label(kind).into(),
            icon: deck_kinds::default_icon(kind).into(),
            color: deck_kinds::default_color(kind).into(),
            kind: kind.into(),
            needs_commands: false,
            image: None,
        };
        DeckLayout {
            pages: vec![DeckPage {
                id: "main".into(),
                name: "Main".into(),
                tiles: vec![
                    tile("play_pause", deck_kinds::MEDIA_PLAY_PAUSE),
                    tile("prev_track", deck_kinds::MEDIA_PREVIOUS),
                    tile("next_track", deck_kinds::MEDIA_NEXT),
                    tile("vol_down", deck_kinds::VOLUME_DOWN),
                    tile("vol_up", deck_kinds::VOLUME_UP),
                    tile("vol_mute", deck_kinds::VOLUME_MUTE),
                    tile("mic_mute", deck_kinds::MIC_MUTE),
                    tile("show_desktop", deck_kinds::SHOW_DESKTOP),
                    tile("switch_window", deck_kinds::SWITCH_WINDOW),
                    tile("screenshot", deck_kinds::SCREENSHOT),
                    tile("lock_pc", deck_kinds::LOCK_PC),
                ],
            }],
        }
    }
}

impl Default for DeckLayout {
    fn default() -> Self {
        Self::default_layout()
    }
}

/// One active audio output endpoint on the PC (`docs/protocol/deck.md` §2.2).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AudioOutputDevice {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub is_default: bool,
}

/// Never prints the user's audio device name or system ID in logs (protocol v0 §11).
impl std::fmt::Debug for AudioOutputDevice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AudioOutputDevice").field("is_default", &self.is_default).finish_non_exhaustive()
    }
}

impl AudioOutputDevice {
    pub fn is_valid(&self) -> bool {
        let id = self.id.trim();
        let name = self.name.trim();
        !id.is_empty()
            && self.id.len() <= deck::MAX_DEVICE_ID_BYTES
            && !self.id.chars().any(char::is_control)
            && !name.is_empty()
            && self.name.len() <= deck::MAX_DEVICE_NAME_BYTES
            && !self.name.chars().any(char::is_control)
    }

    pub fn sanitized(self) -> Option<Self> {
        let id: String = self.id.chars().filter(|c| !c.is_control()).collect();
        let id = id.trim();
        if id.is_empty() || id.len() > deck::MAX_DEVICE_ID_BYTES {
            return None;
        }
        let name: String = self.name.chars().filter(|c| !c.is_control()).collect();
        let name = name.trim();
        if name.is_empty() {
            return None;
        }
        let mut end = name.len().min(deck::MAX_DEVICE_NAME_BYTES);
        while end > 0 && !name.is_char_boundary(end) {
            end -= 1;
        }
        let name = name[..end].trim().to_owned();
        if name.is_empty() {
            return None;
        }
        Some(AudioOutputDevice { id: id.to_owned(), name, is_default: self.is_default })
    }
}

/// Body of `deck.state`: live PC state reflected on Deck tiles (`docs/protocol/deck.md` §2.2).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeckState {
    #[serde(default)]
    pub playing: bool,
    #[serde(default)]
    pub volume: u8,
    #[serde(default)]
    pub muted: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mic_muted: Option<bool>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub output_devices: Vec<AudioOutputDevice>,
    /// The `toggle` tiles that are on, by ID (#640). Left out when none are.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub toggles_on: Vec<String>,
    /// Whether the PC's Wi-Fi is on; left out when it has none or can't tell (#636).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wifi: Option<bool>,
    /// Whether the PC's Bluetooth is on; left out when it has none or can't tell (#636).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bluetooth: Option<bool>,
    /// Whether the PC's session is locked; left out when the PC can't tell (#1341).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub locked: Option<bool>,
}

impl DeckState {
    pub fn is_valid(&self) -> bool {
        self.volume <= 100
            && self.output_devices.len() <= deck::MAX_OUTPUT_DEVICES
            && self.output_devices.iter().all(AudioOutputDevice::is_valid)
            && self.toggles_on.len() <= deck::MAX_TOGGLES_ON
            && self.toggles_on.iter().all(|id| is_valid_deck_id(id))
    }

    pub fn sanitized(mut self) -> Option<Self> {
        self.volume = self.volume.min(100);
        self.output_devices = self
            .output_devices
            .into_iter()
            .filter_map(AudioOutputDevice::sanitized)
            .take(deck::MAX_OUTPUT_DEVICES)
            .collect();
        self.toggles_on.retain(|id| is_valid_deck_id(id));
        self.toggles_on.truncate(deck::MAX_TOGGLES_ON);
        Some(self)
    }

    /// Whether the `toggle` tile `id` is on.
    pub fn is_on(&self, id: &str) -> bool {
        self.toggles_on.iter().any(|t| t == id)
    }

    /// Friendly name of the default audio output device, if reported.
    pub fn default_output_name(&self) -> Option<&str> {
        self.output_devices
            .iter()
            .find(|d| d.is_default)
            .or_else(|| self.output_devices.first())
            .map(|d| d.name.as_str())
    }

    /// Short live status text for a tile of `kind`, if `kind` is a live tile.
    pub fn tile_status(&self, kind: &str) -> Option<String> {
        match kind {
            deck_kinds::MEDIA_PLAY_PAUSE => {
                Some(if self.playing { "Playing".into() } else { "Paused".into() })
            }
            deck_kinds::VOLUME_UP | deck_kinds::VOLUME_DOWN => Some(if self.muted {
                format!("Muted · {}%", self.volume)
            } else {
                format!("{}%", self.volume)
            }),
            deck_kinds::VOLUME_MUTE => {
                Some(if self.muted { "Muted".into() } else { format!("{}%", self.volume) })
            }
            deck_kinds::MIC_MUTE => match self.mic_muted {
                Some(true) => Some("Muted".into()),
                Some(false) => Some("Live".into()),
                None => Some("No mic".into()),
            },
            _ => None,
        }
    }
}

/// Deck tile pictures (#490, `docs/protocol/deck.md` §2.7).
pub mod deck_image {
    /// An image's ID: the first 16 bytes of its PNG's SHA-256, in lowercase hex.
    pub const ID_LEN: usize = 32;
    /// A tile picture's PNG, at most.
    pub const MAX_BYTES: usize = 64 * 1024;
    /// Its width and height, at most.
    pub const MAX_SIDE: u32 = 256;

    pub fn is_valid_id(id: &str) -> bool {
        id.len() == ID_LEN && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    }

    /// Whether `png` is a PNG a tile may show: its signature and header,
    /// [`MAX_BYTES`] at most and [`MAX_SIDE`] wide and high at most. Only the
    /// header is read; whoever shows it still decodes it with care.
    pub fn is_valid_png(png: &[u8]) -> bool {
        const SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";
        if png.len() > MAX_BYTES || png.len() < 24 || !png.starts_with(SIGNATURE) || &png[12..16] != b"IHDR" {
            return false;
        }
        let side = |at: usize| u32::from_be_bytes([png[at], png[at + 1], png[at + 2], png[at + 3]]);
        (1..=MAX_SIDE).contains(&side(16)) && (1..=MAX_SIDE).contains(&side(20))
    }
}

/// Body of `deck.image`: asks the PC for the picture a tile names (#490).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeckImageGet {
    pub id: String,
}

impl DeckImageGet {
    pub fn is_valid(&self) -> bool {
        deck_image::is_valid_id(&self.id)
    }
}

/// Body of `deck.image.data`: a tile's picture, a PNG.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeckImage {
    pub id: String,
    #[serde(with = "serde_bytes")]
    pub png: Vec<u8>,
}

/// Never prints the picture.
impl std::fmt::Debug for DeckImage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DeckImage").field("id", &self.id).field("bytes", &self.png.len()).finish()
    }
}

/// Body of `deck.press`: asks the PC to run a tile's action (`docs/protocol/deck.md` §2.3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeckPress {
    pub tile: String,
}

impl DeckPress {
    pub fn is_valid(&self) -> bool {
        is_valid_deck_id(&self.tile)
    }
}

/// Body of `pc.audio.set`: asks the PC to change its master speaker volume
/// (`0..=100`), mute state, and/or default output device
/// (`docs/protocol/deck.md` §2.4).
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PcAudioSet {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub volume: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub muted: Option<bool>,
    /// The `id` of one of the PC's `output_devices` to make its default output.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<String>,
    /// The phone's volume buttons asked for `volume` or `muted` (#643): the PC
    /// may press its own volume keys instead, so its volume pop-up shows.
    /// PCs from before it ignore it and set the level.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub keys: bool,
}

/// Never prints the output device's system ID in logs (protocol v0 §11).
impl std::fmt::Debug for PcAudioSet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PcAudioSet")
            .field("volume", &self.volume)
            .field("muted", &self.muted)
            .field("output", &self.output.as_ref().map(|_| "…"))
            .field("keys", &self.keys)
            .finish()
    }
}

impl PcAudioSet {
    pub fn is_valid(&self) -> bool {
        let vol_ok = self.volume.is_none_or(|v| v <= 100 || v == 200 || v == 201);
        let phone_speaker = self.volume.is_some_and(|v| v == 200 || v == 201);
        // The phone-speaker sentinels are a request of their own, not a volume
        // level to combine with mute or an output change.
        let phone_speaker_ok = !phone_speaker || (self.muted.is_none() && self.output.is_none());
        let output_ok = self.output.as_deref().is_none_or(|id| {
            !id.trim().is_empty()
                && id.len() <= deck::MAX_DEVICE_ID_BYTES
                && !id.chars().any(char::is_control)
        });
        (self.volume.is_some() || self.muted.is_some() || self.output.is_some())
            && vol_ok
            && phone_speaker_ok
            && output_ok
    }
}

/// Body of `pc.radio.set`: turn the PC's Wi-Fi and/or Bluetooth on or off
/// (`docs/protocol/deck.md` §2.6, #636).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PcRadioSet {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wifi: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bluetooth: Option<bool>,
}

impl PcRadioSet {
    pub fn is_valid(&self) -> bool {
        self.wifi.is_some() || self.bluetooth.is_some()
    }
}

// ---- Storage (docs/protocol/storage.md) ----

pub mod storage {
    /// Offered by phones that list folders and read files in shared storage.
    pub const READ: &str = "storage.read";
    /// Offered by phones that create folders, write/upload files, rename and delete entries.
    pub const WRITE: &str = "storage.write";
    /// Offered by phones that return small JPEG thumbnails for photos and videos in shared storage.
    pub const THUMB: &str = "storage.thumb";
    /// Offered by PCs that mount phone storage in File Explorer.
    pub const MOUNT: &str = "storage.mount";
    pub const SERVICE: &str = "storage";
    pub const OP_READ: &str = "read";
    pub const OP_WRITE: &str = "write";
    pub const VERSION: u32 = 1;
    /// Maximum UTF-8 bytes in a relative storage path.
    pub const MAX_PATH_BYTES: usize = 1024;
    /// Maximum `/`-separated path segments.
    pub const MAX_SEGMENTS: usize = 32;
    /// Maximum UTF-8 bytes in a single entry name.
    pub const MAX_NAME_BYTES: usize = 255;
    /// Maximum bytes in a write upload ID.
    pub const MAX_ID_BYTES: usize = 64;
    /// Target longest side of a storage thumbnail, in pixels.
    pub const THUMB_PX: u32 = 256;
    /// Maximum bytes in a `storage.thumb.data` JPEG payload.
    pub const MAX_THUMB_BYTES: usize = 32 * 1024;
}

/// Whether `name` is a valid single storage entry name (`1..=255` UTF-8 bytes,
/// not `"."` or `".."`, no `/`, `\`, NUL, or control characters).
pub fn is_valid_storage_name(name: &str) -> bool {
    (1..=storage::MAX_NAME_BYTES).contains(&name.len())
        && name != "."
        && name != ".."
        && !name.chars().any(|c| c == '/' || c == '\\' || c.is_control())
}

/// Whether `path` is a valid non-empty relative storage path (`"DCIM/Camera"`,
/// `"report.pdf"`): `1..=32` `/`-separated segments, at most 1 024 bytes, no
/// leading or trailing `/`, no `.` or `..` segments, no `\` or control chars.
pub fn is_valid_storage_path(path: &str) -> bool {
    if path.is_empty() || path.len() > storage::MAX_PATH_BYTES || path.starts_with('/') || path.ends_with('/')
    {
        return false;
    }
    let mut count = 0usize;
    for seg in path.split('/') {
        count += 1;
        if count > storage::MAX_SEGMENTS || !is_valid_storage_name(seg) {
            return false;
        }
    }
    count >= 1
}

/// Whether `path` is a valid storage directory path (`""` for the shared root,
/// or a valid relative path).
pub fn is_valid_storage_dir_path(path: &str) -> bool {
    path.is_empty() || is_valid_storage_path(path)
}

/// Whether `id` is a valid upload ID (`1..=64` printable ASCII characters
/// without `/` or `\`).
pub fn is_valid_storage_id(id: &str) -> bool {
    (1..=storage::MAX_ID_BYTES).contains(&id.len())
        && id.bytes().all(|b| (0x21..=0x7e).contains(&b) && b != b'/' && b != b'\\')
}

/// Body of `storage.list` (`docs/protocol/storage.md` §3.1).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StorageList {
    pub path: String,
    /// Entries to skip, for the next page of a folder whose entries don't
    /// fit one answer. Absent (0) from devices before paging, which then get
    /// the first page only, as before.
    #[serde(default, skip_serializing_if = "is_zero_u64")]
    pub offset: u64,
}

fn is_zero_u64(n: &u64) -> bool {
    *n == 0
}

impl std::fmt::Debug for StorageList {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StorageList").finish_non_exhaustive()
    }
}

impl StorageList {
    pub fn is_valid(&self) -> bool {
        is_valid_storage_dir_path(&self.path)
    }
}

/// One directory entry in `storage.entries` (`docs/protocol/storage.md` §3).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StorageEntry {
    pub name: String,
    pub size: u64,
    /// Last-modified time in Unix milliseconds.
    pub modified: i64,
    pub is_dir: bool,
}

/// Never prints entry names in logs (protocol v0 §11).
impl std::fmt::Debug for StorageEntry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StorageEntry")
            .field("size", &self.size)
            .field("modified", &self.modified)
            .field("is_dir", &self.is_dir)
            .finish_non_exhaustive()
    }
}

impl StorageEntry {
    pub fn is_valid(&self) -> bool {
        is_valid_storage_name(&self.name) && self.modified >= 0
    }

    pub fn sanitized(mut self) -> Option<Self> {
        if !is_valid_storage_name(&self.name) {
            return None;
        }
        self.modified = self.modified.max(0);
        if self.is_dir {
            self.size = 0;
        }
        Some(self)
    }
}

/// Body of `storage.entries`: immediate children of a listed folder.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StorageEntries {
    #[serde(default)]
    pub entries: Vec<StorageEntry>,
    /// More entries follow: ask again with `offset` past these.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub more: bool,
}

/// Body of `storage.read` on a `storage/read` stream (`docs/protocol/storage.md` §4.1).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StorageRead {
    pub path: String,
    #[serde(default)]
    pub offset: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub length: Option<u64>,
}

impl std::fmt::Debug for StorageRead {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StorageRead")
            .field("offset", &self.offset)
            .field("length", &self.length)
            .finish_non_exhaustive()
    }
}

impl StorageRead {
    pub fn is_valid(&self) -> bool {
        is_valid_storage_path(&self.path)
    }
}

/// Body of `storage.read.meta`: precedes the raw file bytes on a `storage/read` stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct StorageReadMeta {
    pub size: u64,
    pub modified: i64,
    pub length: u64,
}

/// Body of `storage.write` on a `storage/write` stream (`docs/protocol/storage.md` §4.2).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StorageWriteOffer {
    pub id: String,
    pub path: String,
    pub size: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modified: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blake3: Option<String>,
}

impl std::fmt::Debug for StorageWriteOffer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StorageWriteOffer")
            .field("id", &self.id)
            .field("size", &self.size)
            .finish_non_exhaustive()
    }
}

impl StorageWriteOffer {
    pub fn is_valid(&self) -> bool {
        is_valid_storage_id(&self.id)
            && is_valid_storage_path(&self.path)
            && self.modified.is_none_or(|m| m >= 0)
            && self.blake3.as_deref().is_none_or(is_valid_blake3_hex)
    }
}

/// Body of `storage.write.accept`: how many bytes the phone already has for this upload.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct StorageWriteAccept {
    pub have: u64,
}

/// Body of `storage.write.done`: sent by the phone after committing the uploaded file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct StorageWriteDone {
    pub size: u64,
    pub modified: i64,
    /// `modified` is the date the file has now, the one `storage.list` shows.
    /// Peers before 0.1.6 leave it out and answer with the date asked for.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub actual: bool,
}

/// Body of `storage.mkdir` (`docs/protocol/storage.md` §3.2).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StorageMkdir {
    pub path: String,
}

impl std::fmt::Debug for StorageMkdir {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StorageMkdir").finish_non_exhaustive()
    }
}

impl StorageMkdir {
    pub fn is_valid(&self) -> bool {
        is_valid_storage_path(&self.path)
    }
}

/// Body of `storage.rename` (`docs/protocol/storage.md` §3.3).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StorageRename {
    pub from: String,
    pub to: String,
    /// Replace a file already at `to`, as a rename on a disk does (a safe
    /// save's last step). Without it, a file at `to` refuses the rename. A
    /// folder at `to` always does. Devices from before it ignore it and refuse.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub replace: bool,
}

impl std::fmt::Debug for StorageRename {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StorageRename").finish_non_exhaustive()
    }
}

impl StorageRename {
    pub fn is_valid(&self) -> bool {
        is_valid_storage_path(&self.from) && is_valid_storage_path(&self.to) && self.from != self.to
    }
}

/// Body of `storage.delete` (`docs/protocol/storage.md` §3.4).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StorageDelete {
    pub path: String,
    #[serde(default)]
    pub confirmed: bool,
}

impl std::fmt::Debug for StorageDelete {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StorageDelete").field("confirmed", &self.confirmed).finish_non_exhaustive()
    }
}

impl StorageDelete {
    pub fn is_valid(&self) -> bool {
        is_valid_storage_path(&self.path)
    }
}

/// Body of `storage.changed` (`docs/protocol/storage.md` §3.5).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StorageChanged {
    pub path: String,
}

impl std::fmt::Debug for StorageChanged {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StorageChanged").finish_non_exhaustive()
    }
}

impl StorageChanged {
    pub fn is_valid(&self) -> bool {
        is_valid_storage_dir_path(&self.path)
    }
}

/// Body of `storage.thumb` (`docs/protocol/storage.md` §3.6).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StorageThumb {
    pub path: String,
}

impl std::fmt::Debug for StorageThumb {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StorageThumb").finish_non_exhaustive()
    }
}

impl StorageThumb {
    pub fn is_valid(&self) -> bool {
        is_valid_storage_path(&self.path)
    }
}

/// Body of `storage.thumb.data`: small JPEG thumbnail of a photo or video.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StorageThumbData {
    #[serde(with = "serde_bytes")]
    pub data: Vec<u8>,
}

/// Never prints thumbnail bytes (protocol v0 §11).
impl std::fmt::Debug for StorageThumbData {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StorageThumbData").field("bytes", &self.data.len()).finish()
    }
}

impl StorageThumbData {
    /// A JPEG within the byte bound and [`storage::THUMB_PX`] a side, checked
    /// from its header before anything decodes it.
    pub fn is_valid(&self) -> bool {
        valid_jpeg_within(&self.data, storage::MAX_THUMB_BYTES, storage::THUMB_PX)
    }
}

/// Body of `storage.ftp_info`: empty request asking a paired PC for its
/// active per-session LAN FTP/FTPS connection details (#1362).
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StorageFtpInfoRequest {}

/// Body of `storage.ftp_info.reply`: active per-session LAN FTP/FTPS details
/// from a paired PC so a paired phone can show/copy them into a third-party
/// file manager.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StorageFtpInfo {
    pub hosts: Vec<String>,
    pub port: u16,
    pub username: String,
    pub password: String,
    pub urls: Vec<String>,
    pub require_tls: bool,
    #[serde(default)]
    pub cert_fingerprint: String,
    #[serde(default)]
    pub passive_start: u16,
    #[serde(default)]
    pub passive_end: u16,
    #[serde(default)]
    pub folders: Vec<String>,
}

/// Never prints session credentials or URLs (protocol v0 §11).
impl std::fmt::Debug for StorageFtpInfo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StorageFtpInfo")
            .field("hosts", &self.hosts.len())
            .field("port", &self.port)
            .field("require_tls", &self.require_tls)
            .field("folders", &self.folders.len())
            .finish()
    }
}

fn is_valid_ftp_host(host: &str) -> bool {
    let Ok(ip) = host.parse::<std::net::IpAddr>() else {
        return false;
    };
    match ip {
        std::net::IpAddr::V4(v4) => {
            let [a, b, ..] = v4.octets();
            let is_cgnat = a == 100 && (b & 0xC0) == 64;
            !is_cgnat && (v4.is_private() || v4.is_link_local())
        }
        std::net::IpAddr::V6(v6) => {
            let seg = v6.segments();
            let is_tailnet = seg[0] == 0xfd7a && seg[1] == 0x115c && seg[2] == 0xa1e0;
            !is_tailnet && !v6.is_loopback() && (v6.is_unicast_link_local() || v6.is_unique_local())
        }
    }
}

fn is_valid_ftp_cred(s: &str, max_len: usize) -> bool {
    !s.is_empty()
        && s.len() <= max_len
        && !s.chars().any(|c| {
            c.is_control()
                || c.is_whitespace()
                || matches!(c, '@' | ':' | '/' | '\\' | '?' | '#' | '%' | '[' | ']')
        })
}

fn is_valid_ftp_url(url: &str, require_tls: bool, hosts: &[String], port: u16) -> bool {
    if url.len() > 512
        || url.chars().any(|c| c.is_control() || c.is_whitespace() || matches!(c, '?' | '#' | '\\'))
    {
        return false;
    }
    let expected_scheme = if require_tls { "ftpes://" } else { "ftp://" };
    let Some(rest) = url.strip_prefix(expected_scheme) else {
        return false;
    };
    let authority = rest.split('/').next().unwrap_or("");
    let host_port = match authority.split_once('@') {
        Some((userinfo, hp)) => {
            if hp.contains('@') || userinfo.is_empty() {
                return false;
            }
            if let Some((u, p)) = userinfo.split_once(':') {
                if p.contains(':') || !is_valid_ftp_cred(u, 64) || !is_valid_ftp_cred(p, 128) {
                    return false;
                }
            } else if !is_valid_ftp_cred(userinfo, 64) {
                return false;
            }
            hp
        }
        None => authority,
    };
    let (host, port_str) = if let Some(after_open) = host_port.strip_prefix('[') {
        let Some((h, p)) = after_open.split_once("]:") else {
            return false;
        };
        (h, p)
    } else {
        let Some((h, p)) = host_port.rsplit_once(':') else {
            return false;
        };
        (h, p)
    };
    port_str.parse::<u16>().ok() == Some(port) && hosts.iter().any(|h| h == host)
}

impl StorageFtpInfo {
    pub fn is_valid(&self) -> bool {
        let valid_fp = self.cert_fingerprint.is_empty()
            || (self.cert_fingerprint.len() == 64
                && self.cert_fingerprint.bytes().all(|b| b.is_ascii_hexdigit()));
        let valid_passive = (self.passive_start == 0 && self.passive_end == 0)
            || (self.passive_start >= 1024 && self.passive_start <= self.passive_end);
        self.port > 0
            && !self.hosts.is_empty()
            && self.hosts.len() <= 16
            && self.hosts.iter().all(|h| is_valid_ftp_host(h))
            && is_valid_ftp_cred(&self.username, 64)
            && is_valid_ftp_cred(&self.password, 128)
            && self.urls.len() <= 16
            && self.urls.iter().all(|u| is_valid_ftp_url(u, self.require_tls, &self.hosts, self.port))
            && valid_fp
            && valid_passive
            && self.folders.len() <= 64
            && self.folders.iter().all(|f| f.len() <= 255 && !f.chars().any(char::is_control))
    }
}

// ---- Problem reports (docs/protocol/diag.md) ----

pub mod diag {
    /// Offered by devices that answer `diag.ask`.
    pub const REPORT: &str = "diag.report";
    /// Most log text in one `diag.log`.
    pub const MAX_LOG_BYTES: usize = 24 * 1024;
    /// Most log lines in one `diag.log`.
    pub const MAX_LOG_LINES: usize = 400;
    /// Most checks, facts or hardware lines in a part.
    pub const MAX_ITEMS: usize = 32;
    /// Most days of feature health in a part.
    pub const MAX_DAYS: usize = 14;
    /// Most crashes in a part.
    pub const MAX_CRASHES: usize = 5;
    /// Longest single text value in a part.
    pub const MAX_TEXT: usize = 200;
    /// Offered by devices that answer link test streams (`sink` and
    /// `source`, docs/protocol/diag.md §4).
    pub const LINK_TEST: &str = "diag.link";
    /// Stream service of the link test.
    pub const SERVICE: &str = "diag";
    /// The opener sends, the receiver reads and drops what arrives, then
    /// says how much did (`diag.link.done`).
    pub const OP_SINK: &str = "sink";
    /// The receiver sends, the opener reads and drops it.
    pub const OP_SOURCE: &str = "source";
    pub const VERSION: u32 = 1;
    /// Longest a link test stream sends for.
    pub const LINK_TEST_MAX_MS: u32 = 5_000;
    /// Most bytes a link test stream carries, so a fast link is only
    /// filled for a moment.
    pub const LINK_TEST_MAX_BYTES: u64 = 128 * 1024 * 1024;
    /// Stream reset code: a side stopped reading a link test stream (its time
    /// was up, or the sender went past the byte cap).
    pub const LINK_TEST_STOPPED: u32 = 15;
}

/// Body of `diag.link.ask`, the first frame after a link test stream's
/// header: how long the sending side sends for, in milliseconds (at most
/// [`diag::LINK_TEST_MAX_MS`]). The receiver answers `ok` before any data
/// flows, or an error (`BUSY` while a test with that device runs).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkTestAsk {
    pub ms: u32,
}

impl LinkTestAsk {
    pub fn is_valid(&self) -> bool {
        self.ms > 0 && self.ms <= diag::LINK_TEST_MAX_MS
    }
}

/// Body of `diag.link.done`, the last frame of a `sink` stream: how many
/// bytes arrived.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkTestDone {
    pub bytes: u64,
}

/// Body of `diag.ask`: a paired device is making a problem report and asks
/// for this device's part. `log` asks for the recent activity log too,
/// which its user has to agree to on this device.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiagAsk {
    #[serde(default)]
    pub log: bool,
    #[serde(default)]
    pub just_now: bool,
    /// Echoed as `diag.log`'s `ask`, so a log nobody asked for is dropped.
    #[serde(default)]
    pub nonce: u64,
}

/// What a device says about itself in a report: versions and hardware,
/// never names.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiagFacts {
    #[serde(default)]
    pub app_version: String,
    #[serde(default)]
    pub channel: String,
    #[serde(default)]
    pub install: String,
    #[serde(default)]
    pub os: String,
    #[serde(default)]
    pub arch: String,
    #[serde(default)]
    pub hardware: Vec<String>,
    /// `[name, value]`, from fixed lists.
    #[serde(default)]
    pub extra: Vec<(String, String)>,
}

/// One day of feature health: feature, then outcome code and count.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiagDay {
    pub day: String,
    pub counts: Vec<(String, Vec<(String, u32)>)>,
}

/// One crash: where in NectarLink's code, what kind, never values.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiagCrash {
    pub sig: String,
    pub kind: String,
    pub location: String,
    pub message: String,
    pub version: String,
    pub at: u64,
    /// `location` with line numbers (0.1.7 phones).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frames: Option<String>,
    /// The root cause's top frames in any code, with line numbers (0.1.7 phones).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cause: Option<String>,
    /// The version code (0.1.7 phones).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub build: Option<u64>,
    /// How the phone's memory looked when it ran out: sizes in MB and
    /// counts, never contents (0.1.7 phones).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory: Option<String>,
}

/// What became of the log a `diag.ask` asked for.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiagLogState {
    /// Not asked for.
    #[default]
    NotAsked,
    /// The user is being asked; `diag.log` follows with the answer.
    Asking,
    /// Asked too recently; not asked again.
    Busy,
    /// A state from a newer device.
    #[serde(other)]
    Unknown,
}

/// Answer to `diag.ask`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiagPart {
    pub facts: DiagFacts,
    /// `[check, outcome]`.
    #[serde(default)]
    pub checks: Vec<(String, String)>,
    #[serde(default)]
    pub health: Vec<DiagDay>,
    #[serde(default)]
    pub crashes: Vec<DiagCrash>,
    #[serde(default)]
    pub log: DiagLogState,
}

impl DiagPart {
    /// Within the limits in [`diag`], whatever the sender put in.
    pub fn sanitized(mut self) -> DiagPart {
        let cut = |s: &mut String| {
            if let Some((at, _)) = s.char_indices().nth(diag::MAX_TEXT) {
                s.truncate(at);
            }
        };
        let f = &mut self.facts;
        for s in [&mut f.app_version, &mut f.channel, &mut f.install, &mut f.os, &mut f.arch] {
            cut(s);
        }
        f.hardware.truncate(diag::MAX_ITEMS);
        f.hardware.iter_mut().for_each(cut);
        f.extra.truncate(diag::MAX_ITEMS);
        self.checks.truncate(diag::MAX_ITEMS);
        for (name, value) in f.extra.iter_mut().chain(self.checks.iter_mut()) {
            cut(name);
            cut(value);
        }
        self.health.truncate(diag::MAX_DAYS);
        for day in &mut self.health {
            cut(&mut day.day);
            day.counts.truncate(diag::MAX_ITEMS);
            for (feature, codes) in &mut day.counts {
                cut(feature);
                codes.truncate(diag::MAX_ITEMS);
                codes.iter_mut().for_each(|(code, _)| cut(code));
            }
        }
        self.crashes.truncate(diag::MAX_CRASHES);
        for c in &mut self.crashes {
            for s in [&mut c.sig, &mut c.kind, &mut c.location, &mut c.message, &mut c.version] {
                cut(s);
            }
            for s in [&mut c.frames, &mut c.cause, &mut c.memory].into_iter().flatten() {
                cut(s);
            }
        }
        self
    }
}

/// Body of `diag.log`: the answer to a `diag.ask` that asked for the log,
/// once this device's user has answered. `ask` is that request's `nonce`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiagLog {
    pub ask: u64,
    /// The user said no (or didn't answer in time).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub declined: bool,
    #[serde(default)]
    pub lines: Vec<String>,
}

impl DiagLog {
    /// At most [`diag::MAX_LOG_LINES`] lines and [`diag::MAX_LOG_BYTES`],
    /// newest kept, one line each.
    pub fn sanitized(mut self) -> DiagLog {
        let skip = self.lines.len().saturating_sub(diag::MAX_LOG_LINES);
        self.lines.drain(..skip);
        let mut total = 0;
        let mut keep = Vec::new();
        for line in self.lines.into_iter().rev() {
            let line = line.replace(['\r', '\n'], " ");
            total += line.len() + 1;
            if total > diag::MAX_LOG_BYTES {
                break;
            }
            keep.push(line);
        }
        keep.reverse();
        self.lines = keep;
        self
    }
}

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

// ---- A phone's wallpaper on a PC's Home (docs/protocol/wallpaper.md) ----

pub mod wallpaper {
    /// Offered by a phone that answers `wallpaper.watch` (0.1.7 and later),
    /// whether or not it can read its wallpaper right now: `wallpaper.image`
    /// says why when it can't.
    pub const SEND: &str = "wallpaper.send";
    /// Most bytes in one picture: a PC drops a bigger one.
    pub const MAX_BYTES: usize = 80 * 1024;
    /// Longest side of a picture a phone sends, in pixels: it fits in 360 by
    /// 780 at the phone screen's shape, about twice what a PC's Home draws.
    pub const MAX_SIDE: u32 = 780;

    // Why a phone sends no picture (`Wallpaper::why`).
    /// A live wallpaper: the PC keeps its own look.
    pub const LIVE: &str = "live";
    /// The phone needs a permission its user can give: All files access on
    /// Android 13 and later, the photos permission before.
    pub const ACCESS: &str = "access";
    /// This build of the phone's app can't read it (the Google Play build on
    /// Android 13 and later, which doesn't ask for All files access).
    pub const STORE: &str = "store";
    /// The phone's user turned Photos off for this PC.
    pub const OFF: &str = "off";
    /// It couldn't be read for another reason.
    pub const NONE: &str = "none";
    /// Every reason, for checking what arrives.
    pub const WHYS: [&str; 5] = [LIVE, ACCESS, STORE, OFF, NONE];

    /// Whether `jpeg` is a picture a PC may keep: a JPEG within [`MAX_BYTES`]
    /// and [`MAX_SIDE`] pixels per side. Whoever shows it still decodes it
    /// with care.
    pub fn is_valid_jpeg(jpeg: &[u8]) -> bool {
        super::valid_jpeg_within(jpeg, MAX_BYTES, MAX_SIDE)
    }
}

/// Body of `wallpaper.watch` (PC to phone): `on` asks for the wallpaper now
/// and after every change, for as long as the session lasts; off stops it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WallpaperWatch {
    #[serde(default)]
    pub on: bool,
}

/// Body of `wallpaper.image` (phone to PC): the home-screen wallpaper as a
/// small JPEG, or no picture and why (`wallpaper::LIVE` and the rest).
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Wallpaper {
    #[serde(default, skip_serializing_if = "Option::is_none", with = "serde_bytes")]
    pub jpeg: Option<Vec<u8>>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub why: String,
}

/// Never prints the picture.
impl std::fmt::Debug for Wallpaper {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Wallpaper")
            .field("bytes", &self.jpeg.as_ref().map(Vec::len))
            .field("why", &self.why)
            .finish()
    }
}

impl Wallpaper {
    /// A picture to send.
    pub fn picture(jpeg: Vec<u8>) -> Self {
        Wallpaper { jpeg: Some(jpeg), why: String::new() }
    }

    /// No picture, because of `why` (one of [`wallpaper::WHYS`]).
    pub fn without(why: &str) -> Self {
        Wallpaper { jpeg: None, why: why.to_owned() }
    }

    /// What a PC keeps of it: a picture that is a JPEG within the limit, or
    /// no picture and a known reason (`none` for one this version doesn't
    /// know, or a picture it can't take).
    pub fn sanitized(self) -> Self {
        match self.jpeg {
            Some(jpeg) if wallpaper::is_valid_jpeg(&jpeg) => Wallpaper::picture(jpeg),
            Some(_) => Wallpaper::without(wallpaper::NONE),
            None if wallpaper::WHYS.contains(&self.why.as_str()) => Wallpaper::without(&self.why),
            None => Wallpaper::without(wallpaper::NONE),
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn backup_rows_and_pages_are_bounded() {
        use super::*;
        let cols = |pairs: &[(&str, &str)]| -> BackupColumns {
            pairs.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect()
        };
        let row = BackupRow {
            id: 7,
            cols: cols(&[("address", "+15550100"), ("body", "hi"), ("date", "1700000000000")]),
            addrs: vec![cols(&[("address", "+15550100"), ("type", "137")])],
            parts: vec![BackupPartRow { id: 3, cols: cols(&[("ct", "image/jpeg")]) }],
        };
        assert!(row.is_valid());
        let env = crate::Envelope::new(types::BACKUP_LIST, &BackupList { rows: vec![row.clone()] }).unwrap();
        let back = crate::Envelope::from_cbor(&env.to_cbor()).unwrap();
        assert_eq!(back.expect_body::<BackupList>(types::BACKUP_LIST).unwrap().rows, vec![row.clone()]);
        // Texts don't carry addresses or parts on the wire.
        let text = BackupRow { addrs: Vec::new(), parts: Vec::new(), ..row.clone() };
        let wire =
            crate::Envelope::new(types::BACKUP_LIST, &BackupList { rows: vec![text] }).unwrap().to_cbor();
        assert!(!wire.windows(5).any(|w| w == b"addrs") && !wire.windows(5).any(|w| w == b"parts"));

        assert!(!BackupRow { id: 0, ..row.clone() }.is_valid());
        assert!(!BackupRow { cols: cols(&[("", "x")]), ..row.clone() }.is_valid());
        assert!(!BackupRow { cols: cols(&[("a\nb", "x")]), ..row.clone() }.is_valid());
        let long = "x".repeat(backup::MAX_VALUE_BYTES + 1);
        assert!(!BackupRow { cols: cols(&[("body", &long)]), ..row.clone() }.is_valid());
        let many: BackupColumns =
            (0..=backup::MAX_COLUMNS).map(|i| (format!("c{i}"), String::new())).collect();
        assert!(!BackupRow { cols: many, ..row.clone() }.is_valid());
        assert!(
            !BackupRow { parts: vec![BackupPartRow { id: -1, cols: BackupColumns::new() }], ..row }
                .is_valid()
        );

        assert!(BackupListGet { set: BackupSet::Calls, after: 0, limit: 500 }.is_valid());
        assert!(!BackupListGet { set: BackupSet::Calls, after: 0, limit: 501 }.is_valid());
        assert!(!BackupListGet { set: BackupSet::Sms, after: 0, limit: 0 }.is_valid());
        assert!(!BackupListGet { set: BackupSet::Mms, after: -1, limit: 10 }.is_valid());
        assert!(BackupPartGet { id: 1, offset: 0 }.is_valid());
        assert!(!BackupPartGet { id: 0, offset: 0 }.is_valid());
        assert!(BackupPartData { size: 10, data: vec![0; 10] }.is_valid());
        assert!(!BackupPartData { size: 10, data: vec![0; backup::MAX_CHUNK + 1] }.is_valid());
        assert!(!BackupPartData { size: backup::MAX_PART_BYTES + 1, data: Vec::new() }.is_valid());

        // The set travels as a short word, and an older body without `after` starts at the beginning.
        let get = crate::Envelope::new(
            types::BACKUP_LIST,
            &BackupListGet { set: BackupSet::Mms, after: 0, limit: 5 },
        );
        let wire = get.unwrap().to_cbor();
        assert!(wire.windows(3).any(|w| w == b"mms"));
        #[derive(Serialize)]
        struct Bare {
            set: BackupSet,
            limit: u32,
        }
        let bare = crate::Envelope::new(types::BACKUP_LIST, &Bare { set: BackupSet::Sms, limit: 3 }).unwrap();
        let read: BackupListGet = bare.body().unwrap();
        assert_eq!(read, BackupListGet { set: BackupSet::Sms, after: 0, limit: 3 });
    }

    #[test]
    fn a_permission_ask_names_power_a_permission_or_a_switch() {
        for ok in [
            "power",
            "permission:contacts",
            "permission:notification_access",
            "allow:storage",
            "allow:clipboard_receive",
        ] {
            assert!(PermAsk { what: ok.into() }.is_valid(), "{ok:?}");
        }
        for bad in [
            "",
            "Power",
            "permission:",
            "allow:",
            "allow:Storage",
            "allow:a b",
            "open:x",
            "allow:../x",
            &format!("allow:{}", "x".repeat(64)),
        ] {
            assert!(!PermAsk { what: bad.into() }.is_valid(), "{bad:?}");
        }
    }

    #[test]
    fn a_hello_update_without_allows_still_reads_and_old_readers_skip_it() {
        // From a 0.1.6 app: no `allows`.
        let old = HelloUpdate { power: Some(PowerLevel::Assist), ..Default::default() };
        let env = Envelope::new(types::HELLO_UPDATE, &old).unwrap();
        let back: HelloUpdate = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back.allows, None);
        // From a 0.1.7 app to a reader that only knows the old fields.
        #[derive(serde::Deserialize)]
        struct OldUpdate {
            #[serde(default)]
            power: Option<PowerLevel>,
        }
        let new = HelloUpdate { allows: Some(vec!["storage".into()]), ..Default::default() };
        let env = Envelope::new(types::HELLO_UPDATE, &new).unwrap();
        let read: OldUpdate = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(read.power, None);
        let back: HelloUpdate = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back.allows.as_deref(), Some(&["storage".to_owned()][..]));
    }

    #[test]
    fn chat_notes_have_a_plain_id_and_some_text() {
        assert!(ChatMessage { id: "3f9a-01".into(), text: "on my way".into() }.is_valid());
        for id in ["", "../x", "a b", "émoji", &"x".repeat(65)] {
            assert!(!ChatMessage { id: id.into(), text: "hi".into() }.is_valid(), "{id:?}");
        }
        assert!(!ChatMessage { id: "a".into(), text: "   ".into() }.is_valid());
        assert!(!ChatEdit { id: "a".into(), text: "x".repeat(chat::TEXT_CHARS + 1) }.is_valid());
        assert!(ChatEdit { id: "a".into(), text: "é".repeat(chat::TEXT_CHARS) }.is_valid());
        assert!(ChatDelete { id: "a".into() }.is_valid() && !ChatDelete { id: String::new() }.is_valid());
    }

    #[test]
    fn proximity_messages_round_trip_and_older_bodies_still_read() {
        let state = ProximityState {
            state: proximity::AWAY.into(),
            reason: Some(proximity::REASON_NOT_HEARD.into()),
            level: proximity::LEVEL_ROOM.into(),
            gates: ProximityGates { notify: true, control: false, clipboard: true },
            rssi_dbm: None,
        };
        assert!(state.is_valid());
        assert!(!state.is_near());
        let env = crate::Envelope::new(proximity::STATE, &state).unwrap();
        let back: ProximityState = crate::Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back, state);

        // A body without the optional parts (gates from a phone that knows
        // only some of them) reads with them off.
        #[derive(Serialize)]
        struct Bare<'a> {
            state: &'a str,
            level: &'a str,
        }
        let env = crate::Envelope::new(proximity::STATE, &Bare { state: "near", level: "network" }).unwrap();
        let bare: ProximityState = crate::Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert!(bare.is_near());
        assert_eq!(bare.gates, ProximityGates::default());
        assert_eq!(bare.reason, None);

        // A newer phone's state is kept but never counts as near.
        let newer = ProximityState { state: "nearish".into(), ..bare.clone() };
        assert!(newer.is_valid());
        assert!(!newer.is_near());

        for bad in [
            ProximityState { state: String::new(), ..bare.clone() },
            ProximityState { state: "NEAR".into(), ..bare.clone() },
            ProximityState { level: "x".repeat(25), ..bare.clone() },
            ProximityState { reason: Some("bt off".into()), ..bare.clone() },
            ProximityState { rssi_dbm: Some(-200), ..bare.clone() },
        ] {
            assert!(!bad.is_valid(), "{bad:?}");
        }

        let watch = ProximityWatch { walk_away: true, calibrate: false };
        let env = crate::Envelope::new(proximity::WATCH, &watch).unwrap();
        assert_eq!(
            crate::Envelope::from_cbor(&env.to_cbor()).unwrap().body::<ProximityWatch>().unwrap(),
            watch
        );
        let beacon = PcBeaconState { state: proximity::BEACON_BT_OFF.into() };
        assert!(beacon.is_valid());
        assert!(!PcBeaconState { state: "Bluetooth off".into() }.is_valid());
        assert_eq!(
            proximity::PHONE_AWAY.parse::<ErrorCode>().unwrap(),
            ErrorCode::Other(proximity::PHONE_AWAY.into())
        );
        assert!(MirrorNotice { session: 0, code: proximity::NOTICE_PHONE_AWAY.into() }.is_valid());
    }

    #[test]
    fn a_hidden_app_list_keeps_names_a_notification_can_have() {
        let hide = NotifyHide {
            apps: vec![
                "com.whatsapp".into(),
                "com.whatsapp".into(),
                String::new(),
                "bad
name"
                    .into(),
                "x".repeat(257),
                "org.telegram.messenger".into(),
            ],
        };
        assert_eq!(
            hide.sanitized().into_iter().collect::<Vec<_>>(),
            ["com.whatsapp", "org.telegram.messenger"]
        );
        let many = NotifyHide { apps: (0..2000).map(|i| format!("app.{i}")).collect() };
        assert_eq!(many.sanitized().len(), notify_limits::HIDDEN_APPS);
    }

    #[test]
    fn marking_read_names_a_conversation_by_its_number_alone() {
        let mark = |thread: &str| SmsMarkRead { thread: thread.into() };
        assert!(mark("128").is_valid());
        assert!(mark("123456789012345678").is_valid());
        for bad in ["", "12a", "-1", "1 OR 1=1", "1;reboot", "1234567890123456789", "١٢٣"] {
            assert!(!mark(bad).is_valid(), "{bad:?}");
        }
    }

    #[test]
    fn marking_unread_and_deleting_name_numbers_alone() {
        let unread = |thread: &str, message: Option<&str>| SmsMarkUnread {
            thread: thread.into(),
            message: message.map(Into::into),
        };
        assert!(unread("128", None).is_valid());
        assert!(unread("128", Some("sms:77")).is_valid());
        assert!(unread("128", Some("mms:77")).is_valid());
        for bad in [
            "",
            "77",
            "7 OR 1=1",
            "mms:",
            "mms:x",
            "sms:7 OR 1=1",
            "-1",
            "sms:7;reboot",
            "mms:1234567890123456789",
            "mms:mms:7",
        ] {
            assert!(!unread("128", Some(bad)).is_valid(), "{bad:?}");
        }
        assert!(!unread("1 OR 1=1", None).is_valid());

        let delete = |thread: &str, messages: &[&str]| SmsDelete {
            thread: thread.into(),
            messages: messages.iter().map(|m| m.to_string()).collect(),
            before: None,
        };
        assert!(delete("128", &["sms:1", "mms:2"]).is_valid());
        assert!(!delete("1;2", &["sms:1"]).is_valid());
        assert!(!delete("128", &["sms:1", "mms:2) OR (1=1"]).is_valid());
        assert!(!delete("128", &["1"]).is_valid());
        let many: Vec<String> = (1..=sms::MAX_DELETE + 1).map(|n| format!("sms:{n}")).collect();
        assert!(!SmsDelete { thread: "128".into(), messages: many.clone(), before: None }.is_valid());
        assert!(
            SmsDelete { thread: "128".into(), messages: many[..sms::MAX_DELETE].to_vec(), before: None }
                .is_valid()
        );
        // A whole conversation needs its bound: there is no unbounded delete.
        let bounded = |before| SmsDelete { thread: "128".into(), messages: vec![], before };
        assert!(bounded(Some(1_700_000_000_000)).is_valid());
        assert!(!bounded(None).is_valid());
        assert!(!bounded(Some(0)).is_valid());
        assert!(!bounded(Some(-5)).is_valid());
        assert!(
            !SmsDelete { thread: "1;2".into(), messages: vec![], before: Some(1_700_000_000_000) }.is_valid()
        );
        // Named messages are exact: a bound with them is a mistake.
        assert!(
            !SmsDelete {
                thread: "128".into(),
                messages: vec!["sms:1".into()],
                before: Some(1_700_000_000_000)
            }
            .is_valid()
        );
    }

    #[test]
    fn marking_unread_and_deleting_round_trip_on_the_wire() {
        use crate::Envelope;
        let unread = SmsMarkUnread { thread: "3".into(), message: None };
        let env = Envelope::new(types::SMS_MARK_UNREAD, &unread).unwrap().with_id(1);
        let back = Envelope::from_cbor(&env.to_cbor()).unwrap();
        assert_eq!(back.expect_body::<SmsMarkUnread>(types::SMS_MARK_UNREAD).unwrap(), unread);
        // Without `messages`, a whole conversation with its bound; the empty list isn't on the wire.
        let bounded = SmsDelete { thread: "3".into(), messages: vec![], before: Some(1_700_000_000_000) };
        let env = Envelope::new(types::SMS_DELETE, &bounded).unwrap();
        let Some(ciborium::Value::Map(fields)) = env.body_value().unwrap() else { panic!("not a map") };
        assert_eq!(fields.len(), 2);
        let back = Envelope::from_cbor(&env.to_cbor()).unwrap();
        assert_eq!(back.expect_body::<SmsDelete>(types::SMS_DELETE).unwrap(), bounded);
        let some =
            SmsDelete { thread: "3".into(), messages: vec!["sms:1".into(), "mms:2".into()], before: None };
        let env = Envelope::new(types::SMS_DELETE, &some).unwrap();
        let back = Envelope::from_cbor(&env.to_cbor()).unwrap();
        assert_eq!(back.expect_body::<SmsDelete>(types::SMS_DELETE).unwrap(), some);
    }

    #[test]
    fn linux_unlock_enrollment_requires_a_non_root_account() {
        let request = LinuxUnlockEnroll {
            pc: DeviceId([1; 32]),
            phone: DeviceId([2; 32]),
            uid: 0,
            user_name: "root".into(),
        };
        assert!(!request.is_valid());
        assert!(LinuxUnlockEnroll { uid: 1000, user_name: "bee".into(), ..request }.is_valid());
    }

    #[test]
    fn linux_unlock_signs_the_fixed_v1_transcript() {
        let challenge = LinuxUnlockChallenge {
            pc: DeviceId([0x11; 32]),
            phone: DeviceId([0xe2; 32]),
            uid: 0x0102_0304,
            nonce: [0xa3; 32],
        };
        let expected = b"nectarlink/linux-unlock/v1\0\
            \x11\x11\x11\x11\x11\x11\x11\x11\x11\x11\x11\x11\x11\x11\x11\x11\
            \x11\x11\x11\x11\x11\x11\x11\x11\x11\x11\x11\x11\x11\x11\x11\x11\
            \xe2\xe2\xe2\xe2\xe2\xe2\xe2\xe2\xe2\xe2\xe2\xe2\xe2\xe2\xe2\xe2\
            \xe2\xe2\xe2\xe2\xe2\xe2\xe2\xe2\xe2\xe2\xe2\xe2\xe2\xe2\xe2\xe2\
            \x01\x02\x03\x04\
            \xa3\xa3\xa3\xa3\xa3\xa3\xa3\xa3\xa3\xa3\xa3\xa3\xa3\xa3\xa3\xa3\
            \xa3\xa3\xa3\xa3\xa3\xa3\xa3\xa3\xa3\xa3\xa3\xa3\xa3\xa3\xa3\xa3";
        assert_eq!(challenge.signing_bytes(), expected.as_slice());
        let decoded: LinuxUnlockChallenge =
            crate::Envelope::new(types::LINUX_UNLOCK_SIGN, &challenge).unwrap().body().unwrap();
        assert_eq!(decoded, challenge);
    }

    #[test]
    fn linux_unlock_rejects_a_challenge_with_a_short_nonce() {
        #[derive(Serialize)]
        struct ShortNonce {
            pc: DeviceId,
            phone: DeviceId,
            uid: u32,
            #[serde(with = "serde_bytes")]
            nonce: [u8; 31],
        }
        let short = ShortNonce { pc: DeviceId([1; 32]), phone: DeviceId([2; 32]), uid: 1000, nonce: [3; 31] };
        let envelope = crate::Envelope::new(types::LINUX_UNLOCK_SIGN, &short).unwrap();

        assert!(envelope.body::<LinuxUnlockChallenge>().is_err());
    }

    #[test]
    fn update_hints_take_known_channels_and_plain_versions_only() {
        let hint = |channel: &str, version: &str| {
            UpdateHint { channel: channel.into(), version: version.into() }.sanitized()
        };
        assert!(hint("nightly", "0.1.5-nightly.7").is_some());
        assert!(hint("stable", "0.1.5").is_some());
        assert!(hint("beta", "0.1.5").is_none());
        assert!(hint("stable", "").is_none());
        assert!(hint("stable", "0.1.5; rm -rf /").is_none());
        assert!(hint("stable", &"9".repeat(65)).is_none());
    }

    #[test]
    fn the_phones_sound_volume_is_a_percentage() {
        assert!(MirrorVolume { level: 0 }.is_valid());
        assert!(MirrorVolume { level: 100 }.is_valid());
        assert!(!MirrorVolume { level: 101 }.is_valid());
        let env = crate::Envelope::new(types::MIRROR_VOLUME, &MirrorVolume { level: 40 }).unwrap();
        assert_eq!(env.body::<MirrorVolume>().unwrap(), MirrorVolume { level: 40 });
    }

    #[test]
    fn content_bearing_bodies_hide_text_and_keys_in_debug() {
        let note = ChatMessage { id: "n1".into(), text: "meet at noon".into() };
        assert!(!format!("{note:?}").contains("noon"));
        let edit = ChatEdit { id: "n1".into(), text: "meet at one".into() };
        assert!(!format!("{edit:?}").contains("meet"));
        let key = NotifyKey { key: "0|com.example.chat|7|alice|1000".into() };
        assert!(!format!("{key:?}").contains("alice"));
        let window =
            MirrorWindow { id: "1a2b".into(), title: "Bank statement.pdf".into(), preview: vec![9; 4] };
        assert!(!format!("{window:?}").contains("Bank"));
        let meta = CameraCaptureResultMeta {
            request_id: "r1".into(),
            mode: CameraCaptureMode::Photo,
            file_name: "Passport scan.jpg".into(),
            mime: "image/jpeg".into(),
            size: 10,
            width: 1,
            height: 1,
        };
        assert!(!format!("{meta:?}").contains("Passport"));
        let start = MirrorStart {
            max_size: 0,
            fps: 0,
            bitrate: 0,
            audio: false,
            session: 2,
            app: Some("com.example.chat".into()),
            stay_awake: false,
            screen_off: false,
            watch: None,
            sound_only: false,
            display: None,
            app_user: None,
            window: None,
            no_prompt: false,
            notification_key: Some("0|com.example.chat|7|alice|1000".into()),
            camera: false,
        };
        let printed = format!("{start:?}");
        assert!(!printed.contains("alice"));
        assert!(printed.contains("notification_key: true"));
    }

    #[test]
    fn sound_only_is_the_phones_sound_and_nothing_else() {
        let sound = MirrorStart {
            max_size: 0,
            fps: 0,
            bitrate: 0,
            audio: true,
            session: mirror::SCREEN,
            app: None,
            stay_awake: false,
            screen_off: false,
            watch: None,
            sound_only: true,
            display: None,
            app_user: None,
            window: None,
            no_prompt: false,
            notification_key: None,
            camera: false,
        };
        assert!(sound.is_valid());
        assert!(!MirrorStart { audio: false, ..sound.clone() }.is_valid(), "the sound is the point");
        assert!(!MirrorStart { session: 2, app: Some("com.example.app".into()), ..sound.clone() }.is_valid());
        assert!(!MirrorStart { app_user: Some(999), ..sound.clone() }.is_valid());
        assert!(
            !MirrorStart { notification_key: Some("0|com.example.app|1|null|1000".into()), ..sound.clone() }
                .is_valid()
        );
        assert!(!MirrorStart { watch: Some("Chrome".into()), ..sound.clone() }.is_valid());
        assert!(!MirrorStart { screen_off: true, ..sound.clone() }.is_valid(), "nothing about the screen");
        // It survives the trip, and a request without it is the screen, as before.
        let env = crate::Envelope::new(types::MIRROR_START, &sound).unwrap();
        assert!(env.body::<MirrorStart>().unwrap().sound_only);
        let screen =
            crate::Envelope::new(types::MIRROR_START, &MirrorStart { sound_only: false, ..sound }).unwrap();
        assert!(!screen.body::<MirrorStart>().unwrap().sound_only);
    }

    #[test]
    fn no_prompt_round_trips_and_older_peers_read_it() {
        // What a 0.1.6 phone or PC reads and writes: the sound-only request
        // without `no_prompt` (#1061).
        #[derive(Debug, PartialEq, Serialize, Deserialize)]
        struct Older {
            max_size: u32,
            fps: u32,
            bitrate: u32,
            #[serde(default)]
            audio: bool,
            #[serde(default)]
            session: u32,
            #[serde(default, skip_serializing_if = "std::ops::Not::not")]
            sound_only: bool,
        }
        let quiet = MirrorStart {
            max_size: 0,
            fps: 0,
            bitrate: 0,
            audio: true,
            session: mirror::SCREEN,
            app: None,
            stay_awake: false,
            screen_off: false,
            watch: None,
            sound_only: true,
            display: None,
            app_user: None,
            window: None,
            no_prompt: true,
            notification_key: None,
            camera: false,
        };
        assert!(quiet.is_valid());
        // A newer phone reads it as sent.
        let env = crate::Envelope::new(types::MIRROR_START, &quiet).unwrap();
        let read: MirrorStart = crate::Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(read, quiet);
        // An older phone reads the same sound-only request, `no_prompt` left aside.
        let old: Older = crate::Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(old, Older { max_size: 0, fps: 0, bitrate: 0, audio: true, session: 0, sound_only: true });
        // A newer phone reads an older PC's request: it may still ask.
        let env = crate::Envelope::new(types::MIRROR_START, &old).unwrap();
        let read: MirrorStart = crate::Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert!(read.sound_only && !read.no_prompt);
        assert_eq!(read, MirrorStart { no_prompt: false, ..quiet.clone() });
        // And a request that may ask leaves it off the wire.
        let asking = MirrorStart { no_prompt: false, ..quiet };
        let env = crate::Envelope::new(types::MIRROR_START, &asking).unwrap();
        assert!(!format!("{:?}", env.body_value().unwrap()).contains("no_prompt"));
    }

    #[test]
    fn audit_73_validation_rules() {
        // A photo request with both `id` and `ids` asks for all of them, once.
        let get =
            PhotoGet { id: "a".into(), ids: vec!["b".into(), "a".into(), "c".into()], ..Default::default() };
        assert_eq!(get.requested_ids(), ["a", "b", "c"]);
        assert_eq!(PhotoGet { ids: vec!["b".into()], ..Default::default() }.requested_ids(), ["b"]);
        assert!(PhotoGet::default().requested_ids().is_empty());

        // Dialled numbers: pauses and waits are fine, control characters aren't.
        assert!(CallDial { number: "+1 555 0100,,23#".into(), sim: None }.is_valid());
        assert!(CallDial { number: "555;1".into(), sim: None }.is_valid());
        assert!(!CallDial { number: "555\n0100".into(), sim: None }.is_valid());

        // `plugged` keeps only the documented values.
        let battery = |plugged: &str| Battery {
            level: 50,
            charging: true,
            plugged: Some(plugged.into()),
            full_in: None,
            cell_bars: None,
            cell_type: None,
            wifi_bars: None,
            unplug_at: None,
            plug_in_at: None,
        };
        assert_eq!(battery("usb").sanitized().plugged.as_deref(), Some("usb"));
        assert_eq!(battery("<b>dock</b>").sanitized().plugged, None);

        // A wake target is a unicast adapter address.
        assert!(parse_mac("aa:bb:cc:dd:ee:ff").is_some());
        assert!(parse_mac("01:00:5e:00:00:01").is_none(), "multicast");
        assert!(parse_mac("ff:ff:ff:ff:ff:ff").is_none(), "broadcast");

        // An offered file's name is a plain file name.
        let file = |name: &str| WatchFile { name: name.into(), size: 1, position: 0 };
        assert!(file("Trip: day 1.mp4").is_valid());
        assert!(!file("..").is_valid());
        assert!(!file("a\u{7}b.mp4").is_valid());
    }

    use super::*;
    use crate::Envelope;

    fn info() -> DeviceInfo {
        DeviceInfo {
            name: "Pixel 9".into(),
            kind: DeviceKind::Phone,
            os: "android".into(),
            os_ver: "16".into(),
            model: Some("Google Pixel 9".into()),
            accent: None,
            screen: None,
            install_id: None,
        }
    }

    #[test]
    fn elevated_usb_only_runs_the_apps_own_helper_and_grants() {
        let apk = "/data/app/~~kG3x_Q==/app.nectarlink-Ab1-cD2==/base.apk";
        let start = ElevatedUsbStart {
            apk: apk.into(),
            token: "0123456789abcdef0123456789abcdef0123456789abcdef".into(),
            grants: vec![
                "pm grant app.nectarlink android.permission.WRITE_SECURE_SETTINGS".into(),
                "appops set app.nectarlink RECEIVE_SENSITIVE_NOTIFICATIONS allow".into(),
                "cmd notification allow_dnd app.nectarlink".into(),
                "cmd notification allow_listener app.nectarlink/app.nectarlink.android.notifications.NotificationListener"
                    .into(),
            ],
        };
        assert!(start.is_valid());

        // Before Android 11 the package's folder sits right under /data/app.
        assert!(
            ElevatedUsbStart { apk: "/data/app/app.nectarlink-1/base.apk".into(), ..start.clone() }
                .is_valid()
        );
        for apk in [
            "/data/app/other.app-1/base.apk",
            "/sdcard/app.nectarlink/base.apk",
            // Other apps whose package merely contains NectarLink's.
            "/data/app/~~kG3x_Q==/com.x.app.nectarlink.y-Ab1==/base.apk",
            "/data/app/~~kG3x_Q==/app.nectarlink.evil-Ab1==/base.apk",
            "/data/app/~~kG3x_Q==/app.nectarlinkx-Ab1==/base.apk",
            "/data/app/app.nectarlink.evil-1/base.apk",
            "/data/app/~~kG3x_Q==/other-1/app.nectarlink-1/base.apk",
            "/data/app/~~kG3x_Q==/app.nectarlink/base.apk",
            "/data/app/~~kG3x_Q==/app.nectarlink-/base.apk",
            "/data/app/~~/app.nectarlink-1/base.apk",
            "/data/app/x/app.nectarlink-1/base.apk",
            "/data/app/app.nectarlink-1/../../evil/base.apk",
            "/data/app/app.nectarlink-1/base.apk; reboot",
            "/data/app/app.nectarlink-1/base.apk$(id)",
            // `CLASSPATH` takes a list split on `:`.
            "/data/app/app.nectarlink-x:sdcard/base.apk",
            "/data/app/~~kG3x_Q==/app.nectarlink-1:sdcard/base.apk",
        ] {
            assert!(!ElevatedUsbStart { apk: apk.into(), ..start.clone() }.is_valid(), "{apk}");
        }
        for grant in [
            "pm grant com.other android.permission.WRITE_SECURE_SETTINGS",
            "pm grant app.nectarlink android.permission.X; rm -rf /sdcard",
            "pm grant app.nectarlink android.permission.X && reboot",
            "appops set app.nectarlink.evil SYSTEM_ALERT_WINDOW allow",
            "cmd notification allow_listener com.other/x.Listener",
            "cmd notification allow_dnd com.other",
            "settings put global adb_enabled 1",
            "reboot",
        ] {
            assert!(!ElevatedUsbStart { grants: vec![grant.into()], ..start.clone() }.is_valid(), "{grant}");
        }
        assert!(
            !ElevatedUsbStart { token: "not-hex-token-not-hex-token-not-hex".into(), ..start.clone() }
                .is_valid()
        );
        assert!(!ElevatedUsbStart { grants: vec![start.grants[0].clone(); 9], ..start.clone() }.is_valid());
        // The side-by-side test build grants itself, in debug builds only.
        let dev = ElevatedUsbStart {
            apk: "/data/app/~~kG3x_Q==/app.nectarlink.dev-Ab1-cD2==/base.apk".into(),
            grants: vec![
                "pm grant app.nectarlink.dev android.permission.WRITE_SECURE_SETTINGS".into(),
                "cmd notification allow_listener app.nectarlink.dev/app.nectarlink.android.notifications.NotificationListener".into(),
            ],
            ..start
        };
        assert_eq!(dev.is_valid(), cfg!(debug_assertions));
    }

    #[test]
    fn pointer_moves_stay_within_bounds_at_the_integer_limits() {
        let ok =
            PointerMove { dx: PointerMove::MAX_COUNTS, dy: -PointerMove::MAX_COUNTS, buttons: 7, wheel: 0 };
        assert!(ok.is_valid());
        for (dx, dy) in [(i32::MIN, 0), (0, i32::MIN), (i32::MAX, 0), (PointerMove::MAX_COUNTS + 1, 0)] {
            assert!(!PointerMove { dx, dy, ..ok }.is_valid(), "{dx} {dy}");
        }
    }

    #[test]
    fn device_names_are_cleaned_and_capped() {
        assert_eq!(info().sanitized(), info(), "ordinary info is unchanged");

        let mut dev = info();
        // A right-to-left override would show "Pixel\u{202E}gnp.exe" as "Pixelexe.png".
        dev.name = " Pixel\u{202E}gnp.exe\u{0007}\n ".into();
        dev.os_ver = "1".repeat(100);
        dev.model = Some("\u{2066}\u{2069}".into());
        let clean = dev.sanitized();
        assert_eq!(clean.name, "Pixelgnp.exe");
        assert_eq!(clean.os_ver.chars().count(), MAX_DEVICE_OS_CHARS);
        assert_eq!(clean.model, None);

        let long = DeviceInfo { name: "é".repeat(200), ..info() }.sanitized();
        assert_eq!(long.name.chars().count(), MAX_DEVICE_NAME_CHARS);
    }

    #[test]
    fn what_is_said_once_a_pairing_is_confirmed_is_read_leniently() {
        let id = "0123456789abcdef0123456789abcdef";
        let sent = PairConfirmed { install_id: Some(id.into()) };
        let env = Envelope::from_cbor(&Envelope::new(types::PAIR_DONE, &sent).unwrap().to_cbor()).unwrap();
        assert_eq!(PairConfirmed::from_envelope(&env), sent);
        // 0.1.6 and older send these empty.
        for t in [types::PAIR_DONE, types::PAIR_CONFIRM] {
            let empty = Envelope::from_cbor(&Envelope::empty(t).to_cbor()).unwrap();
            assert_eq!(PairConfirmed::from_envelope(&empty), PairConfirmed::default());
        }
        // A malformed ID, or a body that isn't one, says nothing.
        let bad =
            Envelope::new(types::PAIR_DONE, &PairConfirmed { install_id: Some("NOT-HEX".into()) }).unwrap();
        assert_eq!(PairConfirmed::from_envelope(&bad), PairConfirmed::default());
        let odd = Envelope::new(types::PAIR_DONE, &vec![1u8, 2, 3]).unwrap();
        assert_eq!(PairConfirmed::from_envelope(&odd), PairConfirmed::default());
        // Nothing to say: nothing on the wire but the type, as before.
        let quiet = Envelope::new(types::PAIR_CONFIRM, &PairConfirmed::default()).unwrap();
        let legacy_reader: Empty = Envelope::from_cbor(&quiet.to_cbor()).unwrap().body().unwrap();
        assert_eq!(legacy_reader, Empty {});
    }

    #[test]
    fn screen_shape_and_battery_full_in_round_trip_and_sanitize() {
        let screen = ScreenShape {
            v: 1,
            aspect: 0.45,
            corners: Some(ScreenCorners { tl: 0.088, tr: 0.088, br: 0.088, bl: 0.088 }),
            cutouts: vec![ScreenRect { x: 0.46, y: 0.018, w: 0.08, h: 0.036 }],
            cutout_path: Some("M 0.5 0.018 L 0.54 0.036 L 0.5 0.054 L 0.46 0.036 Z".into()),
        };
        let mut dev = info();
        dev.screen = Some(screen.clone());
        let env = Envelope::new(types::EVENT_DEVICE, &dev).unwrap();
        let back: DeviceInfo = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back.clone().sanitized(), dev);

        // Unknown schema version or out-of-range aspect drops screen cleanly.
        assert!(ScreenShape { v: 2, ..screen.clone() }.sanitized().is_none());
        assert!(ScreenShape { aspect: 0.05, ..screen.clone() }.sanitized().is_none());
        assert!(ScreenShape { aspect: f32::NAN, ..screen.clone() }.sanitized().is_none());

        // Malformed SVG path characters or oversized rect coordinates are sanitized.
        let dirty = ScreenShape {
            v: 1,
            aspect: 0.4495,
            corners: Some(ScreenCorners { tl: 0.9, tr: -0.1, br: 0.08, bl: 0.08 }),
            cutouts: vec![
                ScreenRect { x: -0.1, y: 0.02, w: 0.2, h: 0.04 },
                ScreenRect { x: 0.5, y: 0.5, w: 0.0, h: 0.1 },
            ],
            cutout_path: Some("<script>alert(1)</script>".into()),
        }
        .sanitized()
        .unwrap();
        assert_eq!(dirty.corners, Some(ScreenCorners { tl: 0.5, tr: 0.0, br: 0.08, bl: 0.08 }));
        assert_eq!(dirty.cutouts, vec![ScreenRect { x: 0.0, y: 0.02, w: 0.2, h: 0.04 }]);
        assert!(dirty.cutout_path.is_none());

        // Battery with full_in round-trips and sanitizes when not charging or out of range.
        let b = Battery {
            level: 68,
            charging: true,
            plugged: Some("usb".into()),
            full_in: Some(34),
            cell_bars: None,
            cell_type: None,
            wifi_bars: None,
            unplug_at: None,
            plug_in_at: None,
        };
        let env = Envelope::new(types::EVENT_BATTERY, &b).unwrap();
        let back: Battery = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back.sanitized(), b);
        assert_eq!(
            Battery {
                level: 105,
                charging: false,
                plugged: None,
                full_in: Some(25),
                cell_bars: None,
                cell_type: None,
                wifi_bars: None,
                unplug_at: None,
                plug_in_at: None,
            }
            .sanitized(),
            Battery {
                level: 100,
                charging: false,
                plugged: None,
                full_in: None,
                cell_bars: None,
                cell_type: None,
                wifi_bars: None,
                unplug_at: None,
                plug_in_at: None,
            }
        );
    }

    #[test]
    fn battery_limits_round_trip_stay_off_the_wire_when_unset_and_are_sanitized() {
        let phone = |unplug_at, plug_in_at| Battery {
            level: 80,
            charging: true,
            plugged: Some("ac".into()),
            full_in: None,
            cell_bars: None,
            cell_type: None,
            wifi_bars: None,
            unplug_at,
            plug_in_at,
        };
        // A phone with limits on sends them, and they come back as sent.
        let with = phone(Some(80), Some(20));
        let env = Envelope::new(types::EVENT_BATTERY, &with).unwrap();
        let back: Battery = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back.sanitized(), with);

        // Without them nothing new goes on the wire, so older PCs see what they always did.
        let without = phone(None, None);
        let env = Envelope::new(types::EVENT_BATTERY, &without).unwrap();
        let wire = format!("{:?}", env.body_value().unwrap());
        assert!(!wire.contains("unplug_at") && !wire.contains("plug_in_at"), "{wire}");

        // An older PC reading a newer phone's report just skips the limits.
        #[derive(Debug, Deserialize, PartialEq)]
        struct OlderPc {
            level: u8,
            charging: bool,
        }
        let env = Envelope::new(types::EVENT_BATTERY, &with).unwrap();
        let old: OlderPc = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(old, OlderPc { level: 80, charging: true });

        // Limits outside what a phone offers aren't limits.
        for (unplug_at, plug_in_at, want) in [
            (Some(50), Some(5), (Some(50), Some(5))),
            (Some(100), Some(50), (Some(100), Some(50))),
            (Some(49), Some(4), (None, None)),
            (Some(101), Some(51), (None, None)),
            (Some(0), Some(0), (None, None)),
        ] {
            let s = phone(unplug_at, plug_in_at).sanitized();
            assert_eq!((s.unplug_at, s.plug_in_at), want, "{unplug_at:?} {plug_in_at:?}");
        }
    }

    #[test]
    fn battery_signal_strength_round_trips_sanitizes_and_is_backwards_compatible() {
        let valid = Battery {
            level: 85,
            charging: false,
            plugged: None,
            full_in: None,
            cell_bars: Some(4),
            cell_type: Some("5G".into()),
            wifi_bars: Some(3),
            unplug_at: None,
            plug_in_at: None,
        };
        let env = Envelope::new(types::EVENT_BATTERY, &valid).unwrap();
        let back: Battery = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back.sanitized(), valid);

        // Clamping bars > 4 to 4, stripping control characters, trimming, truncating cell_type to 8 chars.
        let dirty = Battery {
            level: 50,
            charging: false,
            plugged: None,
            full_in: None,
            cell_bars: Some(9),
            cell_type: Some("  5G\n\tUltraWideband  ".into()),
            wifi_bars: Some(255),
            unplug_at: None,
            plug_in_at: None,
        }
        .sanitized();
        assert_eq!(dirty.cell_bars, Some(4));
        assert_eq!(dirty.cell_type.as_deref(), Some("5GUltraW"));
        assert_eq!(dirty.wifi_bars, Some(4));

        // Blank or control-only cell_type becomes None.
        let empty_type = Battery {
            level: 50,
            charging: false,
            plugged: None,
            full_in: None,
            cell_bars: Some(0),
            cell_type: Some(" \n\0\t ".into()),
            wifi_bars: Some(0),
            unplug_at: None,
            plug_in_at: None,
        }
        .sanitized();
        assert_eq!(empty_type.cell_bars, Some(0));
        assert_eq!(empty_type.cell_type, None);
        assert_eq!(empty_type.wifi_bars, Some(0));

        // Backwards-compatible decoding when signal fields are omitted on the wire.
        #[derive(Serialize)]
        struct LegacyBattery {
            level: u8,
            charging: bool,
        }
        let legacy_env =
            Envelope::new(types::EVENT_BATTERY, &LegacyBattery { level: 77, charging: false }).unwrap();
        let decoded: Battery = Envelope::from_cbor(&legacy_env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(
            decoded,
            Battery {
                level: 77,
                charging: false,
                plugged: None,
                full_in: None,
                cell_bars: None,
                cell_type: None,
                wifi_bars: None,
                unplug_at: None,
                plug_in_at: None,
            }
        );
        // None signal fields are omitted on the wire.
        let none_env = Envelope::new(types::EVENT_BATTERY, &decoded).unwrap();
        let debug_b = format!("{:?}", none_env.body_value().unwrap());
        assert!(
            !debug_b.contains("cell_bars")
                && !debug_b.contains("cell_type")
                && !debug_b.contains("wifi_bars")
        );
    }

    #[test]
    fn hello_round_trips() {
        let hello = Hello {
            proto: 0,
            min: 0,
            app: "0.0.1".into(),
            device: info(),
            caps: vec!["core.ping".into(), "device.battery".into()],
            power: PowerLevel::Elevated,
            localsend: Some("ab".repeat(32)),
        };
        let env = Envelope::new(types::HELLO, &hello).unwrap();
        let back: Hello = Envelope::from_cbor(&env.to_cbor()).unwrap().expect_body(types::HELLO).unwrap();
        assert_eq!(back, hello);
        assert_eq!(back.localsend_fingerprint(), Some("ab".repeat(32).as_str()));
    }

    #[test]
    fn hello_localsend_fingerprint_is_hex_or_nothing() {
        let with = |f: Option<&str>| Hello {
            proto: 0,
            min: 0,
            app: "0.0.1".into(),
            device: info(),
            caps: Vec::new(),
            power: PowerLevel::Basic,
            localsend: f.map(str::to_owned),
        };
        assert_eq!(
            with(Some("0123456789ABCDEFabcdef")).localsend_fingerprint(),
            Some("0123456789ABCDEFabcdef")
        );
        assert_eq!(with(Some("random")).localsend_fingerprint(), None);
        assert_eq!(with(Some(&"a".repeat(129))).localsend_fingerprint(), None);
        assert_eq!(with(None).localsend_fingerprint(), None);
        // An older device's hello, without the field, still reads.
        let old = Envelope::new(types::HELLO, &with(None)).unwrap();
        let back: Hello = Envelope::from_cbor(&old.to_cbor()).unwrap().expect_body(types::HELLO).unwrap();
        assert_eq!(back.localsend, None);
    }

    #[test]
    fn unknown_enum_values_are_tolerated() {
        #[derive(Serialize)]
        struct Raw<'a> {
            kind: &'a str,
            power: &'a str,
        }
        #[derive(Deserialize)]
        struct Parsed {
            kind: DeviceKind,
            power: PowerLevel,
        }
        let env = Envelope::new("x", &Raw { kind: "watch", power: "root" }).unwrap();
        let parsed: Parsed = env.body().unwrap();
        assert_eq!(parsed.kind, DeviceKind::Unknown);
        assert_eq!(parsed.power.effective(), PowerLevel::Basic);
    }

    #[test]
    fn a_server_round_trips_and_older_apps_read_it_as_unknown() {
        #[derive(Serialize, Deserialize)]
        struct Raw {
            kind: DeviceKind,
        }
        let env = Envelope::new("x", &Raw { kind: DeviceKind::Server }).unwrap();
        let back: Raw = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back.kind, DeviceKind::Server);

        // What a 0.1.6 app has: the same enum without `Server`.
        #[allow(dead_code)]
        #[derive(Deserialize, Debug, PartialEq)]
        #[serde(rename_all = "lowercase")]
        enum OldKind {
            Phone,
            Tablet,
            Desktop,
            Laptop,
            #[serde(other)]
            Unknown,
        }
        #[derive(Deserialize)]
        struct Old {
            kind: OldKind,
        }
        let old: Old = env.body().unwrap();
        assert_eq!(old.kind, OldKind::Unknown);
    }

    fn notification() -> Notification {
        Notification {
            key: "0|com.example|1|null|10123".into(),
            app: "com.example".into(),
            app_name: "Example".into(),
            title: Some("Sam".into()),
            text: Some("Lunch?".into()),
            sub: None,
            when: 1_760_000_000_000,
            actions: vec![NotificationAction { id: "0".into(), title: "Reply".into(), reply: true }],
            silent: false,
            ongoing: false,
            sounded: false,
            icon: Some(vec![0x89, b'P', b'N', b'G']),
            image: None,
            live: None,
            conversation: None,
        }
    }

    #[test]
    fn ongoing_is_only_sent_when_set_and_older_phones_read_as_dismissable() {
        let has_field = |env: &Envelope| match env.body_value().unwrap() {
            Some(ciborium::Value::Map(fields)) => fields.iter().any(|(k, _)| k.as_text() == Some("ongoing")),
            _ => false,
        };
        let plain = Envelope::new(types::NOTIFY_POSTED, &notification()).unwrap();
        assert!(!has_field(&plain));
        assert!(!plain.body::<Notification>().unwrap().ongoing);
        let sticky =
            Envelope::new(types::NOTIFY_POSTED, &Notification { ongoing: true, ..notification() }).unwrap();
        assert!(has_field(&sticky));
        assert!(sticky.body::<Notification>().unwrap().ongoing);
    }

    #[test]
    fn notification_sound_is_opt_in_on_the_wire() {
        let silent = Envelope::new(types::NOTIFY_POSTED, &notification()).unwrap();
        let Some(ciborium::Value::Map(fields)) = silent.body_value().unwrap() else {
            panic!("expected a notification map");
        };
        assert!(fields.iter().all(|(key, _)| key.as_text() != Some("sounded")));
        assert!(!silent.body::<Notification>().unwrap().sounded);

        let sounded = Notification { sounded: true, ..notification() };
        let payload = Envelope::new(types::NOTIFY_POSTED, &sounded).unwrap();
        assert_eq!(payload.body::<Notification>().unwrap(), sounded);
    }

    #[test]
    fn notifications_round_trip_with_binary_icons() {
        let n = notification();
        let env = Envelope::new(types::NOTIFY_POSTED, &n).unwrap();
        // The icon travels as a CBOR byte string, not an array of numbers.
        let body_val = env.body_value().unwrap();
        let icon = match &body_val {
            Some(ciborium::Value::Map(fields)) => fields.iter().find(|(k, _)| k.as_text() == Some("icon")),
            _ => None,
        };
        assert!(matches!(icon, Some((_, ciborium::Value::Bytes(_)))));
        let back: Notification = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back, n);
    }

    #[test]
    fn sanitizing_enforces_the_limits() {
        let mut n = notification();
        n.title = Some("é".repeat(300));
        n.text = Some("  ".into());
        n.actions = (0..8)
            .map(|i| NotificationAction { id: i.to_string(), title: "Go".into(), reply: false })
            .collect();
        n.actions.push(NotificationAction { id: String::new(), title: "No id".into(), reply: false });
        n.icon = Some(vec![0; notify_limits::ICON_BYTES + 1]);
        n.image = Some(vec![0; notify_limits::IMAGE_BYTES + 1]);
        let n = n.sanitized().unwrap();
        assert_eq!(n.title.unwrap().chars().count(), notify_limits::TITLE_CHARS);
        assert_eq!(n.text, None, "blank text is dropped");
        assert_eq!(n.actions.len(), notify_limits::ACTIONS);
        assert_eq!(n.icon, None);
        assert_eq!(n.image, None);

        let jpeg = |width: u16, height: u16| {
            vec![
                0xff,
                0xd8,
                0xff,
                0xc0,
                0x00,
                0x0b,
                8,
                (height >> 8) as u8,
                height as u8,
                (width >> 8) as u8,
                width as u8,
                1,
                1,
                0x11,
                0,
                0xff,
                0xd9,
            ]
        };
        let mut n = notification();
        n.image = Some(jpeg(512, 512));
        assert!(n.sanitized().unwrap().image.is_some());
        n = notification();
        n.image = Some(jpeg(513, 512));
        assert_eq!(n.sanitized().unwrap().image, None);
        n = notification();
        n.image = Some(vec![0xff, 0xd8]);
        assert_eq!(n.sanitized().unwrap().image, None);
    }

    #[test]
    fn conversation_notifications_are_sanitized_and_hide_content_in_debug() {
        let mut n = notification();
        n.conversation = Some(NotificationConversation {
            v: 1,
            title: "Design Team".into(),
            group: true,
            avatar: Some(vec![0xff, 0xd8]),
            messages: (0..30)
                .map(|i| NotificationChatMessage {
                    sender: Some(format!("Sender {i}")),
                    text: format!("Message {i}"),
                    time: 1_760_000_000_000 + i,
                    self_sent: i % 2 == 0,
                    avatar: Some(vec![0; if i == 29 { notify_limits::AVATAR_BYTES + 1 } else { 4 }]),
                })
                .collect(),
        });
        let shown = format!("{n:?} {:?}", n.conversation);
        assert!(!shown.contains("Design Team") && !shown.contains("Message 29"), "{shown}");
        let clean = n.sanitized().unwrap();
        let conv = clean.conversation.unwrap();
        assert_eq!(conv.messages.len(), notify_limits::CONVERSATION_MESSAGES);
        assert_eq!(conv.messages[0].text, "Message 5", "keeps newest messages");
        assert_eq!(conv.messages[1].sender, None, "self-sent messages drop sender name");
        assert_eq!(conv.messages.last().unwrap().avatar, None, "oversized avatar is dropped");
    }

    #[test]
    fn notifications_without_content_or_key_are_dropped() {
        let mut n = notification();
        n.title = None;
        n.text = Some(" ".into());
        assert_eq!(n.sanitized(), None);
        let mut n = notification();
        n.key = String::new();
        assert_eq!(n.sanitized(), None);
    }

    #[test]
    fn debug_output_hides_content() {
        let shown = format!("{:?}", notification());
        assert!(!shown.contains("Lunch") && !shown.contains("Sam"), "{shown}");
        let action = NotifyAction { key: "k".into(), action: "0".into(), reply: Some("secret".into()) };
        assert!(!format!("{action:?}").contains("secret"));
    }

    #[test]
    fn file_offers_are_validated() {
        let offer = |id: &str, names: &[&str]| FilesOffer {
            id: id.into(),
            files: names
                .iter()
                .map(|n| FileEntry { name: (*n).into(), size: 1, folder: None, blake3: None })
                .collect(),
            recording: false,
            markers: Vec::new(),
            open_on_arrival: false,
            share_on_arrival: false,
        };
        assert!(offer("abcdefghijklmnop", &["photo.jpg", "Résumé (final).pdf"]).is_valid());
        for bad in ["", ".", "..", "a/b", "a\\b", "x\u{0}y", "tab\there"] {
            assert!(!offer("abcdefghijklmnop", &[bad]).is_valid(), "{bad:?}");
        }
        assert!(!offer("short", &["a"]).is_valid(), "IDs are 16+ characters");
        assert!(!offer("abcdefghijklmnop!", &["a"]).is_valid());
        assert!(!offer("abcdefghijklmnop", &[]).is_valid(), "at least one file");
        assert!(!format!("{:?}", offer("abcdefghijklmnop", &["secret.pdf"])).contains("secret"));
    }

    #[test]
    fn file_share_request_is_an_optional_wire_field() {
        #[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
        struct LegacyOffer {
            id: String,
            files: Vec<FileEntry>,
        }

        let legacy = LegacyOffer {
            id: "abcdefghijklmnop".into(),
            files: vec![FileEntry { name: "a.jpg".into(), size: 3, folder: None, blake3: None }],
        };
        let before = Envelope::new(files::OFFER, &legacy).unwrap();
        let mut offer = before.body::<FilesOffer>().unwrap();
        assert!(!offer.share_on_arrival);
        assert_eq!(Envelope::new(files::OFFER, &offer).unwrap().to_cbor(), before.to_cbor());

        offer.share_on_arrival = true;
        let after = Envelope::new(files::OFFER, &offer).unwrap();
        assert_eq!(after.body::<LegacyOffer>().unwrap(), legacy);
        assert_eq!(after.body::<FilesOffer>().unwrap(), offer);
    }

    #[test]
    fn file_blake3_and_control_are_validated() {
        let good_hex = "a".repeat(64);
        let offer_with_hash = |blake3: Option<String>| FilesOffer {
            id: "abcdefghijklmnop".into(),
            files: vec![FileEntry { name: "a.bin".into(), size: 10, folder: None, blake3 }],
            recording: false,
            markers: Vec::new(),
            open_on_arrival: false,
            share_on_arrival: false,
        };
        assert!(offer_with_hash(None).is_valid());
        assert!(offer_with_hash(Some(good_hex)).is_valid());
        assert!(offer_with_hash(Some("0123456789abcdefABCDEF".repeat(2) + &"0".repeat(20))).is_valid());
        for bad in ["", "abcd", &"a".repeat(63), &"a".repeat(65), &(String::from("g") + &"a".repeat(63))] {
            assert!(!offer_with_hash(Some(bad.into())).is_valid(), "{bad:?}");
        }
        assert!(FilesControl { id: "abcdefghijklmnop".into() }.is_valid());
        assert!(!FilesControl { id: "short".into() }.is_valid());
        assert!(!FilesControl { id: "abcdefghijklmnop!".into() }.is_valid());
    }

    #[test]
    fn open_on_arrival_offers_keep_their_document_shape() {
        let file = |folder| FileEntry { name: "guide.pdf".into(), size: 10, folder, blake3: None };
        let offer = |files, recording| FilesOffer {
            id: "abcdefghijklmnop".into(),
            files,
            recording,
            markers: Vec::new(),
            open_on_arrival: true,
            share_on_arrival: false,
        };
        assert!(offer(vec![file(None)], false).is_valid());
        assert!(!offer(vec![file(None), file(None)], false).is_valid(), "only one document opens on arrival");
        assert!(
            !offer(vec![file(Some("Trip".into()))], false).is_valid(),
            "folder files are not handoff documents"
        );
        assert!(!offer(vec![file(None)], true).is_valid(), "recordings are not handoff documents");
    }

    #[test]
    fn folders_are_validated() {
        let offer = |folder: &str| FilesOffer {
            id: "abcdefghijklmnop".into(),
            files: vec![FileEntry {
                name: "a.jpg".into(),
                size: 1,
                folder: Some(folder.into()),
                blake3: None,
            }],
            recording: false,
            markers: Vec::new(),
            open_on_arrival: false,
            share_on_arrival: false,
        };
        for good in ["Trip", "Trip/Day 1", "Trip/Day 1/raw"] {
            assert!(offer(good).is_valid(), "{good:?}");
        }
        for bad in ["", "/Trip", "Trip/", "Trip//x", "Trip/..", "./x", "a\\b", "x\u{0}"] {
            assert!(!offer(bad).is_valid(), "{bad:?}");
        }
        assert!(!offer(&vec!["d"; files::MAX_FOLDER_DEPTH + 1].join("/")).is_valid());
        // Without a folder or blake3, the fields aren't sent at all.
        let plain = FileEntry { name: "a".into(), size: 1, folder: None, blake3: None };
        let env = Envelope::new("x", &plain).unwrap();
        let debug_b = format!("{:?}", env.body_value().unwrap());
        assert!(!debug_b.contains("folder"));
        assert!(!debug_b.contains("blake3"));
        assert!(!format!("{:?}", offer("Secret")).contains("Secret"));
    }

    #[test]
    fn recording_offers_and_markers_are_validated() {
        let rec = FilesOffer {
            id: "abcdefghijklmnop".into(),
            files: vec![FileEntry { name: "Recording.m4a".into(), size: 4096, folder: None, blake3: None }],
            recording: true,
            markers: vec![
                RecordingMarker { at_ms: 1200, label: None },
                RecordingMarker { at_ms: 5400, label: Some("Action item".into()) },
            ],
            open_on_arrival: false,
            share_on_arrival: false,
        };
        assert!(rec.is_valid());
        assert!(!format!("{:?}", rec.markers[1]).contains("Action item"));
        let env = Envelope::new(files::OFFER, &rec).unwrap();
        let back: FilesOffer = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back, rec);

        // Recordings must be a single file without a folder.
        assert!(
            !FilesOffer {
                files: vec![
                    FileEntry { name: "a.m4a".into(), size: 1, folder: None, blake3: None },
                    FileEntry { name: "b.m4a".into(), size: 1, folder: None, blake3: None },
                ],
                ..rec.clone()
            }
            .is_valid()
        );
        assert!(
            !FilesOffer {
                files: vec![FileEntry {
                    name: "a.m4a".into(),
                    size: 1,
                    folder: Some("dir".into()),
                    blake3: None,
                }],
                ..rec.clone()
            }
            .is_valid()
        );
        // Non-recordings cannot carry markers.
        assert!(!FilesOffer { recording: false, ..rec.clone() }.is_valid());
        // Blank or control-character marker labels are rejected.
        assert!(
            !FilesOffer {
                markers: vec![RecordingMarker { at_ms: 0, label: Some("   ".into()) }],
                ..rec.clone()
            }
            .is_valid()
        );
        assert!(
            !FilesOffer {
                markers: vec![RecordingMarker { at_ms: 0, label: Some("bad\nlabel".into()) }],
                ..rec
            }
            .is_valid()
        );
    }

    #[test]
    fn a_touch_names_its_finger_only_when_it_isnt_the_first() {
        // Finger 0 goes out as it always did, so a 0.1.6 phone reads it the same.
        let first = MirrorInput::Touch { action: TouchAction::Down, x: 0.25, y: 0.75, pointer: 0 };
        let env = Envelope::new(types::MIRROR_INPUT, &first).unwrap();
        let Some(ciborium::Value::Map(fields)) = env.body_value().unwrap() else {
            panic!("a touch is a map")
        };
        assert!(!fields.iter().any(|(k, _)| k.as_text() == Some("pointer")));
        assert_eq!(env.body::<MirrorInput>().unwrap(), first);

        // A body from a PC before #739 has no `pointer`: the first finger.
        let old = ciborium::Value::Map(vec![
            (ciborium::Value::Text("type".into()), ciborium::Value::Text("touch".into())),
            (ciborium::Value::Text("action".into()), ciborium::Value::Text("move".into())),
            (ciborium::Value::Text("x".into()), ciborium::Value::Float(0.5)),
            (ciborium::Value::Text("y".into()), ciborium::Value::Float(0.5)),
        ]);
        let old = Envelope::from_cbor(&Envelope::new(types::MIRROR_INPUT, &old).unwrap().to_cbor()).unwrap();
        assert_eq!(
            old.body::<MirrorInput>().unwrap(),
            MirrorInput::Touch { action: TouchAction::Move, x: 0.5, y: 0.5, pointer: 0 }
        );

        // Another finger says which, and round-trips.
        let third = MirrorInput::Touch { action: TouchAction::Up, x: 0.1, y: 0.9, pointer: 3 };
        let env = Envelope::new(types::MIRROR_INPUT, &third).unwrap();
        let Some(ciborium::Value::Map(fields)) = env.body_value().unwrap() else {
            panic!("a touch is a map")
        };
        assert!(
            fields.iter().any(|(k, v)| k.as_text() == Some("pointer") && v.as_integer() == Some(3.into()))
        );
        assert_eq!(env.body::<MirrorInput>().unwrap(), third);
        assert!(third.is_valid());
        assert_eq!(format!("{third:?}"), "Touch(Up, 3)");
        assert_eq!(format!("{first:?}"), "Touch(Down)");

        // Ten fingers at most.
        let last =
            MirrorInput::Touch { action: TouchAction::Down, x: 0.5, y: 0.5, pointer: mirror::MAX_POINTER };
        assert!(last.is_valid());
        assert!(!MirrorInput::Touch { action: TouchAction::Down, x: 0.5, y: 0.5, pointer: 10 }.is_valid());
    }

    #[test]
    fn mirror_input_is_checked() {
        let touch = MirrorInput::Touch { action: TouchAction::Down, x: 0.5, y: 1.0, pointer: 0 };
        assert!(touch.is_valid());
        let env = Envelope::new(types::MIRROR_INPUT, &touch).unwrap();
        assert_eq!(env.body::<MirrorInput>().unwrap(), touch);
        assert!(!MirrorInput::Touch { action: TouchAction::Up, x: 1.5, y: 0.0, pointer: 0 }.is_valid());
        assert!(!MirrorInput::Touch { action: TouchAction::Up, x: f32::NAN, y: 0.0, pointer: 0 }.is_valid());
        assert!(MirrorInput::Key { key: "back".into() }.is_valid());
        assert!(!MirrorInput::Key { key: "power".into() }.is_valid());
        for key in [
            mirror_keys::COPY,
            mirror_keys::CUT,
            mirror_keys::SELECT_ALL,
            mirror_keys::LOCK,
            mirror_keys::SEND,
        ] {
            assert!(MirrorInput::Key { key: key.into() }.is_valid());
        }
        assert!(!MirrorInput::Text { text: String::new() }.is_valid());
        assert!(!format!("{:?}", MirrorInput::Text { text: "secret".into() }).contains("secret"));
    }

    #[test]
    fn pointer_messages_round_trip_and_are_checked() {
        let enter = PointerEnter { edge: PointerEdge::Right, y: 0.25 };
        assert!(enter.is_valid());
        let env = Envelope::new(types::POINTER_ENTER, &enter).unwrap();
        assert_eq!(env.body::<PointerEnter>().unwrap(), enter);
        assert!(!PointerEnter { y: 1.5, ..enter }.is_valid());
        assert!(!PointerEnter { y: f32::NAN, ..enter }.is_valid());

        let screen = PointerScreen { width: 1080, height: 2400, scale: 2.0 };
        assert!(screen.is_valid());
        assert_eq!(
            Envelope::new(types::POINTER_ENTER, &screen).unwrap().body::<PointerScreen>().unwrap(),
            screen
        );
        assert!(!PointerScreen { width: 0, ..screen }.is_valid());
        assert!(!PointerScreen { scale: 0.0, ..screen }.is_valid());
        assert!(!PointerScreen { scale: f32::INFINITY, ..screen }.is_valid());

        let moved = PointerMove { dx: -12, dy: 40, buttons: 1, wheel: -2 };
        assert!(moved.is_valid());
        assert_eq!(Envelope::new(types::POINTER_MOVE, &moved).unwrap().body::<PointerMove>().unwrap(), moved);
        assert!(!PointerMove { dx: PointerMove::MAX_COUNTS + 1, ..moved }.is_valid());
        assert!(!PointerMove { buttons: 8, ..moved }.is_valid());
        // Buttons and wheel can be left out when nothing's held or turned.
        #[derive(Serialize)]
        struct Bare {
            dx: i32,
            dy: i32,
        }
        let bare = Envelope::new(types::POINTER_MOVE, &Bare { dx: 3, dy: 0 }).unwrap();
        assert_eq!(bare.body::<PointerMove>().unwrap(), PointerMove { dx: 3, dy: 0, buttons: 0, wheel: 0 });

        assert!(PointerAt { x: 0.0, y: 2399.0 }.is_valid());
        assert!(!PointerAt { x: -1.0, y: 0.0 }.is_valid());
    }

    #[test]
    fn texts_to_send_are_checked() {
        let send = SmsSend {
            to: vec!["+15550100".into()],
            body: "On my way".into(),
            attachments: Vec::new(),
            sim: None,
            group: false,
        };
        assert!(send.is_valid());
        assert!(!format!("{send:?}").contains("way"));
        // On a SIM the phone listed (#474); an empty or control-character id isn't one.
        assert!(SmsSend { sim: Some("2".into()), ..send.clone() }.is_valid());
        assert!(!SmsSend { sim: Some(String::new()), ..send.clone() }.is_valid());
        assert!(!SmsSend { sim: Some("1\n".into()), ..send.clone() }.is_valid());
        // A phone from before SIMs reads a PC's text with one as it always did.
        let env = Envelope::new(types::SMS_SEND, &SmsSend { sim: Some("2".into()), ..send.clone() }).unwrap();
        #[derive(Deserialize)]
        struct Old {
            to: Vec<String>,
            body: String,
        }
        let old: Old = env.body().unwrap();
        assert_eq!((old.to, old.body.as_str()), (send.to.clone(), "On my way"));
        assert!(!SmsSend { to: vec![], ..send.clone() }.is_valid());
        assert!(!SmsSend { body: "  ".into(), ..send.clone() }.is_valid());
        assert!(!SmsSend { body: "x".repeat(sms::MAX_SEND_BYTES + 1), ..send.clone() }.is_valid());
        assert!(!SmsSend { to: vec!["1".into(); sms::MAX_RECIPIENTS + 1], ..send.clone() }.is_valid());
        // Control characters would corrupt the NUL-terminated MMS recipient headers.
        assert!(!SmsSend { to: vec!["+1\u{0}555".into()], ..send.clone() }.is_valid());
        assert!(!SmsSend { to: vec!["+1\n555".into()], ..send.clone() }.is_valid());
        let with_image = SmsSend {
            body: String::new(),
            attachments: vec![SmsAttachment { mime: "image/png".into(), data: vec![1, 2, 3] }],
            ..send.clone()
        };
        assert!(with_image.is_valid(), "an image attachment can be sent without body text");
        let bad_mime = SmsSend {
            attachments: vec![SmsAttachment { mime: "text/plain".into(), data: vec![1] }],
            ..send.clone()
        };
        assert!(!bad_mime.is_valid());
        let oversized = SmsSend {
            attachments: vec![SmsAttachment {
                mime: "image/jpeg".into(),
                data: vec![0; sms::MAX_ATTACHMENT_BYTES + 1],
            }],
            ..send
        };
        assert!(!oversized.is_valid());
    }

    #[test]
    fn a_group_text_reads_the_same_to_a_phone_from_before_it() {
        let one = SmsSend {
            to: vec!["+15550100".into(), "+15550199".into()],
            body: "Dinner at 8".into(),
            attachments: Vec::new(),
            sim: None,
            group: false,
        };
        // Not a group: the same bytes as before `group` existed.
        let plain = Envelope::new(types::SMS_SEND, &one).unwrap();
        let back: SmsSend = plain.body().unwrap();
        assert!(!back.group);
        #[derive(Serialize)]
        struct Before {
            to: Vec<String>,
            body: String,
        }
        let before =
            Envelope::new(types::SMS_SEND, &Before { to: one.to.clone(), body: one.body.clone() }).unwrap();
        assert_eq!(plain.to_cbor(), before.to_cbor(), "group: false isn't written");
        // A group survives the trip, and a phone from before reads the rest.
        let group = SmsSend { group: true, ..one.clone() };
        assert!(group.is_valid());
        let env = Envelope::new(types::SMS_SEND, &group).unwrap();
        assert!(env.body::<SmsSend>().unwrap().group);
        #[derive(Deserialize)]
        struct Old {
            to: Vec<String>,
            body: String,
        }
        let old: Old = env.body().unwrap();
        assert_eq!((old.to, old.body), (one.to, one.body));
    }

    #[test]
    fn calls_are_validated() {
        let call = CallState {
            id: "1".into(),
            state: calls::RINGING.into(),
            incoming: true,
            number: Some("+1 555 0100".into()),
            name: Some("Sam".into()),
            photo: Some(vec![0xff, 0xd8]),
            missed: false,
            since: None,
            controls: None,
            app: None,
            quiet: None,
            silenced: false,
        };
        assert!(call.is_valid());
        let shown = format!("{call:?}");
        assert!(!shown.contains("555") && !shown.contains("Sam"), "{shown}");
        assert!(!CallState { state: "on hold".into(), ..call.clone() }.is_valid());
        assert!(!CallState { id: String::new(), ..call.clone() }.is_valid());
        assert!(!CallState { photo: Some(vec![0; calls::MAX_PHOTO_BYTES + 1]), ..call.clone() }.is_valid());
        // Missing fields take their defaults: incoming, not missed.
        let env = Envelope::new("x", &CallState { number: None, name: None, photo: None, ..call }).unwrap();
        let back: CallState = env.body().unwrap();
        assert!(
            back.incoming
                && !back.missed
                && back.number.is_none()
                && back.app.is_none()
                && back.quiet.is_none()
        );
    }

    #[test]
    fn app_calls_name_their_app() {
        let call = CallState {
            id: "app:1".into(),
            state: calls::RINGING.into(),
            incoming: true,
            number: None,
            name: Some("Sam".into()),
            photo: None,
            missed: false,
            since: None,
            controls: None,
            app: Some("WhatsApp".into()),
            quiet: None,
            silenced: false,
        };
        assert!(call.is_valid());
        let back: CallState = Envelope::new("x", &call).unwrap().body().unwrap();
        assert_eq!(back.app.as_deref(), Some("WhatsApp"));
        assert!(!CallState { app: Some("x".repeat(calls::MAX_TEXT_BYTES + 1)), ..call }.is_valid());
    }

    #[test]
    fn a_call_says_whether_dnd_keeps_it_quiet_and_older_peers_read_it() {
        let call = CallState {
            id: "1".into(),
            state: calls::RINGING.into(),
            incoming: true,
            number: Some("+15550100".into()),
            name: None,
            photo: None,
            missed: false,
            since: None,
            controls: None,
            app: None,
            quiet: None,
            silenced: false,
        };
        // Not said: the same bytes as before `quiet` existed (#1058).
        #[derive(Serialize, Deserialize)]
        struct Before {
            id: String,
            state: String,
            incoming: bool,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            number: Option<String>,
            #[serde(default)]
            missed: bool,
        }
        let before = Before {
            id: call.id.clone(),
            state: call.state.clone(),
            incoming: true,
            number: call.number.clone(),
            missed: false,
        };
        let plain = Envelope::new(types::CALL_STATE, &call).unwrap();
        assert_eq!(plain.to_cbor(), Envelope::new(types::CALL_STATE, &before).unwrap().to_cbor());
        // A 0.1.6 phone's call reads as not saying.
        let from_old: CallState = Envelope::new(types::CALL_STATE, &before).unwrap().body().unwrap();
        assert_eq!(from_old.quiet, None);
        for quiet in [false, true] {
            let said = CallState { quiet: Some(quiet), ..call.clone() };
            assert!(said.is_valid());
            let env = Envelope::new(types::CALL_STATE, &said).unwrap();
            assert_eq!(env.body::<CallState>().unwrap().quiet, Some(quiet));
            // A 0.1.6 PC reads the rest of it.
            let old: Before = env.body().unwrap();
            assert_eq!((old.id, old.number), (call.id.clone(), call.number.clone()));
        }
    }

    #[test]
    fn a_silenced_ring_reaches_new_pcs_and_older_peers_read_the_rest() {
        let call = CallState {
            id: "1".into(),
            state: calls::RINGING.into(),
            incoming: true,
            number: Some("+15550100".into()),
            name: None,
            photo: None,
            missed: false,
            since: None,
            controls: None,
            app: None,
            quiet: Some(false),
            silenced: false,
        };
        // Not silenced: the same bytes as before `silenced` existed.
        #[derive(Serialize, Deserialize)]
        struct Before {
            id: String,
            state: String,
            incoming: bool,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            number: Option<String>,
            #[serde(default)]
            missed: bool,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            quiet: Option<bool>,
        }
        let before = Before {
            id: call.id.clone(),
            state: call.state.clone(),
            incoming: true,
            number: call.number.clone(),
            missed: false,
            quiet: Some(false),
        };
        let ringing = Envelope::new(types::CALL_STATE, &call).unwrap();
        assert_eq!(ringing.to_cbor(), Envelope::new(types::CALL_STATE, &before).unwrap().to_cbor());
        // A phone from before it: still ringing.
        let from_old: CallState = Envelope::new(types::CALL_STATE, &before).unwrap().body().unwrap();
        assert!(!from_old.silenced);
        // Silenced: a new PC reads it, an older one reads the rest and ignores it.
        let silenced = CallState { silenced: true, ..call.clone() };
        assert!(silenced.is_valid());
        let env = Envelope::new(types::CALL_STATE, &silenced).unwrap();
        assert!(env.body::<CallState>().unwrap().silenced);
        let old: Before = env.body().unwrap();
        assert_eq!((old.id, old.state, old.number), (call.id, call.state, call.number));
    }

    #[test]
    fn a_magnifier_step_is_a_plain_control_input() {
        for (action, name) in
            [(MagnifyAction::In, "in"), (MagnifyAction::Out, "out"), (MagnifyAction::Off, "off")]
        {
            let input = RemoteInput::Magnify { action };
            assert!(input.is_valid() && input.is_control_allowed() && !input.is_datagram_allowed());
            let env = Envelope::new(types::REMOTE_INPUT, &input).unwrap();
            let body = env.body_value().unwrap().unwrap();
            assert_eq!(
                body,
                ciborium::Value::Map(vec![
                    (ciborium::Value::Text("type".into()), ciborium::Value::Text("magnify".into())),
                    (ciborium::Value::Text("action".into()), ciborium::Value::Text(name.into())),
                ])
            );
            assert_eq!(env.body::<RemoteInput>().unwrap(), input);
            assert_eq!(format!("{input:?}"), format!("Magnify({action:?})"));
        }
        // An unknown step is refused, as an older PC refuses the whole input.
        let odd = ciborium::Value::Map(vec![
            (ciborium::Value::Text("type".into()), ciborium::Value::Text("magnify".into())),
            (ciborium::Value::Text("action".into()), ciborium::Value::Text("sideways".into())),
        ]);
        assert!(ciborium::Value::deserialized::<RemoteInput>(&odd).is_err());
        for kind in [deck_kinds::ZOOM_IN, deck_kinds::ZOOM_OUT, deck_kinds::MAGNIFIER_OFF] {
            assert!(deck_kinds::ALL.contains(&kind));
            assert!(deck_icons::ALL.contains(&deck_kinds::default_icon(kind)));
        }
    }

    #[test]
    fn photos_are_validated() {
        let jpeg = |width: u16, height: u16| {
            vec![
                0xff,
                0xd8,
                0xff,
                0xc0,
                0x00,
                0x0b,
                8,
                (height >> 8) as u8,
                height as u8,
                (width >> 8) as u8,
                width as u8,
                1,
                1,
                0x11,
                0,
                0xff,
                0xd9,
            ]
        };
        let photo = PhotoNew {
            id: "content:42".into(),
            name: "Screenshot_20261006.png".into(),
            size: 1000,
            taken: 1_790_000_000,
            screenshot: true,
            thumb: jpeg(320, 240),
        };
        assert!(photo.is_valid());
        assert!(PhotoNew { thumb: jpeg(512, 512), ..photo.clone() }.is_valid());
        assert!(PhotoNew { thumb: Vec::new(), ..photo.clone() }.is_valid(), "empty previews are intentional");
        // What phones before 0.1.7 sent: Android's thumbnails as they came.
        assert!(PhotoNew { thumb: jpeg(270, 600), ..photo.clone() }.is_valid());
        assert!(PhotoNew { thumb: jpeg(1000, 750), ..photo.clone() }.is_valid());
        assert!(photos::is_valid_thumb(&jpeg(270, 600)));
        assert!(photos::is_valid_thumb(&jpeg(1000, 750)));
        assert!(!PhotoNew { thumb: jpeg(2049, 320), ..photo.clone() }.is_valid());
        assert!(!PhotoNew { thumb: jpeg(320, 2049), ..photo.clone() }.is_valid());
        assert!(!photos::is_valid_thumb(&jpeg(6000, 6000)));
        assert!(!PhotoNew { thumb: vec![0xff, 0xd8], ..photo.clone() }.is_valid());
        assert!(!format!("{photo:?}").contains("Screenshot_"));
        assert!(!PhotoNew { id: String::new(), ..photo.clone() }.is_valid());
        assert!(!PhotoNew { id: "a b".into(), ..photo.clone() }.is_valid());
        assert!(!PhotoNew { id: "../etc/passwd".into(), ..photo.clone() }.is_valid());
        assert!(!PhotoNew { id: "a/b".into(), ..photo.clone() }.is_valid());
        assert!(!PhotoNew { id: "a\\b".into(), ..photo.clone() }.is_valid());
        assert!(!PhotoNew { id: "..".into(), ..photo.clone() }.is_valid());
        assert!(!PhotoNew { name: "../x.png".into(), ..photo.clone() }.is_valid());
        assert!(!PhotoNew { thumb: vec![0; photos::MAX_THUMB_BYTES + 1], ..photo.clone() }.is_valid());

        // A preview over the bounds costs the preview, never the photo.
        let kept =
            PhotoNew { thumb: jpeg(3000, 600), ..photo.clone() }.with_valid_thumb().expect("photo kept");
        assert!(kept.thumb.is_empty());
        let kept =
            PhotoNew { thumb: jpeg(270, 600), ..photo.clone() }.with_valid_thumb().expect("photo kept");
        assert_eq!(kept.thumb, jpeg(270, 600), "an older phone's 600 px preview stays");
        assert_eq!(kept.id, photo.id);
        let kept =
            PhotoNew { thumb: vec![0xff, 0xd8], ..photo.clone() }.with_valid_thumb().expect("photo kept");
        assert!(kept.thumb.is_empty());
        assert_eq!(
            photo.clone().with_valid_thumb().expect("valid").thumb,
            photo.thumb,
            "a good preview stays"
        );
        assert!(PhotoNew { id: "../x".into(), ..photo }.with_valid_thumb().is_none(), "a bad ID still fails");
    }

    #[test]
    fn power_level_wire_names() {
        let env = Envelope::new("x", &PowerLevel::NotApplicable).unwrap();
        assert_eq!(env.body_value().unwrap(), Some(ciborium::Value::Text("n/a".into())));
    }

    #[test]
    fn call_log_dial_and_contacts_round_trip_and_hide_private_fields() {
        let dial = CallDial { number: "+1 555 0100".into(), sim: None };
        assert!(dial.is_valid());
        assert!(!format!("{dial:?}").contains("555"));
        assert!(!CallDial { number: "   ".into(), sim: None }.is_valid());
        assert!(!CallDial { number: "1".repeat(calls::MAX_TEXT_BYTES + 1), sim: None }.is_valid());
        // A SIM to dial on: checked, and absent from older phones' messages.
        assert!(CallDial { number: "555".into(), sim: Some("1".into()) }.is_valid());
        assert!(!CallDial { number: "555".into(), sim: Some(String::new()) }.is_valid());
        assert!(!CallDial { number: "555".into(), sim: Some("a\nb".into()) }.is_valid());
        let start = CallAudioStart { id: "7".into() };
        let env = Envelope::new(types::CALL_AUDIO_START, &start).unwrap();
        assert_eq!(Envelope::from_cbor(&env.to_cbor()).unwrap().body::<CallAudioStart>().unwrap(), start);
        assert!(!CallAudioStart { id: String::new() }.is_valid());
        assert!(!CallAudioStart { id: "1".repeat(calls::MAX_ID_BYTES + 1) }.is_valid());
        // `call.audio.stop`: no body from older devices, a reason from newer phones.
        let plain = Envelope::empty(types::CALL_AUDIO_STOP);
        assert!(!plain.body::<CallAudioStop>().unwrap().lost());
        let lost = CallAudioStop::lost_because(None);
        let env = Envelope::new(types::CALL_AUDIO_STOP, &lost).unwrap();
        let read = Envelope::from_cbor(&env.to_cbor()).unwrap().body::<CallAudioStop>().unwrap();
        assert_eq!(read, lost);
        assert!(read.lost());
        assert_eq!(read.detail(), None);
        assert!(!CallAudioStop { reason: Some("later".into()), detail: None }.lost());
        assert!(!CallAudioStop::default().lost());
        // #1429: why the phone lost it, for the PC's log. On one line and cut to size
        // when sent; refused for the log when it isn't.
        let why = CallAudioStop::lost_because(Some(
            " nothing left to hear the call with:\nREDIRECTED: read error -6 ".into(),
        ));
        assert_eq!(why.detail(), Some("nothing left to hear the call with: REDIRECTED: read error -6"));
        let env = Envelope::new(types::CALL_AUDIO_STOP, &why).unwrap();
        let read = Envelope::from_cbor(&env.to_cbor()).unwrap().body::<CallAudioStop>().unwrap();
        assert_eq!(read, why);
        assert!(read.lost());
        let long = CallAudioStop::lost_because(Some("é".repeat(calls::MAX_AUDIO_STOP_DETAIL_BYTES)));
        let cut = long.detail().unwrap();
        assert!(
            cut.len() <= calls::MAX_AUDIO_STOP_DETAIL_BYTES
                && cut.len() >= calls::MAX_AUDIO_STOP_DETAIL_BYTES - 1
        );
        assert_eq!(CallAudioStop::lost_because(Some(" \n ".into())).detail, None);
        let hostile = CallAudioStop { detail: Some("a\nb".into()), ..CallAudioStop::lost_because(None) };
        assert_eq!(hostile.detail(), None);
        let oversized = CallAudioStop {
            detail: Some("a".repeat(calls::MAX_AUDIO_STOP_DETAIL_BYTES + 1)),
            ..CallAudioStop::lost_because(None)
        };
        assert_eq!(oversized.detail(), None);
        // A PC from before the detail reads the same stop: the detail is skipped.
        #[derive(Debug, serde::Deserialize)]
        struct OlderStop {
            #[serde(default)]
            reason: Option<String>,
        }
        let older = Envelope::from_cbor(&env.to_cbor()).unwrap().body::<OlderStop>().unwrap();
        assert_eq!(older.reason.as_deref(), Some(calls::AUDIO_STOP_LOST));
        let old = Envelope::new(types::CALL_DIAL, &CallDial { number: "555".into(), sim: None }).unwrap();
        assert_eq!(old.body::<CallDial>().unwrap().sim, None);
        let sims = CallSims {
            sims: vec![
                CallSim { id: "1".into(), label: "SIM 1 · Airtel".into() },
                CallSim { id: "2".into(), label: "SIM 2 · Jio".into() },
            ],
            default: Some("2".into()),
        };
        assert!(sims.is_valid());
        let env = Envelope::new(types::CALL_SIMS, &sims).unwrap();
        assert_eq!(env.body::<CallSims>().unwrap(), sims);
        assert!(!CallSims { default: Some("3".into()), ..sims.clone() }.is_valid());
        assert!(
            !CallSims { sims: vec![sims.sims[0].clone(); calls::MAX_SIMS + 1], default: None }.is_valid()
        );

        let entry = CallLogEntry {
            id: "10".into(),
            number: "+15550100".into(),
            name: Some("Ada Lovelace".into()),
            direction: calls::DIR_MISSED.into(),
            date: 1_760_000_000_000,
            duration: 0,
            photo: Some(vec![0xff, 0xd8]),
        };
        assert!(!format!("{entry:?}").contains("555") && !format!("{entry:?}").contains("Ada"));
        let env = Envelope::new(types::CALL_LOG, &CallLog { entries: vec![entry.clone()] }).unwrap();
        let back: CallLog = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back.entries, vec![entry]);

        let contact = Contact {
            id: "42".into(),
            name: "Ada Lovelace".into(),
            numbers: vec![ContactNumber { number: "+15550100".into(), label: Some("mobile".into()) }],
            starred: true,
            photo: Some(vec![0xff, 0xd8]),
        };
        assert!(!format!("{contact:?}").contains("Ada") && !format!("{contact:?}").contains("555"));
        let get = ContactsListGet { query: Some("Ada".into()), offset: 0, limit: 50 };
        assert!(!format!("{get:?}").contains("Ada"));
        let env =
            Envelope::new(types::CONTACTS_LIST, &ContactsList { contacts: vec![contact.clone()] }).unwrap();
        let back: ContactsList = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back.contacts, vec![contact]);
    }

    #[test]
    fn the_call_audio_test_has_its_own_names() {
        // A test never shares a stream op, a message or a capability with a call's sound.
        let ops = [calls::OP_DOWNLINK, calls::OP_UPLINK, calls::OP_TEST_DOWNLINK, calls::OP_TEST_UPLINK];
        assert!(ops.iter().enumerate().all(|(i, a)| ops.iter().skip(i + 1).all(|b| a != b)));
        assert_ne!(calls::AUDIO_TEST, calls::AUDIO);
        assert!(types::CALL_AUDIO_TEST_START.starts_with("call.audio."));
        assert!(types::CALL_AUDIO_TEST_STOP.starts_with("call.audio."));
        assert_ne!(types::CALL_AUDIO_TEST_START, types::CALL_AUDIO_START);
    }

    #[test]
    fn gallery_messages_round_trip_and_hide_private_fields() {
        let album = PhotoAlbum {
            id: "b1".into(),
            name: "Private Vacation".into(),
            count: 12,
            cover: Some("p1".into()),
        };
        assert!(!format!("{album:?}").contains("Vacation"));
        let env = Envelope::new(types::PHOTOS_ALBUMS_LIST, &PhotoAlbumsList { albums: vec![album.clone()] })
            .unwrap();
        let back: PhotoAlbumsList = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back.albums, vec![album]);

        let item = PhotoItem {
            id: "p1".into(),
            name: "secret_photo.jpg".into(),
            date: 1_790_000_000_000,
            size: 2048,
            width: 1920,
            height: 1080,
            duration: Some(5000),
            album: Some("b1".into()),
        };
        assert!(!format!("{item:?}").contains("secret_photo"));
        let env = Envelope::new(types::PHOTOS_ITEMS, &PhotoItems { items: vec![item.clone()] }).unwrap();
        let back: PhotoItems = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back.items, vec![item]);

        let thumb = PhotoThumb { id: "p1".into(), data: vec![0xff, 0xd8, 0xff] };
        let env = Envelope::new(types::PHOTOS_THUMBS_LIST, &PhotoThumbsList { thumbs: vec![thumb.clone()] })
            .unwrap();
        let back: PhotoThumbsList = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back.thumbs, vec![thumb]);

        let single = PhotoGet { id: "p1".into(), ..Default::default() };
        assert_eq!(single.requested_ids(), vec!["p1".to_owned()]);
        let multi = PhotoGet { ids: vec!["p1".into(), "p2".into()], ..Default::default() };
        assert_eq!(multi.requested_ids(), vec!["p1".to_owned(), "p2".to_owned()]);
    }

    #[test]
    fn photo_get_says_what_the_pc_shows_and_old_apps_still_read_it() {
        let to_view =
            PhotoGet { id: "p1".into(), shows: vec!["jpg".into(), "png".into()], ..Default::default() };
        let env = Envelope::new(types::PHOTOS_GET, &to_view).unwrap();
        let back: PhotoGet = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back, to_view);

        // A phone from before 0.1.6 reads it as it always did, and sends the file as it is.
        #[derive(Debug, Deserialize)]
        struct Before {
            #[serde(default)]
            id: String,
            #[serde(default)]
            ids: Vec<String>,
        }
        let old: Before = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!((old.id.as_str(), old.ids.len()), ("p1", 0));

        // An older PC's request has no list: the files as they are.
        #[derive(Serialize)]
        struct OldGet {
            id: String,
        }
        let env = Envelope::new(types::PHOTOS_GET, &OldGet { id: "p1".into() }).unwrap();
        let back: PhotoGet = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert!(back.shows.is_empty() && back.shown_formats().is_empty());
        // Asked to be kept, the request is the same bytes it always was.
        let to_keep = PhotoGet { id: "p1".into(), ..Default::default() };
        assert_eq!(
            Envelope::new(types::PHOTOS_GET, &to_keep).unwrap().body_value().unwrap(),
            Envelope::new(types::PHOTOS_GET, &OldGet { id: "p1".into() }).unwrap().body_value().unwrap()
        );

        let messy = PhotoGet {
            shows: vec![
                " .JPG ".into(),
                "jpg".into(),
                "".into(),
                "../x".into(),
                "a".repeat(17),
                "Png".into(),
            ],
            ..Default::default()
        };
        assert_eq!(messy.shown_formats(), ["jpg", "png"]);
        let many = PhotoGet { shows: (0..100).map(|i| format!("f{i}")).collect(), ..Default::default() };
        assert_eq!(many.shown_formats().len(), photos::MAX_SHOWS);
    }

    #[test]
    fn remote_input_validates_and_round_trips() {
        // Datagram round-trip for move, scroll, and laser.
        let mv = RemoteInput::Move { dx: 12.5, dy: -8.0 };
        assert!(mv.is_valid() && mv.is_datagram_allowed() && !mv.is_control_allowed());
        let dgram = mv.to_datagram();
        assert_eq!(dgram[0], remote::DATAGRAM_TAG);
        assert_eq!(RemoteInput::from_datagram(&dgram).unwrap(), mv);

        let laser = RemoteInput::Laser { on: true, x: 0.25, y: 0.75 };
        assert_eq!(RemoteInput::from_datagram(&laser.to_datagram()).unwrap(), laser);
        let laser_off = RemoteInput::Laser { on: false, x: 0.0, y: 0.0 };
        assert_eq!(RemoteInput::from_datagram(&laser_off.to_datagram()).unwrap(), laser_off);

        // A controller travels both ways; unplugging it only reliably.
        let pad = RemoteInput::Pad {
            pad: PadState {
                buttons: PadState::A | PadState::LB,
                lt: 255,
                rt: 0,
                lx: -32768,
                ly: 32767,
                rx: 5,
                ry: -5,
            },
        };
        assert!(pad.is_valid() && pad.is_datagram_allowed() && pad.is_control_allowed());
        assert_eq!(RemoteInput::from_datagram(&pad.to_datagram()).unwrap(), pad);
        assert!(RemoteInput::from_datagram(&RemoteInput::PadOff.to_datagram()).is_err());
        let env = Envelope::new(types::REMOTE_INPUT, &RemoteInput::PadOff).unwrap();
        assert_eq!(env.body::<RemoteInput>().unwrap(), RemoteInput::PadOff);
        // Bit 0x0800 isn't a button.
        assert!(!RemoteInput::Pad { pad: PadState { buttons: 0x0800, ..PadState::default() } }.is_valid());

        // Button or key in a datagram is rejected.
        let click = RemoteInput::Button { button: MouseButton::Left, action: ButtonAction::Click };
        assert!(click.is_valid() && click.is_control_allowed() && !click.is_datagram_allowed());
        assert!(RemoteInput::from_datagram(&click.to_datagram()).is_err());
        // An empty datagram is malformed, not too large.
        assert!(matches!(
            RemoteInput::from_datagram(&[remote::DATAGRAM_TAG]),
            Err(crate::ProtocolError::BadMessage(_))
        ));
        assert!(matches!(
            RemoteInput::from_datagram(&[remote::DATAGRAM_TAG; remote::MAX_DATAGRAM_BYTES + 2]),
            Err(crate::ProtocolError::FrameTooLarge(_))
        ));

        // Bounds checks.
        assert!(!RemoteInput::Move { dx: 5000.0, dy: 0.0 }.is_valid());
        assert!(!RemoteInput::Move { dx: f32::NAN, dy: 0.0 }.is_valid());
        assert!(!RemoteInput::Scroll { dx: 0.0, dy: 250.0 }.is_valid());
        assert!(!RemoteInput::Laser { on: true, x: 1.2, y: 0.5 }.is_valid());
        assert!(!RemoteInput::Laser { on: true, x: -0.1, y: 0.5 }.is_valid());

        // Text and keys.
        let text = RemoteInput::Text { text: "Hello 🐝 नमस्ते".into() };
        assert!(text.is_valid());
        assert!(!format!("{text:?}").contains("Hello"));
        assert!(!RemoteInput::Text { text: String::new() }.is_valid());
        assert!(!RemoteInput::Text { text: "bad\nnewline".into() }.is_valid());
        assert!(!RemoteInput::Text { text: "x".repeat(remote::MAX_TEXT_BYTES + 1) }.is_valid());

        for k in remote_keys::NAMED {
            assert!(RemoteInput::Key { key: (*k).into(), mods: vec![] }.is_valid(), "{k}");
        }
        for s in remote_keys::SHORTCUTS {
            assert!(RemoteInput::Key { key: (*s).into(), mods: vec![] }.is_valid(), "{s}");
            assert!(!RemoteInput::Key { key: (*s).into(), mods: vec![KeyMod::Ctrl] }.is_valid(), "{s}");
        }
        assert!(RemoteInput::Key { key: "c".into(), mods: vec![KeyMod::Ctrl] }.is_valid());
        assert!(RemoteInput::Key { key: "z".into(), mods: vec![KeyMod::Ctrl, KeyMod::Shift] }.is_valid());
        assert!(
            !RemoteInput::Key { key: "c".into(), mods: vec![] }.is_valid(),
            "unmodified letter uses Text"
        );
        assert!(!RemoteInput::Key { key: "c".into(), mods: vec![KeyMod::Ctrl, KeyMod::Ctrl] }.is_valid());
        assert!(!RemoteInput::Key { key: "f13".into(), mods: vec![] }.is_valid());
        assert!(!RemoteInput::Key { key: "power".into(), mods: vec![] }.is_valid());

        // Slide round-trip on the control stream.
        let slide = RemoteInput::Slide { action: SlideAction::Next };
        let env = Envelope::new(types::REMOTE_INPUT, &slide).unwrap();
        assert_eq!(env.body::<RemoteInput>().unwrap(), slide);
    }

    #[test]
    fn phone_toggles_location_is_compatible_both_ways() {
        // What an app from before location was shared reads and writes (#746).
        #[derive(Debug, PartialEq, Serialize, Deserialize)]
        struct Older {
            dnd: bool,
            ringer: String,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            flashlight: Option<bool>,
            volume: u8,
            brightness: u8,
            wifi: bool,
            bluetooth: bool,
        }
        let newer = PhoneToggles {
            dnd: true,
            ringer: ringer_modes::VIBRATE.into(),
            flashlight: None,
            volume: 30,
            brightness: 80,
            wifi: false,
            bluetooth: true,
            location: Some(true),
        };
        // An older PC reads a newer phone's state, location left aside.
        let env = Envelope::new(types::PHONE_TOGGLES, &newer).unwrap();
        let old: Older = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(
            (old.dnd, old.ringer.as_str(), old.volume, old.wifi, old.bluetooth),
            (true, "vibrate", 30, false, true)
        );
        // A newer PC reads an older phone's state: location unknown, not off.
        let older = Older {
            dnd: false,
            ringer: ringer_modes::RING.into(),
            flashlight: Some(false),
            volume: 10,
            brightness: 20,
            wifi: true,
            bluetooth: false,
        };
        let env = Envelope::new(types::PHONE_TOGGLES, &older).unwrap();
        let read: PhoneToggles = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(read.location, None);
        assert_eq!(read.flashlight, Some(false));
        // And a phone that doesn't share it leaves it off the wire.
        let without = PhoneToggles { location: None, ..newer };
        let env = Envelope::new(types::PHONE_TOGGLES, &without).unwrap();
        assert!(!format!("{:?}", env.body_value().unwrap()).contains("location"));
        assert_eq!(Envelope::from_cbor(&env.to_cbor()).unwrap().body::<PhoneToggles>().unwrap(), without);
    }

    #[test]
    fn phone_toggles_validate_and_round_trip() {
        let state = PhoneToggles {
            dnd: false,
            ringer: ringer_modes::RING.into(),
            flashlight: Some(true),
            volume: 65,
            brightness: 50,
            wifi: true,
            bluetooth: true,
            location: Some(false),
        };
        assert!(state.is_valid());
        let env = Envelope::new(types::PHONE_TOGGLES, &state).unwrap();
        let back: PhoneToggles = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back, state);

        // Without flash hardware, `flashlight` is omitted on the wire.
        let no_flash = PhoneToggles { flashlight: None, ..state.clone() };
        let env = Envelope::new(types::PHONE_TOGGLES, &no_flash).unwrap();
        assert!(!format!("{:?}", env.body_value().unwrap()).contains("flashlight"));
        let back: PhoneToggles = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back, no_flash);

        // Invalid ringer mode is rejected; out-of-range volume/brightness clamp in sanitized().
        assert!(!PhoneToggles { ringer: "loud".into(), ..state.clone() }.is_valid());
        assert_eq!(PhoneToggles { ringer: "loud".into(), ..state.clone() }.sanitized(), None);
        assert!(!PhoneToggles { volume: 120, ..state.clone() }.is_valid());
        assert_eq!(PhoneToggles { volume: 120, brightness: 200, ..state }.sanitized().unwrap().volume, 100);

        // `phone.toggle.set` validation for every toggle ID and value kind.
        for id in [
            toggle_ids::DND,
            toggle_ids::FLASHLIGHT,
            toggle_ids::WIFI,
            toggle_ids::BLUETOOTH,
            toggle_ids::LOCATION,
        ] {
            let set = PhoneToggleSet { id: id.into(), value: PhoneToggleValue::Bool(true) };
            assert!(set.is_valid(), "{id}");
            let env = Envelope::new(types::PHONE_TOGGLE_SET, &set).unwrap();
            assert_eq!(Envelope::from_cbor(&env.to_cbor()).unwrap().body::<PhoneToggleSet>().unwrap(), set);
            assert!(!PhoneToggleSet { id: id.into(), value: PhoneToggleValue::Level(1) }.is_valid());
            assert!(!PhoneToggleSet { id: id.into(), value: PhoneToggleValue::Mode("on".into()) }.is_valid());
        }
        for id in [toggle_ids::VOLUME, toggle_ids::BRIGHTNESS] {
            for level in [0, 50, 100] {
                let set = PhoneToggleSet { id: id.into(), value: PhoneToggleValue::Level(level) };
                assert!(set.is_valid());
                let env = Envelope::new(types::PHONE_TOGGLE_SET, &set).unwrap();
                assert_eq!(
                    Envelope::from_cbor(&env.to_cbor()).unwrap().body::<PhoneToggleSet>().unwrap(),
                    set
                );
            }
            assert!(!PhoneToggleSet { id: id.into(), value: PhoneToggleValue::Level(101) }.is_valid());
            assert!(!PhoneToggleSet { id: id.into(), value: PhoneToggleValue::Bool(true) }.is_valid());
        }
        for mode in [ringer_modes::RING, ringer_modes::VIBRATE, ringer_modes::SILENT] {
            let set =
                PhoneToggleSet { id: toggle_ids::RINGER.into(), value: PhoneToggleValue::Mode(mode.into()) };
            assert!(set.is_valid());
            let env = Envelope::new(types::PHONE_TOGGLE_SET, &set).unwrap();
            assert_eq!(Envelope::from_cbor(&env.to_cbor()).unwrap().body::<PhoneToggleSet>().unwrap(), set);
        }
        assert!(
            !PhoneToggleSet { id: toggle_ids::RINGER.into(), value: PhoneToggleValue::Mode("mute".into()) }
                .is_valid()
        );
        assert!(!PhoneToggleSet { id: "airplane".into(), value: PhoneToggleValue::Bool(true) }.is_valid());
    }

    #[test]
    fn magic_packet_has_sync_header_and_sixteen_mac_copies() {
        let mac = parse_mac("00-00-5E-00-53-01").unwrap();
        assert_eq!(mac, [0x00, 0x00, 0x5e, 0x00, 0x53, 0x01]);
        assert_eq!(format_mac(&mac), "00:00:5e:00:53:01");
        let pkt = magic_packet(&mac);
        assert_eq!(pkt.len(), 102);
        assert_eq!(&pkt[..6], &[0xff; 6]);
        for i in 0..16 {
            assert_eq!(&pkt[6 + i * 6..12 + i * 6], &mac);
        }
    }

    #[test]
    fn ipv4_broadcast_from_ip_and_prefix() {
        use std::net::Ipv4Addr;
        assert_eq!(ipv4_broadcast(Ipv4Addr::new(192, 168, 1, 42), 24), Some(Ipv4Addr::new(192, 168, 1, 255)));
        assert_eq!(ipv4_broadcast(Ipv4Addr::new(10, 0, 12, 5), 16), Some(Ipv4Addr::new(10, 0, 255, 255)));
        assert_eq!(ipv4_broadcast(Ipv4Addr::new(172, 16, 5, 10), 20), Some(Ipv4Addr::new(172, 16, 15, 255)));
        assert_eq!(ipv4_broadcast(Ipv4Addr::new(192, 168, 10, 1), 30), Some(Ipv4Addr::new(192, 168, 10, 3)));
        // Invalid prefix lengths or non-routable LAN addresses.
        assert_eq!(ipv4_broadcast(Ipv4Addr::new(192, 168, 1, 42), 0), None);
        assert_eq!(ipv4_broadcast(Ipv4Addr::new(192, 168, 1, 42), 31), None);
        assert_eq!(ipv4_broadcast(Ipv4Addr::new(192, 168, 1, 42), 32), None);
        assert_eq!(ipv4_broadcast(Ipv4Addr::UNSPECIFIED, 24), None);
        assert_eq!(ipv4_broadcast(Ipv4Addr::LOCALHOST, 8), None);
        assert_eq!(ipv4_broadcast(Ipv4Addr::new(169, 254, 10, 20), 16), None);
        assert_eq!(ipv4_broadcast(Ipv4Addr::new(224, 0, 0, 1), 24), None);
        assert_eq!(ipv4_broadcast(Ipv4Addr::BROADCAST, 24), None);
    }

    #[test]
    fn wake_info_validates_sanitizes_and_round_trips() {
        let info = PcWakeInfo {
            macs: vec!["00:00:5e:00:53:01".into(), "00:00:5e:00:53:02".into()],
            broadcasts: vec!["192.168.1.255".into()],
        };
        assert!(info.is_valid());
        let debug = format!("{info:?}");
        assert!(!debug.contains("38:a7") && !debug.contains("192.168"), "{debug}");

        let env = Envelope::new(types::PC_WAKE_INFO, &info).unwrap();
        let back: PcWakeInfo = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back, info);

        let stored = info.to_storage_string();
        assert_eq!(PcWakeInfo::from_storage_str(&stored), Some(info.clone()));
        assert_eq!(PcWakeInfo::from_storage_str(""), None);

        // Empty wake_info (sent when pc_actions is turned off) is valid on the wire.
        let empty = PcWakeInfo::default();
        assert!(empty.is_valid());
        assert_eq!(empty.to_storage_string(), "");

        // Invalid MACs and broadcast addresses are rejected by is_valid and stripped by sanitized.
        for bad_mac in [
            "",
            "00:00:00:00:00:00",
            "ff:ff:ff:ff:ff:ff",
            "FF-FF-FF-FF-FF-FF",
            "00:00:5e:00:53",
            "00:00:5e:00:53:01:00",
            "00:00:5e:00:53:zz",
        ] {
            assert!(!PcWakeInfo { macs: vec![bad_mac.into()], broadcasts: vec![] }.is_valid(), "{bad_mac}");
        }
        for bad_ip in ["", "0.0.0.0", "127.0.0.1", "169.254.1.255", "224.0.0.251", "not-an-ip"] {
            assert!(
                !PcWakeInfo { macs: vec!["00:00:5e:00:53:01".into()], broadcasts: vec![bad_ip.into()] }
                    .is_valid(),
                "{bad_ip}"
            );
        }

        let messy = PcWakeInfo {
            macs: vec!["00-00-5E-00-53-01".into(), "00:00:5e:00:53:01".into(), "00:00:00:00:00:00".into()],
            broadcasts: vec!["192.168.1.255".into(), "192.168.1.255".into(), "127.0.0.1".into()],
        }
        .sanitized();
        assert_eq!(messy.macs, vec!["00:00:5e:00:53:01"]);
        assert_eq!(messy.broadcasts, vec!["192.168.1.255"]);
    }

    #[test]
    fn deck_tile_pictures_are_small_square_pngs_named_by_hex_ids() {
        let png = |w: u32, h: u32, len: usize| {
            let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
            bytes.extend_from_slice(&w.to_be_bytes());
            bytes.extend_from_slice(&h.to_be_bytes());
            bytes.resize(len, 0);
            bytes
        };
        assert!(deck_image::is_valid_png(&png(192, 192, 4000)));
        assert!(deck_image::is_valid_png(&png(256, 128, 4000)));
        assert!(!deck_image::is_valid_png(&png(257, 192, 4000)), "too wide");
        assert!(!deck_image::is_valid_png(&png(0, 192, 4000)));
        assert!(!deck_image::is_valid_png(&png(192, 192, deck_image::MAX_BYTES + 1)), "too big");
        assert!(!deck_image::is_valid_png(b"GIF89a not a png at all, but long enough"));

        assert!(deck_image::is_valid_id("0123456789abcdef0123456789abcdef"));
        assert!(!deck_image::is_valid_id("0123456789ABCDEF0123456789ABCDEF"));
        assert!(!deck_image::is_valid_id("../../etc/passwd0123456789abcdef"));
        assert!(DeckImageGet { id: "0123456789abcdef0123456789abcdef".into() }.is_valid());

        let image = DeckImage { id: "0123456789abcdef0123456789abcdef".into(), png: png(64, 64, 100) };
        let env = Envelope::new(types::DECK_IMAGE_DATA, &image).unwrap();
        let back: DeckImage = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back, image);
        assert!(!format!("{image:?}").contains("PNG"), "never prints the picture");
    }

    #[test]
    fn deck_layout_state_and_press_validate_sanitize_and_round_trip() {
        let layout = DeckLayout::default_layout();
        assert!(layout.is_valid());
        assert_eq!(layout.pages.len(), 1);
        assert!(layout.tile("play_pause").is_some());
        assert!(layout.tile("mic_mute").is_some());
        assert!(layout.tile("lock_pc").is_some());
        assert!(layout.tile("screenshot").is_some());
        assert!(layout.tile("show_desktop").is_some());

        // Debug output hides user labels and page names.
        let dbg = format!("{layout:?}");
        assert!(!dbg.contains("Play / pause") && !dbg.contains("Main"), "{dbg}");

        let env = Envelope::new(types::DECK_LAYOUT, &layout).unwrap();
        let back: DeckLayout = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back, layout);

        // Duplicate tile IDs across pages are invalid and deduplicated by sanitized().
        let dup_tile = layout.pages[0].tiles[0].clone();
        let with_dup = DeckLayout {
            pages: vec![
                layout.pages[0].clone(),
                DeckPage { id: "page2".into(), name: "Second".into(), tiles: vec![dup_tile] },
            ],
        };
        assert!(!with_dup.is_valid());
        let clean = with_dup.sanitized().unwrap();
        assert!(clean.is_valid());
        assert!(clean.pages[1].tiles.is_empty());

        // Unknown icon/color fall back to the action kind's default in sanitized().
        let fallback = DeckTile {
            id: "cmd1".into(),
            label: "  Build\nnow  ".into(),
            icon: "unknown_icon".into(),
            color: "unknown_color".into(),
            kind: deck_kinds::RUN_COMMAND.into(),
            needs_commands: false,
            image: Some("not-an-image-id".into()),
        }
        .sanitized()
        .unwrap();
        assert_eq!(fallback.image, None, "an image ID that can't be fetched is dropped");
        assert_eq!(fallback.label, "Buildnow");
        assert_eq!(fallback.icon, deck_icons::TERMINAL);
        assert_eq!(fallback.color, deck_colors::CORAL);

        // Empty pages list is rejected.
        assert!(!DeckLayout { pages: vec![] }.is_valid());
        assert_eq!(DeckLayout { pages: vec![] }.sanitized(), None);

        // Live state round-trip and status formatting.
        let state = DeckState {
            playing: true,
            volume: 72,
            muted: false,
            mic_muted: Some(true),
            output_devices: vec![
                AudioOutputDevice {
                    id: "out:speakers".into(),
                    name: "Speakers (Realtek Audio)".into(),
                    is_default: true,
                },
                AudioOutputDevice {
                    id: "out:headphones".into(),
                    name: "Headphones".into(),
                    is_default: false,
                },
            ],
            toggles_on: vec!["mon".into()],
            wifi: None,
            bluetooth: None,
            locked: Some(false),
        };
        assert!(state.is_valid());
        assert_eq!(state.default_output_name(), Some("Speakers (Realtek Audio)"));
        assert!(!format!("{:?}", state.output_devices[0]).contains("Realtek"));
        assert_eq!(state.tile_status(deck_kinds::MEDIA_PLAY_PAUSE).as_deref(), Some("Playing"));
        assert_eq!(state.tile_status(deck_kinds::VOLUME_UP).as_deref(), Some("72%"));
        assert_eq!(state.tile_status(deck_kinds::MIC_MUTE).as_deref(), Some("Muted"));
        assert_eq!(state.tile_status(deck_kinds::LOCK_PC), None);
        let env = Envelope::new(types::DECK_STATE, &state).unwrap();
        let back: DeckState = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back, state);

        // Lock state is optional on the wire: older PCs omit it and deserialize as None.
        let locked_state = DeckState { locked: Some(true), ..DeckState::default() };
        let env = Envelope::new(types::DECK_STATE, &locked_state).unwrap();
        let back: DeckState = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back.locked, Some(true));
        let omitted = Envelope::new(types::DECK_STATE, &DeckState::default()).unwrap();
        let back_default: DeckState = Envelope::from_cbor(&omitted.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back_default.locked, None);

        // PC audio set validation and round-trip.
        let audio_set = PcAudioSet { volume: Some(65), muted: Some(false), output: None, keys: false };
        assert!(audio_set.is_valid());
        let env = Envelope::new(types::PC_AUDIO_SET, &audio_set).unwrap();
        assert_eq!(Envelope::from_cbor(&env.to_cbor()).unwrap().body::<PcAudioSet>().unwrap(), audio_set);
        // The volume buttons' flag goes over the wire, and only when set: a PC
        // from before it reads the same level.
        let from_keys = PcAudioSet { keys: true, ..audio_set.clone() };
        let env = Envelope::new(types::PC_AUDIO_SET, &from_keys).unwrap();
        assert_eq!(Envelope::from_cbor(&env.to_cbor()).unwrap().body::<PcAudioSet>().unwrap(), from_keys);
        #[derive(Deserialize)]
        struct BeforeKeys {
            volume: Option<u8>,
        }
        assert_eq!(
            Envelope::from_cbor(&env.to_cbor()).unwrap().body::<BeforeKeys>().unwrap().volume,
            Some(65)
        );
        let env = Envelope::new(types::PC_AUDIO_SET, &audio_set).unwrap();
        assert!(!env.to_cbor().windows(4).any(|w| w == b"keys"), "left out unless set");
        assert!(!PcAudioSet::default().is_valid());
        assert!(!PcAudioSet { volume: Some(101), ..Default::default() }.is_valid());
        assert!(PcAudioSet { volume: Some(201), ..Default::default() }.is_valid());
        assert!(!PcAudioSet { volume: Some(201), muted: Some(true), ..Default::default() }.is_valid());
        assert!(
            !PcAudioSet { volume: Some(200), output: Some("headphones".into()), ..Default::default() }
                .is_valid()
        );

        // Switching the output: an ID on its own is enough, and goes over the wire.
        let switch =
            PcAudioSet { output: Some("{0.0.0.00000000}.{headphones}".into()), ..Default::default() };
        assert!(switch.is_valid());
        let env = Envelope::new(types::PC_AUDIO_SET, &switch).unwrap();
        assert_eq!(Envelope::from_cbor(&env.to_cbor()).unwrap().body::<PcAudioSet>().unwrap(), switch);
        assert!(!format!("{switch:?}").contains("headphones"), "the device ID stays out of logs");
        for bad in [String::new(), "  ".into(), "a\nb".into(), "x".repeat(deck::MAX_DEVICE_ID_BYTES + 1)] {
            assert!(!PcAudioSet { output: Some(bad), ..Default::default() }.is_valid());
        }

        // Press validation.
        let press = DeckPress { tile: "play_pause".into() };
        assert!(press.is_valid());
        let env = Envelope::new(types::DECK_PRESS, &press).unwrap();
        assert_eq!(Envelope::from_cbor(&env.to_cbor()).unwrap().body::<DeckPress>().unwrap(), press);
        assert!(!DeckPress { tile: String::new() }.is_valid());
        assert!(!DeckPress { tile: "bad tile!".into() }.is_valid());
    }

    #[test]
    fn storage_paths_and_messages_validate_and_round_trip() {
        assert!(is_valid_storage_dir_path(""));
        assert!(!is_valid_storage_path(""));
        for good in ["DCIM", "DCIM/Camera/IMG_001.jpg", "Download/Report (2026) ✓.pdf", ".hidden/file.txt"]
        {
            assert!(is_valid_storage_path(good), "{good}");
            assert!(is_valid_storage_dir_path(good), "{good}");
        }
        for bad in [
            "/",
            "/DCIM",
            "DCIM/",
            "DCIM//Camera",
            ".",
            "..",
            "../etc/passwd",
            "DCIM/../secret",
            "DCIM/.",
            "DCIM\\Camera",
            "C:\\Windows",
            "bad\0name",
            "bad\nname",
        ] {
            assert!(!is_valid_storage_path(bad), "{bad}");
            assert!(!is_valid_storage_dir_path(bad), "{bad}");
        }
        let deep = vec!["a"; storage::MAX_SEGMENTS + 1].join("/");
        assert!(!is_valid_storage_path(&deep));
        let long_seg = "x".repeat(storage::MAX_NAME_BYTES + 1);
        assert!(!is_valid_storage_path(&long_seg));

        let entry = StorageEntry {
            name: "photo.jpg".into(),
            size: 123_456,
            modified: 1_750_000_000_000,
            is_dir: false,
        };
        assert!(entry.is_valid());
        assert!(!format!("{entry:?}").contains("photo.jpg"));
        let dir_entry =
            StorageEntry { name: "DCIM".into(), size: 999, modified: -5, is_dir: true }.sanitized().unwrap();
        assert_eq!(dir_entry.size, 0);
        assert_eq!(dir_entry.modified, 0);

        let entries = StorageEntries { entries: vec![entry, dir_entry], more: false };
        let env = Envelope::new(types::STORAGE_ENTRIES, &entries).unwrap();
        let back: StorageEntries = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back, entries);

        let read = StorageRead { path: "DCIM/photo.jpg".into(), offset: 4096, length: Some(65536) };
        assert!(read.is_valid());
        assert!(!format!("{read:?}").contains("photo.jpg"));
        let env = Envelope::new(types::STORAGE_READ, &read).unwrap();
        assert_eq!(Envelope::from_cbor(&env.to_cbor()).unwrap().body::<StorageRead>().unwrap(), read);

        let write = StorageWriteOffer {
            id: "up-1".into(),
            path: "Download/notes.txt".into(),
            size: 512,
            modified: Some(1_750_000_000_000),
            blake3: None,
        };
        assert!(write.is_valid());
        assert!(!format!("{write:?}").contains("notes.txt"));
        let env = Envelope::new(types::STORAGE_WRITE, &write).unwrap();
        assert_eq!(Envelope::from_cbor(&env.to_cbor()).unwrap().body::<StorageWriteOffer>().unwrap(), write);

        // A write's answer says whether its date is the file's own. Peers
        // before 0.1.6 leave that out, and read the new answer as before.
        #[derive(Debug, PartialEq, Serialize, Deserialize)]
        struct Before016 {
            size: u64,
            modified: i64,
        }
        let done = StorageWriteDone { size: 512, modified: 1_750_000_000_000, actual: true };
        let env =
            Envelope::from_cbor(&Envelope::new(types::STORAGE_WRITE_DONE, &done).unwrap().to_cbor()).unwrap();
        assert_eq!(env.body::<StorageWriteDone>().unwrap(), done);
        assert_eq!(env.body::<Before016>().unwrap(), Before016 { size: 512, modified: 1_750_000_000_000 });
        let old = Before016 { size: 512, modified: 1_750_000_000_000 };
        let env =
            Envelope::from_cbor(&Envelope::new(types::STORAGE_WRITE_DONE, &old).unwrap().to_cbor()).unwrap();
        assert!(!env.body::<StorageWriteDone>().unwrap().actual);

        let rename = StorageRename { from: "a.txt".into(), to: "b.txt".into(), replace: false };
        assert!(rename.is_valid());
        assert!(!StorageRename { from: "a.txt".into(), to: "a.txt".into(), replace: true }.is_valid());
        // A rename from before `replace` reads as one that never replaces, and
        // one that doesn't replace looks the same as before on the wire.
        #[derive(Serialize, Deserialize, PartialEq, Debug)]
        struct Before017 {
            from: String,
            to: String,
        }
        let old = Before017 { from: "a.txt".into(), to: "b.txt".into() };
        let env =
            Envelope::from_cbor(&Envelope::new(types::STORAGE_RENAME, &old).unwrap().to_cbor()).unwrap();
        assert_eq!(env.body::<StorageRename>().unwrap(), rename);
        let env =
            Envelope::from_cbor(&Envelope::new(types::STORAGE_RENAME, &rename).unwrap().to_cbor()).unwrap();
        assert_eq!(env.body::<Before017>().unwrap(), old);
        let replacing = StorageRename { replace: true, ..rename };
        let env = Envelope::from_cbor(&Envelope::new(types::STORAGE_RENAME, &replacing).unwrap().to_cbor())
            .unwrap();
        assert!(env.body::<StorageRename>().unwrap().replace);
    }

    #[test]
    fn play_on_phone_messages_validate() {
        let offer = MediaWatch { player: "Chrome".into(), title: Some("A video".into()), file: None };
        assert!(offer.is_valid());
        assert!(!MediaWatch { player: String::new(), title: None, file: None }.is_valid());
        assert!(!MediaWatch { player: "p".repeat(257), title: None, file: None }.is_valid());
        assert!(!MediaWatch { player: "Chrome".into(), title: Some("t".repeat(257)), file: None }.is_valid());

        // A file offer: a plain name and a size; it goes over the wire as is.
        let file = WatchFile { name: "Holiday.mp4".into(), size: 1_000, position: 61_500 };
        let with_file = MediaWatch { player: "vlc.exe".into(), title: None, file: Some(file.clone()) };
        assert!(with_file.is_valid());
        let env = Envelope::new(types::MEDIA_WATCH, &with_file).unwrap();
        assert_eq!(Envelope::from_cbor(&env.to_cbor()).unwrap().body::<MediaWatch>().unwrap(), with_file);
        for bad in [
            WatchFile { name: String::new(), ..file.clone() },
            WatchFile { name: "a/b.mp4".into(), ..file.clone() },
            WatchFile { name: "a\\b.mp4".into(), ..file.clone() },
            WatchFile { size: 0, ..file.clone() },
        ] {
            assert!(!MediaWatch { file: Some(bad.clone()), ..with_file.clone() }.is_valid(), "{bad:?}");
        }

        let screen = MirrorStart {
            max_size: 1280,
            fps: 30,
            bitrate: 4_000_000,
            audio: true,
            session: mirror::SCREEN,
            app: None,
            stay_awake: false,
            screen_off: false,
            watch: Some("Chrome".into()),
            sound_only: false,
            display: None,
            app_user: None,
            window: None,
            no_prompt: false,
            notification_key: None,
            camera: false,
        };
        assert!(screen.is_valid());
        // The PC's webcam: its screen session, view only, nothing else asked.
        let camera = MirrorStart { audio: false, watch: None, camera: true, ..screen.clone() };
        assert!(camera.is_valid());
        let env = Envelope::new(types::MIRROR_START, &camera).unwrap();
        assert!(Envelope::from_cbor(&env.to_cbor()).unwrap().body::<MirrorStart>().unwrap().camera);
        let plain =
            Envelope::new(types::MIRROR_START, &MirrorStart { camera: false, ..camera.clone() }).unwrap();
        assert!(!plain.to_cbor().windows(6).any(|w| w == b"camera"), "left out unless asked");
        assert!(!MirrorStart { audio: true, ..camera.clone() }.is_valid(), "no sound with it");
        assert!(!MirrorStart { watch: Some("Chrome".into()), ..camera.clone() }.is_valid());
        assert!(!MirrorStart { window: Some("1".into()), ..camera.clone() }.is_valid());
        assert!(!MirrorStart { display: Some(1), ..camera.clone() }.is_valid());
        assert!(!MirrorStart { session: 3, ..camera.clone() }.is_valid());
        assert!(!MirrorStart { session: 3, app: Some("com.example.app".into()), ..camera }.is_valid());
        // Watching is of the PC's screen session only, never with an app.
        assert!(!MirrorStart { session: 3, ..screen.clone() }.is_valid());
        assert!(
            !MirrorStart { session: 3, app: Some("com.example.app".into()), ..screen.clone() }.is_valid()
        );
        assert!(!MirrorStart { app_user: Some(10), ..screen.clone() }.is_valid());
        assert!(
            !MirrorStart { notification_key: Some("0|com.example.app|1|null|1000".into()), ..screen.clone() }
                .is_valid()
        );
        assert!(!MirrorStart { watch: Some(String::new()), ..screen.clone() }.is_valid());
        // Older PCs and phones leave it out.
        let plain = MirrorStart { watch: None, ..screen };
        // A screen of the PC to view travels as `display`; older PCs ignore it.
        let on_second = MirrorStart { display: Some(1), ..plain.clone() };
        assert!(on_second.is_valid());
        let env = crate::Envelope::new(types::MIRROR_START, &on_second).unwrap();
        assert_eq!(env.body::<MirrorStart>().unwrap().display, Some(1));
        // Secondary/cloned Android user profiles require a valid app and non-zero user id.
        let cloned_app = MirrorStart {
            session: 2,
            app: Some("com.example.chat".into()),
            app_user: Some(999),
            ..plain.clone()
        };
        assert!(cloned_app.is_valid());
        assert!(
            !MirrorStart { app_user: Some(0), ..cloned_app.clone() }.is_valid(),
            "main user 0 travels as None"
        );
        assert!(
            !MirrorStart { app_user: Some(mirror::MAX_APP_USER + 1), ..cloned_app.clone() }.is_valid(),
            "user id out of range"
        );
        let env = crate::Envelope::new(types::MIRROR_START, &cloned_app).unwrap();
        assert_eq!(env.body::<MirrorStart>().unwrap().app_user, Some(999));

        // Notification deep-link key requires an app session and respects KEY_BYTES.
        let from_notif = MirrorStart {
            session: 2,
            app: Some("com.example.chat".into()),
            notification_key: Some("0|com.example.chat|42|null|1000".into()),
            ..plain.clone()
        };
        assert!(from_notif.is_valid());
        assert!(!MirrorStart { notification_key: Some(String::new()), ..from_notif.clone() }.is_valid());
        assert!(
            !MirrorStart {
                notification_key: Some("k".repeat(notify_limits::KEY_BYTES + 1)),
                ..from_notif.clone()
            }
            .is_valid()
        );
        let env = crate::Envelope::new(types::MIRROR_START, &from_notif).unwrap();
        assert_eq!(
            env.body::<MirrorStart>().unwrap().notification_key.as_deref(),
            Some("0|com.example.chat|42|null|1000")
        );
        // Older peers omitting notification_key deserialize cleanly to None.
        let legacy_cbor = ciborium::Value::Map(vec![
            (ciborium::Value::Text("max_size".into()), ciborium::Value::Integer(1280.into())),
            (ciborium::Value::Text("fps".into()), ciborium::Value::Integer(30.into())),
            (ciborium::Value::Text("bitrate".into()), ciborium::Value::Integer(4_000_000.into())),
            (ciborium::Value::Text("session".into()), ciborium::Value::Integer(2.into())),
            (ciborium::Value::Text("app".into()), ciborium::Value::Text("com.example.chat".into())),
        ]);
        let mut legacy_bytes = Vec::new();
        ciborium::into_writer(&legacy_cbor, &mut legacy_bytes).unwrap();
        let decoded: MirrorStart = ciborium::from_reader(legacy_bytes.as_slice()).unwrap();
        assert_eq!(decoded.notification_key, None);
        assert!(decoded.is_valid());

        // The same for a window that's already open, which only an app window has.
        let open = MirrorOpenNotification { session: 2, key: "0|com.example.chat|42|null|1000".into() };
        assert!(open.is_valid());
        assert!(!MirrorOpenNotification { session: mirror::SCREEN, ..open.clone() }.is_valid());
        assert!(!MirrorOpenNotification { key: String::new(), ..open.clone() }.is_valid());
        assert!(
            !MirrorOpenNotification { key: "k".repeat(notify_limits::KEY_BYTES + 1), ..open.clone() }
                .is_valid()
        );
        let env = crate::Envelope::new(types::MIRROR_OPEN_NOTIFICATION, &open).unwrap();
        assert_eq!(env.body::<MirrorOpenNotification>().unwrap(), open);
        assert!(!format!("{open:?}").contains("example"), "the key stays out of logs");

        assert_eq!(app_key("com.example.chat", None), "com.example.chat");
        assert_eq!(app_key("com.example.chat", Some(0)), "com.example.chat");
        assert_eq!(app_key("com.example.chat", Some(999)), "com.example.chat.999");
        assert_eq!(parse_app_key("com.example.chat"), Some(("com.example.chat", None)));
        assert_eq!(parse_app_key("com.example.chat.999"), Some(("com.example.chat", Some(999))));
        assert_eq!(parse_app_key("com.example.chat.0"), None);
        assert_eq!(parse_app_key("com.example.chat.09"), None);
        assert_eq!(parse_app_key("not a package.999"), None);
        assert_eq!(parse_app_key("com.example.chat.100001"), None);

        let apps = PhoneApps {
            apps: vec![
                PhoneApp {
                    pkg: "com.example.chat".into(),
                    label: "Chat".into(),
                    icon: None,
                    user_id: None,
                    profile_kind: None,
                    off: false,
                    system: false,
                    removed: false,
                    no_launcher: false,
                },
                PhoneApp {
                    pkg: "com.example.chat".into(),
                    label: "Chat".into(),
                    icon: None,
                    user_id: Some(10),
                    profile_kind: Some("work".into()),
                    off: false,
                    system: false,
                    removed: false,
                    no_launcher: false,
                },
                PhoneApp {
                    pkg: "com.example.chat".into(),
                    label: "Chat".into(),
                    icon: None,
                    user_id: Some(999),
                    profile_kind: Some("clone".into()),
                    off: false,
                    system: false,
                    removed: false,
                    no_launcher: false,
                },
            ],
        };
        let env = crate::Envelope::new(types::MIRROR_APPS, &apps).unwrap();
        assert_eq!(env.body::<PhoneApps>().unwrap(), apps);

        let window = MirrorStart { window: Some("123:456:789".into()), audio: false, ..plain.clone() };
        assert!(window.is_valid());
        let env = Envelope::new(types::MIRROR_START, &window).unwrap();
        assert_eq!(env.body::<MirrorStart>().unwrap(), window);
        assert!(!MirrorStart { display: Some(1), ..window.clone() }.is_valid());
        assert!(!MirrorStart { audio: true, ..window.clone() }.is_valid());
        assert!(!MirrorStart { window: Some(String::new()), ..window }.is_valid());
        let many = MirrorDisplays {
            displays: (0..=mirror::MAX_DISPLAYS as u32)
                .map(|id| MirrorDisplay {
                    id,
                    width: 1920,
                    height: 1080,
                    primary: id == 0,
                    preview: Vec::new(),
                })
                .collect(),
            ..Default::default()
        };
        assert!(!many.is_valid(), "at most MAX_DISPLAYS");
        let mut two = MirrorDisplays { displays: many.displays[..2].to_vec(), ..Default::default() };
        assert!(two.is_valid());
        two.displays[0].preview.resize(mirror::MAX_PREVIEW_BYTES + 1, 0);
        assert!(!two.is_valid(), "preview must fit the byte limit");
        let mut windows = MirrorWindows {
            windows: vec![MirrorWindow {
                id: "123:456:789".into(),
                title: "Test window".into(),
                preview: vec![0; mirror::MAX_PREVIEW_BYTES],
            }],
            ..Default::default()
        };
        assert!(windows.is_valid(), "window previews may reach the shared limit");
        windows.windows[0].preview.push(0);
        assert!(!windows.is_valid(), "window previews share the display limit");
        let mut bytes = Vec::new();
        ciborium::into_writer(&plain, &mut bytes).unwrap();
        let back: MirrorStart = ciborium::from_reader(bytes.as_slice()).unwrap();
        assert_eq!(back, plain);
    }

    #[test]
    fn app_manage_round_trips_and_older_peers_read_it() {
        let ask = AppManage { pkg: "com.example.chat".into(), action: app_manage::CLEAR_DATA.into() };
        assert!(ask.is_valid());
        let env = Envelope::new(types::MIRROR_APP_MANAGE, &ask).unwrap();
        let back: AppManage = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back, ask);

        // A newer PC's action is still a message: the phone says UNSUPPORTED.
        let newer = AppManage { pkg: "com.example.chat".into(), action: "clear_cache".into() };
        assert!(newer.is_valid());
        assert!(!app_manage::is_action(&newer.action));
        for action in app_manage::ACTIONS {
            assert!(app_manage::is_action(action), "{action}");
            assert!(AppManage { pkg: "com.example.chat".into(), action: action.into() }.is_valid());
        }
        let long_pkg = "a.b".repeat(200);
        for pkg in ["", "chat", "com..chat", "com.example.chat;reboot", "-k com.example", long_pkg.as_str()] {
            assert!(!AppManage { pkg: pkg.into(), action: app_manage::OFF.into() }.is_valid(), "{pkg}");
        }
        let long_action = "x".repeat(33);
        for action in ["", "Off", "off now", "off;reboot", long_action.as_str()] {
            assert!(
                !AppManage { pkg: "com.example.chat".into(), action: action.into() }.is_valid(),
                "{action}"
            );
        }

        // Only opening App info and stopping an app go without the phone's switch.
        assert!(!app_manage::needs_switch(app_manage::INFO));
        assert!(!app_manage::needs_switch(app_manage::FORCE_STOP));
        for action in [app_manage::CLEAR_DATA, app_manage::OFF, app_manage::ON, "clear_cache"] {
            assert!(app_manage::needs_switch(action), "{action}");
        }

        // A request without a body (a PC before 0.1.7) asks for no turned-off apps.
        assert_eq!(Envelope::empty(types::MIRROR_APPS).body::<AppsQuery>().unwrap(), AppsQuery::default());
        let with_off = Envelope::new(types::MIRROR_APPS, &AppsQuery { off: true, all: false }).unwrap();
        assert!(Envelope::from_cbor(&with_off.to_cbor()).unwrap().body::<AppsQuery>().unwrap().off);
        // ...and an empty query stays an empty map on the wire.
        let plain = Envelope::new(types::MIRROR_APPS, &AppsQuery::default()).unwrap();
        assert_eq!(plain.body_value().unwrap(), Some(ciborium::Value::Map(Vec::new())));

        // `off` travels only when set, and an older answer reads as on.
        let on = PhoneApp {
            pkg: "com.example.chat".into(),
            label: "Chat".into(),
            icon: None,
            user_id: None,
            profile_kind: None,
            off: false,
            system: false,
            removed: false,
            no_launcher: false,
        };
        let turned_off = PhoneApp { off: true, ..on.clone() };
        let env =
            Envelope::new(types::MIRROR_APPS, &PhoneApps { apps: vec![on.clone(), turned_off.clone()] })
                .unwrap();
        let back: PhoneApps = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back.apps, vec![on.clone(), turned_off]);
        let mut bytes = Vec::new();
        ciborium::into_writer(&on, &mut bytes).unwrap();
        let fields: ciborium::Value = ciborium::from_reader(bytes.as_slice()).unwrap();
        let keys: Vec<_> = fields.as_map().unwrap().iter().filter_map(|(k, _)| k.as_text()).collect();
        for field in ["off", "system", "removed", "no_launcher"] {
            assert!(!keys.contains(&field), "{keys:?}");
        }

        // Removing and restoring (#762 phase 2) need the switch, and a phone
        // offering the full list: older phones answer them UNSUPPORTED.
        for action in app_manage::NEEDS_ALL {
            assert!(app_manage::is_action(action), "{action}");
            assert!(app_manage::needs_switch(action), "{action}");
            assert!(app_manage::needs_all(action), "{action}");
        }
        for action in [
            app_manage::INFO,
            app_manage::FORCE_STOP,
            app_manage::CLEAR_DATA,
            app_manage::OFF,
            app_manage::ON,
        ] {
            assert!(!app_manage::needs_all(action), "{action}");
        }

        // The refusals are codes a PC can tell apart, not prose.
        for code in [app_manage::SWITCH_OFF, app_manage::PROTECTED] {
            let env = Envelope::error(crate::ErrorCode::Other(code.into()), "no");
            let body: ErrorBody = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
            assert_eq!(body.code.as_str(), code);
        }
    }

    #[test]
    fn the_full_app_list_is_asked_for_and_marked_without_troubling_older_peers() {
        // Asking for every app: `all` travels only when set.
        let all = AppsQuery { all: true, ..AppsQuery::default() };
        let env = Envelope::new(types::MIRROR_APPS, &all).unwrap();
        assert_eq!(Envelope::from_cbor(&env.to_cbor()).unwrap().body::<AppsQuery>().unwrap(), all);
        let off_only = Envelope::new(types::MIRROR_APPS, &AppsQuery { off: true, all: false }).unwrap();
        let ciborium::Value::Map(fields) = off_only.body_value().unwrap().unwrap() else { panic!("a map") };
        assert_eq!(fields.len(), 1, "only `off`");

        // An app of the full list, marked, reads back as itself...
        let removed = PhoneApp {
            pkg: "com.example.bloat".into(),
            label: "Bloat".into(),
            icon: None,
            user_id: None,
            profile_kind: None,
            off: false,
            system: true,
            removed: true,
            no_launcher: true,
        };
        let env = Envelope::new(types::MIRROR_APPS, &PhoneApps { apps: vec![removed.clone()] }).unwrap();
        let back: PhoneApps = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back.apps, vec![removed.clone()]);

        // ...and a PC before it reads the same answer without the marks.
        #[derive(Deserialize)]
        struct OlderApp {
            pkg: String,
            #[allow(dead_code)]
            label: String,
            #[serde(default)]
            off: bool,
        }
        #[derive(Deserialize)]
        struct OlderApps {
            apps: Vec<OlderApp>,
        }
        let older: OlderApps = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(older.apps[0].pkg, "com.example.bloat");
        assert!(!older.apps[0].off);
    }

    #[test]
    fn webcam_messages_validate_and_round_trip() {
        let start = WebcamStart::default();
        assert!(start.is_valid());
        let env = Envelope::new(types::WEBCAM_START, &start).unwrap();
        let back: WebcamStart = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back, start);

        let front_1080 = WebcamStart {
            camera: webcam::CAMERA_FRONT.into(),
            width: 1920,
            height: 1080,
            fps: 30,
            bitrate: 8_000_000,
        };
        assert!(front_1080.is_valid());
        assert!(!WebcamStart { camera: "telephoto".into(), ..start.clone() }.is_valid());
        assert!(!WebcamStart { width: 100, ..start.clone() }.is_valid());
        assert!(!WebcamStart { fps: 0, ..start }.is_valid());

        let cfg = WebcamConfig {
            codec: webcam::H264.into(),
            width: 1280,
            height: 720,
            camera: webcam::CAMERA_BACK.into(),
            fps: 30,
            max_height: 1080,
            picture: None,
        };
        assert!(cfg.is_valid());
        assert_eq!(WebcamConfig::from_cbor(&cfg.to_cbor()).unwrap(), cfg);
        let hevc = WebcamConfig { codec: webcam::H265.into(), ..cfg.clone() };
        assert!(hevc.is_valid());
        assert_eq!(WebcamConfig::from_cbor(&hevc.to_cbor()).unwrap(), hevc);
        assert!(!WebcamConfig { codec: "vp8".into(), ..cfg.clone() }.is_valid());
        assert!(!WebcamConfig { width: 0, ..cfg.clone() }.is_valid());

        // The picture inside a letterboxed frame: a 9:16 picture in 1920x1080.
        let boxed = WebcamConfig {
            width: 1920,
            height: 1080,
            picture: Some(WebcamPicture { x: 656, y: 0, width: 608, height: 1080 }),
            ..cfg.clone()
        };
        assert!(boxed.is_valid());
        assert_eq!(WebcamConfig::from_cbor(&boxed.to_cbor()).unwrap(), boxed);
        // A picture that is empty or reaches outside the frame is refused.
        for (x, y, width, height) in [(0, 0, 0, 10), (0, 0, 10, 0), (1900, 0, 100, 1080), (0, 1, 1920, 1080)]
        {
            let bad = WebcamConfig { picture: Some(WebcamPicture { x, y, width, height }), ..boxed.clone() };
            assert!(!bad.is_valid(), "{x},{y} {width}x{height}");
        }
        // Without it, nothing is on the wire for a phone before the field existed to read.
        assert!(!String::from_utf8_lossy(&cfg.to_cbor()).contains("picture"));

        // A phone before 0.1.5 doesn't say what its camera can do: 4K stays offered.
        #[derive(Serialize)]
        struct Before {
            codec: &'static str,
            width: u32,
            height: u32,
            camera: &'static str,
            fps: u32,
        }
        let mut old = Vec::new();
        let before =
            Before { codec: webcam::H264, width: 1920, height: 1080, camera: webcam::CAMERA_FRONT, fps: 30 };
        ciborium::into_writer(&before, &mut old).unwrap();
        assert_eq!(WebcamConfig::from_cbor(&old).unwrap().max_height, 2160);
    }

    #[test]
    fn live_notification_round_trips_and_sanitizes() {
        let live = NotificationLive {
            v: 1,
            progress: Some(72),
            max: Some(100),
            indeterminate: false,
            chip: Some("4 min".into()),
            segments: vec![
                LiveSegment { length: 50, color: Some(0xFF4C_AF50) },
                LiveSegment { length: 50, color: None },
            ],
            points: vec![LivePoint { position: 50, color: Some(0xFFFF_C107) }],
            chronometer: true,
            countdown: true,
        };
        let mut n = notification();
        n.live = Some(live.clone());
        assert!(!format!("{live:?}").contains("4 min"));
        let env = Envelope::new(types::NOTIFY_POSTED, &n).unwrap();
        let back: Notification = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back.sanitized(), Some(n));

        // Unknown schema version or empty live metadata drops cleanly.
        assert!(NotificationLive { v: 2, ..live.clone() }.sanitized().is_none());
        assert!(NotificationLive::default().sanitized().is_none());

        // Indeterminate clears determinate progress/max; progress > max clamps to max.
        let ind = NotificationLive {
            v: 1,
            progress: Some(40),
            max: Some(100),
            indeterminate: true,
            ..Default::default()
        }
        .sanitized()
        .unwrap();
        assert_eq!(ind.progress, None);
        assert_eq!(ind.max, None);
        assert!(ind.indeterminate);

        let clamped = NotificationLive {
            v: 1,
            progress: Some(150),
            max: Some(100),
            chip: Some("  Arriving\nsoon  ".into()),
            segments: vec![LiveSegment { length: 0, color: None }, LiveSegment { length: 100, color: None }],
            countdown: true,
            chronometer: false,
            ..Default::default()
        }
        .sanitized()
        .unwrap();
        assert_eq!(clamped.progress, Some(100));
        assert_eq!(clamped.chip.as_deref(), Some("Arrivingsoon"));
        assert_eq!(clamped.segments, vec![LiveSegment { length: 100, color: None }]);
        assert!(!clamped.countdown);
    }

    #[test]
    fn task_notify_validates_round_trips_and_formats_duration() {
        let running = TaskNotify {
            id: "task-1234".into(),
            title: "cargo build --release".into(),
            active: true,
            elapsed_ms: 38_400,
            exit_code: None,
        };
        assert!(running.is_valid());
        assert!(!format!("{running:?}").contains("cargo build"));
        let env = Envelope::new(types::TASK_NOTIFY, &running).unwrap();
        let back: TaskNotify = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back, running);

        let done = TaskNotify {
            id: "task-1234".into(),
            title: "cargo build --release".into(),
            active: false,
            elapsed_ms: 252_000,
            exit_code: Some(0),
        };
        assert!(done.is_valid());
        assert_eq!(done.clone().sanitized(), Some(done));

        // Active tasks cannot carry an exit code.
        let dirty = TaskNotify { exit_code: Some(1), ..running.clone() };
        assert!(!dirty.is_valid());
        assert_eq!(dirty.sanitized().unwrap().exit_code, None);

        // Blank title or invalid ID is rejected.
        assert!(!TaskNotify { id: "".into(), ..running.clone() }.is_valid());
        assert!(!TaskNotify { title: "   ".into(), ..running }.is_valid());

        assert_eq!(TaskNotify::format_took(38_000), "Took 38s");
        assert_eq!(TaskNotify::format_took(252_000), "Took 4m 12s");
        assert_eq!(TaskNotify::format_took(3_840_000), "Took 1h 04m");
    }

    #[test]
    fn continuity_camera_messages_round_trip() {
        let req = CameraCaptureRequest { request_id: "req-1".into(), mode: CameraCaptureMode::Scan };
        let env = Envelope::new(types::CAMERA_CAPTURE_REQUEST, &req).unwrap();
        let back: CameraCaptureRequest = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back, req);

        let ok = CameraCaptureOk { request_id: "req-1".into() };
        let env_ok = Envelope::new(types::CAMERA_CAPTURE_OK, &ok).unwrap();
        let back_ok: CameraCaptureOk = Envelope::from_cbor(&env_ok.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back_ok, ok);

        let cancel =
            CameraCaptureCancel { request_id: "req-1".into(), reason: Some("user dismissed".into()) };
        let env_cancel = Envelope::new(types::CAMERA_CAPTURE_CANCEL, &cancel).unwrap();
        let back_cancel: CameraCaptureCancel =
            Envelope::from_cbor(&env_cancel.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back_cancel, cancel);

        let meta = CameraCaptureResultMeta {
            request_id: "req-1".into(),
            mode: CameraCaptureMode::Photo,
            file_name: "IMG_20260409.jpg".into(),
            mime: "image/jpeg".into(),
            size: 12345,
            width: 1920,
            height: 1080,
        };
        let env_meta = Envelope::new(continuity_camera::RESULT_META, &meta).unwrap();
        let back_meta: CameraCaptureResultMeta =
            Envelope::from_cbor(&env_meta.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back_meta, meta);
    }

    #[test]
    fn clip_set_rich_text_validates_and_round_trips() {
        let plain =
            ClipSet { text: "Hello".into(), html: None, rtf: None, sensitive: false, no_history: false };
        assert!(plain.is_valid());
        let env_plain = Envelope::new(types::CLIP_SET, &plain).unwrap();
        let debug_b = format!("{:?}", env_plain.body_value().unwrap());
        assert!(!debug_b.contains("html"));
        assert!(!debug_b.contains("rtf"));
        assert!(!debug_b.contains("no_history"));
        let back_plain: ClipSet = Envelope::from_cbor(&env_plain.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back_plain, plain);

        let rich = ClipSet {
            text: "Hello world".into(),
            html: Some("<b>Hello</b> world".into()),
            rtf: Some(r"{\rtf1\ansi\b Hello\b0  world}".into()),
            sensitive: false,
            no_history: false,
        };
        assert!(rich.is_valid());
        assert!(!format!("{rich:?}").contains("Hello"));
        let env_rich = Envelope::new(types::CLIP_SET, &rich).unwrap();
        let back_rich: ClipSet = Envelope::from_cbor(&env_rich.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back_rich, rich);

        let oversized = ClipSet {
            text: "a".repeat(CLIP_MAX_BYTES),
            html: Some("<b>a</b>".into()),
            rtf: None,
            sensitive: false,
            no_history: false,
        };
        assert!(!oversized.is_valid());

        let secret = ClipSet { text: "x".into(), html: None, rtf: None, sensitive: true, no_history: false };
        let env_secret = Envelope::new(types::CLIP_SET, &secret).unwrap();
        let back_secret: ClipSet = Envelope::from_cbor(&env_secret.to_cbor()).unwrap().body().unwrap();
        assert!(back_secret.sensitive);
        assert!(!back_secret.no_history);

        let no_hist =
            ClipSet { text: "sync me".into(), html: None, rtf: None, sensitive: false, no_history: true };
        let env_no_hist = Envelope::new(types::CLIP_SET, &no_hist).unwrap();
        let back_no_hist: ClipSet = Envelope::from_cbor(&env_no_hist.to_cbor()).unwrap().body().unwrap();
        assert!(back_no_hist.no_history);
        assert!(!back_no_hist.sensitive);

        let img_default = ClipImage { mime: "image/png".into(), size: 128, no_history: false };
        let env_img_default = Envelope::new(clip::IMAGE, &img_default).unwrap();
        assert!(!format!("{:?}", env_img_default.body_value().unwrap()).contains("no_history"));
        let back_img_default: ClipImage =
            Envelope::from_cbor(&env_img_default.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back_img_default, img_default);

        let img_no_hist = ClipImage { mime: "image/png".into(), size: 128, no_history: true };
        let env_img_no_hist = Envelope::new(clip::IMAGE, &img_no_hist).unwrap();
        let back_img_no_hist: ClipImage =
            Envelope::from_cbor(&env_img_no_hist.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back_img_no_hist, img_no_hist);
    }

    #[test]
    fn touch_gestures_round_trip_by_name() {
        let input = RemoteInput::Gesture { gesture: TouchGesture::SwitcherNext };
        assert!(input.is_valid());
        assert_eq!(format!("{input:?}"), "Gesture(SwitcherNext)");
        let env = Envelope::new(types::REMOTE_INPUT, &input).unwrap();
        let back: RemoteInput = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back, input);
    }

    #[test]
    fn mirror_input_gamepad_round_trips_and_validates() {
        let gp = MirrorInput::Gamepad {
            buttons: 0x1001,
            lx: -12345,
            ly: 23456,
            rx: 0,
            ry: -32768,
            lt: 128,
            rt: 255,
        };
        assert!(gp.is_valid());
        assert_eq!(format!("{gp:?}"), "Gamepad(0x1001)");
        let env = mirror_input_envelope(&gp, mirror::SCREEN).unwrap();
        let back: MirrorInput = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back, gp);

        let env_app = mirror_input_envelope(&gp, 2).unwrap();
        let back_app: MirrorInput = Envelope::from_cbor(&env_app.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back_app, gp);
    }

    #[test]
    fn fuzz_all_message_bodies_cbor_and_json_10k() {
        fn next_u64(seed: &mut u64) -> u64 {
            *seed ^= *seed << 13;
            *seed ^= *seed >> 7;
            *seed ^= *seed << 17;
            *seed
        }

        let mut seed = 0x9E37_79B9_7F4A_7C15u64;
        let mut buf = Vec::with_capacity(256);
        for i in 0..10_000usize {
            let len = (next_u64(&mut seed) as usize) % 192;
            buf.clear();
            for _ in 0..len {
                buf.push((next_u64(&mut seed) & 0xFF) as u8);
            }
            // Also mix in structured CBOR map prefixes so deeper serde paths run.
            if i % 2 == 1 && !buf.is_empty() {
                buf[0] = 0xA0 | ((buf[0] & 0x0F).min(8));
            }

            if let Ok(env) = Envelope::from_cbor(&buf) {
                let _ = format!("{env:?}");
                let _ = env.body::<Hello>().map(|m| format!("{m:?}"));
                let _ = env.body::<HelloUpdate>().map(|m| format!("{m:?}"));
                let _ = env.body::<DeviceInfo>().map(|m| m.sanitized());
                let _ = env.body::<ScreenShape>().map(|m| m.sanitized());
                let _ = env.body::<Battery>().map(|m| m.sanitized());
                let _ = env.body::<Notification>().map(|m| m.sanitized());
                let _ = env.body::<NotificationLive>().map(|m| m.sanitized());
                let _ = env.body::<ClipSet>().map(|m| (m.is_valid(), format!("{m:?}")));
                let _ = env.body::<MirrorInput>().map(|m| (m.is_valid(), format!("{m:?}")));
                let _ = env.body::<TaskNotify>().map(|m| (m.is_valid(), m.sanitized()));
            }

            // Directly fuzz CBOR deserialization across message body types.
            macro_rules! try_decode {
                ($($ty:ty),+ $(,)?) => {{
                    $(
                        if let Ok(v) = ciborium::from_reader::<$ty, _>(buf.as_slice()) {
                            let _ = format!("{v:?}");
                        }
                    )+
                }};
            }

            match i % 6 {
                0 => try_decode!(Hello, HelloUpdate, DeviceInfo, ScreenShape, Ping, Battery, Ring, ErrorBody),
                1 => try_decode!(
                    StreamHeader,
                    PairRequest,
                    PairAccept,
                    PairCommit,
                    PairNonce,
                    PairReveal,
                    PairConfirmed
                ),
                2 => try_decode!(
                    Notification,
                    NotificationLive,
                    NotifySnapshot,
                    NotifyKey,
                    NotifyAction,
                    ClipSet
                ),
                3 => try_decode!(MediaPlayer, MediaState, MediaCommand, PcPower, PcWakeInfo),
                4 => try_decode!(
                    MirrorStart,
                    MirrorPower,
                    MirrorRotate,
                    MirrorSession,
                    MirrorResize,
                    PhoneApp,
                    PhoneApps,
                    AppManage,
                    AppsQuery,
                    MirrorInput
                ),
                _ => try_decode!(
                    MirrorConfig,
                    MirrorAudioConfig,
                    WebcamStart,
                    WebcamConfig,
                    CallState,
                    CallAction,
                    CallLog,
                    CallDial,
                    CallSims,
                    SmsThreads,
                    SmsMessages,
                    SmsSend,
                    ContactsListGet,
                    ContactsList,
                    PhotoNew,
                    PhotoAlbumsList,
                    PhotoListGet,
                    PhotoItems,
                    PhotoThumbsGet,
                    PhotoThumbsList,
                    PhotoGet,
                    LinkOpen,
                    TaskNotify,
                    CameraCaptureRequest,
                    CameraCaptureOk,
                    CameraCaptureCancel,
                    CameraCaptureResultMeta,
                ),
            }
        }
    }

    #[test]
    fn fuzz_screen_shape_decode_and_sanitize_10k() {
        fn next_u64(seed: &mut u64) -> u64 {
            *seed ^= *seed << 13;
            *seed ^= *seed >> 7;
            *seed ^= *seed << 17;
            *seed
        }
        fn next_f32(seed: &mut u64) -> f32 {
            let r = next_u64(seed);
            match r % 10 {
                0 => f32::from_bits(r as u32), // includes NaN, Inf, subnormals
                1 => 0.0,
                2 => -0.0,
                3 => 1.0,
                4 => -1.0,
                5 => ((r >> 8) as f32) / ((u64::MAX >> 8) as f32), // 0.0..=1.0
                6 => (((r >> 8) as f32) / ((u64::MAX >> 8) as f32)) * 6.0 - 0.5, // -0.5..=5.5
                _ => f32::from_bits((r >> 32) as u32),
            }
        }

        let mut seed = 0xD1B5_4A32_D192_ED03u64;
        for i in 0..10_000usize {
            let v = if i % 5 == 0 { (next_u64(&mut seed) % 4) as u32 } else { screen_limits::VERSION };
            let aspect = next_f32(&mut seed);
            let corners = (next_u64(&mut seed) & 1 == 0).then(|| ScreenCorners {
                tl: next_f32(&mut seed),
                tr: next_f32(&mut seed),
                br: next_f32(&mut seed),
                bl: next_f32(&mut seed),
            });
            let cutout_count = (next_u64(&mut seed) % 8) as usize;
            let mut cutouts = Vec::with_capacity(cutout_count);
            for _ in 0..cutout_count {
                cutouts.push(ScreenRect {
                    x: next_f32(&mut seed),
                    y: next_f32(&mut seed),
                    w: next_f32(&mut seed),
                    h: next_f32(&mut seed),
                });
            }
            let cutout_path = match i % 4 {
                0 => None,
                1 => Some("M 0.45 0.01 L 0.55 0.01 Z".to_owned()),
                2 => Some(format!("M {} {} L <script>", next_f32(&mut seed), next_f32(&mut seed))),
                _ => {
                    let len = (next_u64(&mut seed) as usize) % 600;
                    let s: String = (0..len)
                        .map(|_| {
                            let b = (next_u64(&mut seed) & 0x7F) as u8;
                            b as char
                        })
                        .collect();
                    Some(s)
                }
            };

            let shape = ScreenShape { v, aspect, corners, cutouts, cutout_path };
            if let Some(clean) = shape.sanitized() {
                assert_eq!(clean.v, screen_limits::VERSION);
                assert!(clean.aspect.is_finite());
                assert!((screen_limits::MIN_ASPECT..=screen_limits::MAX_ASPECT).contains(&clean.aspect));
                if let Some(c) = clean.corners {
                    for r in [c.tl, c.tr, c.br, c.bl] {
                        assert!(r.is_finite() && (0.0..=screen_limits::MAX_CORNER_RADIUS).contains(&r));
                    }
                }
                assert!(clean.cutouts.len() <= screen_limits::MAX_CUTOUTS);
                for rect in &clean.cutouts {
                    assert!(rect.x.is_finite() && (0.0..=1.0).contains(&rect.x));
                    assert!(rect.y.is_finite() && (0.0..=1.0).contains(&rect.y));
                    assert!(rect.w.is_finite() && rect.w > 0.0 && rect.x + rect.w <= 1.0002);
                    assert!(rect.h.is_finite() && rect.h > 0.0 && rect.y + rect.h <= 1.0002);
                }
                if let Some(ref path) = clean.cutout_path {
                    assert!(!path.is_empty() && path.len() <= screen_limits::MAX_CUTOUT_PATH_BYTES);
                }
                // Idempotence and CBOR round-trip of sanitized ScreenShape.
                let again = clean.clone().sanitized().expect("sanitized shape stays valid");
                assert_eq!(clean, again);
                let mut cbor = Vec::new();
                ciborium::into_writer(&clean, &mut cbor).unwrap();
                let from_cbor: ScreenShape = ciborium::from_reader(cbor.as_slice()).unwrap();
                assert_eq!(from_cbor.sanitized().unwrap(), clean);
            }
        }
    }

    #[test]
    fn wake_relay_and_audio_pcm_cbor_roundtrip() {
        let req =
            WakeRelay { mac: [0xaa, 0xbb, 0xcc, 0xdd, 0xee, 0xff], broadcast: Some("192.168.1.255".into()) };
        let env = crate::Envelope::new(types::WAKE_RELAY, &req).unwrap();
        let decoded: WakeRelay = crate::Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(decoded, req);

        let frame = AudioPcmFrame { sample_rate: 48_000, channels: 2, pcm: vec![0x01, 0x02, 0x03, 0x04] };
        let env = crate::Envelope::new(types::AUDIO_PCM, &frame).unwrap();
        let decoded: AudioPcmFrame = crate::Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(decoded, frame);
    }

    #[test]
    fn opus_sound_is_its_own_format() {
        let opus = MirrorAudioConfig { codec: mirror::OPUS.into(), rate: mirror::OPUS_RATE, channels: 2 };
        assert!(opus.is_opus());
        assert_eq!(MirrorAudioConfig::from_cbor(&opus.to_cbor()).unwrap(), opus);
        // The microphone and calls check `is_valid`: they never take Opus.
        assert!(!opus.is_valid());
        assert!(MirrorAudioConfig { channels: 1, ..opus.clone() }.is_opus());
        assert!(!MirrorAudioConfig { channels: 3, ..opus.clone() }.is_opus());
        assert!(!MirrorAudioConfig { channels: 0, ..opus.clone() }.is_opus());
        // Opus plays at 48 kHz here, whatever its source rate was.
        assert!(!MirrorAudioConfig { rate: 44_100, ..opus.clone() }.is_opus());
        let pcm = MirrorAudioConfig { codec: mirror::PCM.into(), rate: 48_000, channels: 2 };
        assert!(pcm.is_valid());
        assert!(!pcm.is_opus());
    }

    #[test]
    fn mirror_config_display_is_optional_both_ways() {
        let config =
            MirrorConfig { codec: "h264".into(), width: 1920, height: 1080, session: 0, display: Some(2) };
        assert_eq!(MirrorConfig::from_cbor(&config.to_cbor()).unwrap(), config);
        // An older PC's format names no screen.
        #[derive(Serialize)]
        struct Old {
            codec: String,
            width: u32,
            height: u32,
            session: u32,
        }
        let mut old = Vec::new();
        ciborium::into_writer(&Old { codec: "h264".into(), width: 1280, height: 720, session: 0 }, &mut old)
            .unwrap();
        assert_eq!(MirrorConfig::from_cbor(&old).unwrap().display, None);
        // And leaving it out writes nothing for it, as before.
        let none = MirrorConfig { display: None, ..config };
        assert_eq!(none.to_cbor(), {
            let mut v = Vec::new();
            ciborium::into_writer(
                &Old { codec: "h264".into(), width: 1920, height: 1080, session: 0 },
                &mut v,
            )
            .unwrap();
            v
        });
    }

    #[test]
    fn mirror_stop_reason_is_optional_both_ways() {
        let stop = MirrorStop { session: 4, reason: Some("Error: Activity class does not exist.".into()) };
        assert!(stop.is_valid());
        let env = crate::Envelope::new(types::MIRROR_STOP, &stop).unwrap();
        let decoded: MirrorStop = crate::Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(decoded, stop);
        // An older device reads only the session.
        let old: MirrorSession = crate::Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(old, MirrorSession { session: 4 });
        // And an older device's stop has no reason.
        let env = crate::Envelope::new(types::MIRROR_STOP, &MirrorSession { session: 2 }).unwrap();
        let decoded: MirrorStop = crate::Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(decoded, MirrorStop { session: 2, reason: None });
        assert!(!MirrorStop { session: 0, reason: Some("x".repeat(MirrorStop::MAX_REASON + 1)) }.is_valid());
    }

    #[test]
    fn mirror_notices_carry_a_short_code() {
        let notice = MirrorNotice { session: 3, code: mirror::NOTICE_INPUT_BLOCKED.into() };
        assert!(notice.is_valid());
        let env = crate::Envelope::new(types::MIRROR_NOTICE, &notice).unwrap();
        let decoded: MirrorNotice = crate::Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(decoded, notice);
        // The PC's secure desktop (#1110) goes in the same short codes.
        for code in
            [mirror::NOTICE_PC_SECURE_SCREEN, mirror::NOTICE_PC_LOCKED, mirror::NOTICE_PC_DESKTOP_BACK]
        {
            let notice = MirrorNotice { session: mirror::SCREEN, code: code.into() };
            assert!(notice.is_valid(), "{code}");
            let env = crate::Envelope::new(types::MIRROR_NOTICE, &notice).unwrap();
            let decoded: MirrorNotice = crate::Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
            assert_eq!(decoded, notice);
        }
        // The phone's screen lit again on the phone (#1424).
        for code in [mirror::NOTICE_SCREEN_LIT_HERE, mirror::NOTICE_SCREEN_LIT_ALERT] {
            let notice = MirrorNotice { session: mirror::SCREEN, code: code.into() };
            assert!(notice.is_valid(), "{code}");
            let env = crate::Envelope::new(types::MIRROR_NOTICE, &notice).unwrap();
            let decoded: MirrorNotice = crate::Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
            assert_eq!(decoded, notice);
        }
        for code in ["", "Input_Blocked", "input blocked", &"a".repeat(33), "über"] {
            assert!(!MirrorNotice { session: 0, code: code.into() }.is_valid(), "{code}");
        }
    }

    #[test]
    fn crash_frames_travel_both_ways_with_0_1_6_devices() {
        // A 0.1.6 device's DiagCrash, as it was.
        #[derive(Debug, PartialEq, Serialize, Deserialize)]
        struct Old {
            sig: String,
            kind: String,
            location: String,
            message: String,
            version: String,
            at: u64,
        }
        let new = DiagCrash {
            sig: "0123456789ab".into(),
            kind: "exception".into(),
            location: "app.nectarlink.android.X.y".into(),
            message: "java.lang.IllegalStateException".into(),
            version: "0.1.7".into(),
            at: 5,
            frames: Some("app.nectarlink.android.X.y:12".into()),
            cause: Some("android.widget.Toast.<init>:3".into()),
            build: Some(10_700),
            memory: Some("max 256 MB, total 256 MB, free 0 MB".into()),
        };
        let wire = crate::Envelope::new(types::DIAG_PART, &new).unwrap().to_cbor();
        let env = crate::Envelope::from_cbor(&wire).unwrap();
        assert_eq!(env.body::<DiagCrash>().unwrap(), new);
        let old: Old = env.body().unwrap();
        assert_eq!(old.location, new.location);
        // And from a 0.1.6 device: the new fields stay empty.
        let from_old = Old {
            sig: new.sig.clone(),
            kind: new.kind.clone(),
            location: new.location.clone(),
            message: new.message.clone(),
            version: "0.1.6".into(),
            at: 5,
        };
        let wire = crate::Envelope::new(types::DIAG_PART, &from_old).unwrap().to_cbor();
        let read: DiagCrash = crate::Envelope::from_cbor(&wire).unwrap().body().unwrap();
        assert_eq!((read.frames, read.cause, read.build, read.memory), (None, None, None, None));
    }

    #[test]
    fn diag_parts_stay_within_limits() {
        let long = "x".repeat(500);
        let part = DiagPart {
            facts: DiagFacts {
                os: long.clone(),
                hardware: vec![long.clone(); 50],
                extra: vec![(long.clone(), long.clone()); 50],
                ..DiagFacts::default()
            },
            checks: vec![("a".into(), "ok".into()); 40],
            health: vec![DiagDay { day: "2026-11-20".into(), counts: vec![] }; 30],
            crashes: vec![
                DiagCrash {
                    frames: Some(long.clone()),
                    cause: Some(long.clone()),
                    memory: Some(long.clone()),
                    ..DiagCrash::default()
                };
                9
            ],
            log: DiagLogState::Asking,
        }
        .sanitized();
        assert!(part.crashes.iter().all(|c| {
            c.frames.as_ref().is_some_and(|f| f.len() == diag::MAX_TEXT)
                && c.cause.as_ref().is_some_and(|f| f.len() == diag::MAX_TEXT)
                && c.memory.as_ref().is_some_and(|f| f.len() == diag::MAX_TEXT)
        }));
        assert_eq!(part.facts.os.chars().count(), diag::MAX_TEXT);
        assert_eq!(part.facts.hardware.len(), diag::MAX_ITEMS);
        assert!(part.facts.extra.iter().all(|(n, v)| n.len() == diag::MAX_TEXT && v.len() == diag::MAX_TEXT));
        assert_eq!(part.checks.len(), diag::MAX_ITEMS);
        assert_eq!(part.health.len(), diag::MAX_DAYS);
        assert_eq!(part.crashes.len(), diag::MAX_CRASHES);

        let log = DiagLog { ask: 7, declined: false, lines: vec!["line\nE forged".into(); 1000] }.sanitized();
        assert!(log.lines.len() <= diag::MAX_LOG_LINES);
        assert!(log.lines.iter().all(|l| !l.contains('\n')));
        assert!(log.lines.iter().map(|l| l.len() + 1).sum::<usize>() <= diag::MAX_LOG_BYTES);
    }

    #[test]
    fn diag_messages_round_trip_and_tolerate_newer_devices() {
        #[derive(Serialize)]
        struct Newer {
            facts: NewerFacts,
            log: &'static str,
            later: u32,
        }
        #[derive(Serialize)]
        struct NewerFacts {
            app_version: &'static str,
            future: u32,
        }
        let env = crate::Envelope::new(
            types::DIAG_PART,
            &Newer { facts: NewerFacts { app_version: "0.1.6", future: 1 }, log: "something_new", later: 2 },
        )
        .unwrap();
        let part: DiagPart = env.body().unwrap();
        assert_eq!(part.facts.app_version, "0.1.6");
        assert_eq!(part.log, DiagLogState::Unknown);
        #[derive(Serialize)]
        struct Empty {}
        let ask: DiagAsk = crate::Envelope::new(types::DIAG_ASK, &Empty {}).unwrap().body().unwrap();
        assert_eq!(ask, DiagAsk { log: false, just_now: false, nonce: 0 });
        let log = DiagLog { ask: 3, declined: true, lines: vec![] };
        let back: DiagLog = crate::Envelope::new(types::DIAG_LOG, &log).unwrap().body().unwrap();
        assert_eq!(back, log);
    }

    #[test]
    fn link_test_messages_are_bounded_and_round_trip() {
        assert!(LinkTestAsk { ms: 2_000 }.is_valid());
        assert!(LinkTestAsk { ms: diag::LINK_TEST_MAX_MS }.is_valid());
        assert!(!LinkTestAsk { ms: 0 }.is_valid());
        assert!(!LinkTestAsk { ms: diag::LINK_TEST_MAX_MS + 1 }.is_valid());
        let ask = LinkTestAsk { ms: 1_500 };
        let back: LinkTestAsk = crate::Envelope::new(types::DIAG_LINK_ASK, &ask)
            .unwrap()
            .expect_body(types::DIAG_LINK_ASK)
            .unwrap();
        assert_eq!(back, ask);
        let done = LinkTestDone { bytes: 42 << 20 };
        let back: LinkTestDone = crate::Envelope::new(types::DIAG_LINK_DONE, &done)
            .unwrap()
            .expect_body(types::DIAG_LINK_DONE)
            .unwrap();
        assert_eq!(back, done);
        let header = StreamHeader { svc: diag::SERVICE.into(), op: diag::OP_SINK.into(), v: diag::VERSION };
        assert_ne!(header.op, diag::OP_SOURCE);
        assert!(diag::LINK_TEST.starts_with("diag."));
    }

    #[test]
    fn a_wallpaper_round_trips_and_only_a_small_jpeg_is_kept() {
        let jpeg_dims = |width: u16, height: u16, len: usize| {
            let mut bytes = vec![
                0xFF,
                0xD8,
                0xFF,
                0xC0,
                0x00,
                0x0B,
                8,
                (height >> 8) as u8,
                height as u8,
                (width >> 8) as u8,
                width as u8,
                1,
                1,
                0x11,
                0,
                0xFF,
                0xD9,
            ];
            bytes.resize(len.max(bytes.len()), 7);
            bytes
        };
        let jpeg = |len: usize| jpeg_dims(360, 780, len);
        assert!(wallpaper::is_valid_jpeg(&jpeg(40_000)));
        assert!(wallpaper::is_valid_jpeg(&jpeg(wallpaper::MAX_BYTES)));
        assert!(wallpaper::is_valid_jpeg(&jpeg_dims(
            wallpaper::MAX_SIDE as u16,
            wallpaper::MAX_SIDE as u16,
            17
        )));
        assert!(!wallpaper::is_valid_jpeg(&jpeg(wallpaper::MAX_BYTES + 1)), "too big");
        assert!(
            !wallpaper::is_valid_jpeg(&jpeg_dims(wallpaper::MAX_SIDE as u16 + 1, 100, 17)),
            "width exceeds MAX_SIDE"
        );
        assert!(
            !wallpaper::is_valid_jpeg(&jpeg_dims(100, wallpaper::MAX_SIDE as u16 + 1, 17)),
            "height exceeds MAX_SIDE"
        );
        assert!(!wallpaper::is_valid_jpeg(&jpeg_dims(0, 100, 17)), "zero width");
        assert!(!wallpaper::is_valid_jpeg(&[0xFF, 0xD8, 0xFF, 0xE0, 0, 2]), "missing SOF header");
        assert!(!wallpaper::is_valid_jpeg(&[0xFF, 0xD8, 0xFF]), "too short");
        assert!(!wallpaper::is_valid_jpeg(b"\x89PNG\r\n\x1a\n not a jpeg"), "not a JPEG");

        let picture = Wallpaper::picture(jpeg(20_000));
        let back: Wallpaper = Envelope::new(types::WALLPAPER_IMAGE, &picture)
            .unwrap()
            .expect_body(types::WALLPAPER_IMAGE)
            .unwrap();
        assert_eq!(back, picture);
        assert_eq!(back.clone().sanitized(), picture);
        assert!(!format!("{picture:?}").contains("255, 216"), "never prints the picture");

        for why in wallpaper::WHYS {
            let none = Wallpaper::without(why);
            let back: Wallpaper = Envelope::new(types::WALLPAPER_IMAGE, &none).unwrap().body().unwrap();
            assert_eq!(back.sanitized(), none, "{why}");
        }
        // What a PC can't take reads as "none".
        assert_eq!(Wallpaper::without("melted").sanitized(), Wallpaper::without(wallpaper::NONE));
        assert_eq!(
            Wallpaper::picture(jpeg(wallpaper::MAX_BYTES + 1)).sanitized(),
            Wallpaper::without(wallpaper::NONE)
        );
        assert_eq!(
            Wallpaper::picture(jpeg_dims(wallpaper::MAX_SIDE as u16 + 1, 100, 17)).sanitized(),
            Wallpaper::without(wallpaper::NONE)
        );
        assert_eq!(
            Wallpaper::picture(b"GIF89a....".to_vec()).sanitized(),
            Wallpaper::without(wallpaper::NONE)
        );

        let watch = WallpaperWatch { on: true };
        let back: WallpaperWatch = Envelope::new(types::WALLPAPER_WATCH, &watch).unwrap().body().unwrap();
        assert_eq!(back, watch);
        assert!(
            types::WALLPAPER_WATCH.starts_with("wallpaper.")
                && types::WALLPAPER_IMAGE.starts_with("wallpaper.")
        );
    }

    #[test]
    fn wallpaper_messages_read_from_older_and_newer_peers() {
        // An empty body (or none at all) reads as off and as no picture.
        let watch: WallpaperWatch = Envelope::empty(types::WALLPAPER_WATCH).body().unwrap();
        assert_eq!(watch, WallpaperWatch { on: false });
        let image: Wallpaper = Envelope::empty(types::WALLPAPER_IMAGE).body().unwrap();
        assert_eq!(image.sanitized(), Wallpaper::without(wallpaper::NONE));

        // A newer phone's fields this version doesn't know are skipped.
        use ciborium::Value;
        let newer = Value::Map(vec![
            (Value::Text("jpeg".into()), Value::Bytes(vec![0xFF, 0xD8, 0xFF, 0xDB, 1, 2, 3])),
            (Value::Text("why".into()), Value::Text(String::new())),
            (Value::Text("focus".into()), Value::Array(vec![Value::Float(0.5), Value::Float(0.4)])),
        ]);
        let image: Wallpaper = Envelope::new(types::WALLPAPER_IMAGE, &newer).unwrap().body().unwrap();
        assert_eq!(image.jpeg.as_deref(), Some(&[0xFF, 0xD8, 0xFF, 0xDB, 1, 2, 3][..]));
        let newer_watch = Value::Map(vec![
            (Value::Text("on".into()), Value::Bool(true)),
            (Value::Text("max_side".into()), Value::Integer(720.into())),
        ]);
        let watch: WallpaperWatch =
            Envelope::new(types::WALLPAPER_WATCH, &newer_watch).unwrap().body().unwrap();
        assert!(watch.on);

        // No picture leaves the picture out on the wire, and no reason leaves `why` out.
        let bytes =
            Envelope::new(types::WALLPAPER_IMAGE, &Wallpaper::without(wallpaper::LIVE)).unwrap().to_cbor();
        let value = Envelope::from_cbor(&bytes).unwrap().body_value().unwrap().unwrap();
        assert_eq!(value, Value::Map(vec![(Value::Text("why".into()), Value::Text("live".into()))]));
    }

    #[test]
    fn storage_thumb_round_trips_and_validates() {
        let req = StorageThumb { path: "DCIM/Camera/IMG_001.jpg".into() };
        assert!(req.is_valid());
        assert!(!format!("{req:?}").contains("IMG_001"), "never prints the path");
        assert!(!StorageThumb { path: String::new() }.is_valid());
        assert!(!StorageThumb { path: "../secret.jpg".into() }.is_valid());
        assert!(!StorageThumb { path: "/DCIM/IMG_001.jpg".into() }.is_valid());

        let env = Envelope::new(types::STORAGE_THUMB, &req).unwrap().with_id(7);
        let decoded: StorageThumb =
            Envelope::from_cbor(&env.to_cbor()).unwrap().expect_body(types::STORAGE_THUMB).unwrap();
        assert_eq!(decoded, req);

        let jpeg = |width: u16, height: u16| {
            let mut out = vec![
                0xff,
                0xd8,
                0xff,
                0xc0,
                0x00,
                0x0b,
                8,
                (height >> 8) as u8,
                height as u8,
                (width >> 8) as u8,
                width as u8,
                1,
                1,
                0x11,
                0,
            ];
            out.extend_from_slice(&[0xff, 0xd9]);
            out
        };
        let resp = StorageThumbData { data: jpeg(256, 144) };
        assert!(resp.is_valid());
        assert!(!format!("{resp:?}").contains("255, 216"), "never prints thumbnail bytes");
        assert!(!StorageThumbData { data: Vec::new() }.is_valid());
        assert!(StorageThumbData { data: jpeg(144, 256) }.is_valid());
        assert!(!StorageThumbData { data: jpeg(257, 144) }.is_valid());
        assert!(!StorageThumbData { data: jpeg(6000, 6000) }.is_valid(), "small bytes, huge picture");
        assert!(!StorageThumbData { data: vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10] }.is_valid());
        let mut padded = jpeg(256, 256);
        padded.resize(storage::MAX_THUMB_BYTES, 0);
        assert!(StorageThumbData { data: padded.clone() }.is_valid());
        padded.push(0);
        assert!(!StorageThumbData { data: padded }.is_valid());

        let reply = Envelope::new(types::STORAGE_THUMB_DATA, &resp).unwrap().reply_to(Some(7));
        let back: StorageThumbData =
            Envelope::from_cbor(&reply.to_cbor()).unwrap().expect_body(types::STORAGE_THUMB_DATA).unwrap();
        assert_eq!(back, resp);
    }

    #[test]
    fn storage_ftp_info_roundtrips_validates_and_redacts_debug() {
        let req = StorageFtpInfoRequest {};
        let env = Envelope::new(types::STORAGE_FTP_INFO, &req).unwrap().with_id(9);
        let decoded_req: StorageFtpInfoRequest =
            Envelope::from_cbor(&env.to_cbor()).unwrap().expect_body(types::STORAGE_FTP_INFO).unwrap();
        assert_eq!(decoded_req, req);

        let info = StorageFtpInfo {
            hosts: vec!["192.168.1.15".into()],
            port: 2121,
            username: "nl_abc123".into(),
            password: "SuperSecretPassword16".into(),
            urls: vec!["ftpes://nl_abc123:SuperSecretPassword16@192.168.1.15:2121".into()],
            require_tls: true,
            cert_fingerprint: "abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789".into(),
            passive_start: 53330,
            passive_end: 53345,
            folders: vec!["Photos".into(), "Downloads".into()],
        };
        assert!(info.is_valid());
        let dbg = format!("{info:?}");
        assert!(!dbg.contains("SuperSecretPassword16"), "Debug must never print password");
        assert!(!dbg.contains("nl_abc123"), "Debug must never print username");
        assert!(!dbg.contains("192.168.1.15"), "Debug must never print host/url");

        let mut bad_port = info.clone();
        bad_port.port = 0;
        assert!(!bad_port.is_valid());

        let mut bad_empty_pass = info.clone();
        bad_empty_pass.password.clear();
        assert!(!bad_empty_pass.is_valid());

        let mut bad_ctrl = info.clone();
        bad_ctrl.username = "bad\nuser".into();
        assert!(!bad_ctrl.is_valid());

        let mut bad_fp = info.clone();
        bad_fp.cert_fingerprint = "ab\ncd".into();
        assert!(!bad_fp.is_valid());

        let mut short_fp = info.clone();
        short_fp.cert_fingerprint = "abcdef0123456789".into();
        assert!(!short_fp.is_valid());

        let mut nonhex_fp = info.clone();
        nonhex_fp.cert_fingerprint = "z".repeat(64);
        assert!(!nonhex_fp.is_valid());

        let mut bad_passive = info.clone();
        bad_passive.passive_start = 53345;
        bad_passive.passive_end = 53330;
        assert!(!bad_passive.is_valid());

        let mut half_passive = info.clone();
        half_passive.passive_start = 53330;
        half_passive.passive_end = 0;
        assert!(!half_passive.is_valid());

        let mut low_passive = info.clone();
        low_passive.passive_start = 80;
        low_passive.passive_end = 90;
        assert!(!low_passive.is_valid());

        let mut public_host = info.clone();
        public_host.hosts = vec!["8.8.8.8".into()];
        public_host.urls = vec!["ftpes://nl_abc123:SuperSecretPassword16@8.8.8.8:2121".into()];
        assert!(!public_host.is_valid());

        let mut cgnat_host = info.clone();
        cgnat_host.hosts = vec!["100.64.10.2".into()];
        cgnat_host.urls = vec!["ftpes://nl_abc123:SuperSecretPassword16@100.64.10.2:2121".into()];
        assert!(!cgnat_host.is_valid());

        let mut loopback_host = info.clone();
        loopback_host.hosts = vec!["127.0.0.1".into()];
        loopback_host.urls = vec!["ftpes://nl_abc123:SuperSecretPassword16@127.0.0.1:2121".into()];
        assert!(!loopback_host.is_valid());

        let mut bad_scheme = info.clone();
        bad_scheme.urls = vec!["ftp://nl_abc123:SuperSecretPassword16@192.168.1.15:2121".into()];
        assert!(!bad_scheme.is_valid());

        let mut bad_url_host = info.clone();
        bad_url_host.urls = vec!["ftpes://nl_abc123:SuperSecretPassword16@192.168.1.99:2121".into()];
        assert!(!bad_url_host.is_valid());

        let mut bad_url_port = info.clone();
        bad_url_port.urls = vec!["ftpes://nl_abc123:SuperSecretPassword16@192.168.1.15:9999".into()];
        assert!(!bad_url_port.is_valid());

        // N8: reject URL delimiters and whitespace in credentials and authority confusion in URLs.
        for bad_cred in [
            "attacker.example:21#",
            "user@evil",
            "user/path",
            "user\\path",
            "user?query",
            "user#frag",
            "user%20",
            "user name",
            "user[0]",
        ] {
            let mut bad_u = info.clone();
            bad_u.username = bad_cred.into();
            assert!(!bad_u.is_valid(), "username `{bad_cred}` must be rejected");

            let mut bad_p = info.clone();
            bad_p.password = bad_cred.into();
            assert!(!bad_p.is_valid(), "password `{bad_cred}` must be rejected");
        }
        for bad_url in [
            "ftpes://attacker.example:21?@192.168.1.15:2121",
            "ftpes://attacker.example:21#@192.168.1.15:2121",
            "ftpes://user:pass@evil.example@192.168.1.15:2121",
            "ftpes://user:p:q@192.168.1.15:2121",
            "ftpes://user:pass\\@192.168.1.15:2121",
            "ftpes://user:pa ss@192.168.1.15:2121",
        ] {
            let mut bad = info.clone();
            bad.urls = vec![bad_url.into()];
            assert!(!bad.is_valid(), "URL `{bad_url}` must be rejected");
        }

        let reply = Envelope::new(types::STORAGE_FTP_INFO_REPLY, &info).unwrap().reply_to(Some(9));
        let back: StorageFtpInfo = Envelope::from_cbor(&reply.to_cbor())
            .unwrap()
            .expect_body(types::STORAGE_FTP_INFO_REPLY)
            .unwrap();
        assert_eq!(back, info);
    }

    #[test]
    fn storage_ftp_info_compat_with_minimal_and_future_cbor_fields() {
        // Minimal payload omitting all #[serde(default)] optional fields still decodes cleanly.
        #[derive(Serialize)]
        struct MinimalInfo<'a> {
            hosts: Vec<&'a str>,
            port: u16,
            username: &'a str,
            password: &'a str,
            urls: Vec<&'a str>,
            require_tls: bool,
        }
        let minimal = MinimalInfo {
            hosts: vec!["192.168.1.20"],
            port: 2121,
            username: "nl_min123",
            password: "Password12345678",
            urls: vec!["ftpes://nl_min123:Password12345678@192.168.1.20:2121"],
            require_tls: true,
        };
        let env = Envelope::new(types::STORAGE_FTP_INFO_REPLY, &minimal).unwrap();
        let decoded: StorageFtpInfo =
            Envelope::from_cbor(&env.to_cbor()).unwrap().expect_body(types::STORAGE_FTP_INFO_REPLY).unwrap();
        assert!(decoded.is_valid());
        assert_eq!(decoded.cert_fingerprint, "");
        assert_eq!(decoded.passive_start, 0);
        assert_eq!(decoded.passive_end, 0);
        assert!(decoded.folders.is_empty());

        // Forward compatibility: unknown future fields in request and reply are ignored.
        #[derive(Serialize)]
        struct FutureRequest {
            prefer_ipv6: bool,
        }
        let req_env = Envelope::new(types::STORAGE_FTP_INFO, &FutureRequest { prefer_ipv6: true }).unwrap();
        let req_back: StorageFtpInfoRequest =
            Envelope::from_cbor(&req_env.to_cbor()).unwrap().expect_body(types::STORAGE_FTP_INFO).unwrap();
        assert_eq!(req_back, StorageFtpInfoRequest {});

        #[derive(Serialize)]
        struct FutureInfo<'a> {
            hosts: Vec<&'a str>,
            port: u16,
            username: &'a str,
            password: &'a str,
            urls: Vec<&'a str>,
            require_tls: bool,
            future_extension: &'a str,
        }
        let future = FutureInfo {
            hosts: vec!["10.0.0.5"],
            port: 2121,
            username: "nl_fut123",
            password: "Password12345678",
            urls: vec!["ftp://nl_fut123:Password12345678@10.0.0.5:2121"],
            require_tls: false,
            future_extension: "v2-feature",
        };
        let env = Envelope::new(types::STORAGE_FTP_INFO_REPLY, &future).unwrap();
        let back: StorageFtpInfo =
            Envelope::from_cbor(&env.to_cbor()).unwrap().expect_body(types::STORAGE_FTP_INFO_REPLY).unwrap();
        assert!(back.is_valid());
        assert!(!back.require_tls);
        assert_eq!(back.hosts, vec!["10.0.0.5"]);
    }
}
