// SPDX-License-Identifier: MPL-2.0

use nectarlink_core as core;

use super::*;

// ---- Foreign interfaces (implemented in Kotlin) ----

/// Why the phone declined a PC unlock operation.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, uniffi::Error)]
pub enum UnlockRefusal {
    /// The owner said no, or didn't confirm in time.
    #[error("declined")]
    Declined,
    /// No strong biometric enrolled, or no secure key storage.
    #[error("unsupported")]
    Unsupported,
    /// The key is gone (a fingerprint was added, or app data cleared).
    #[error("key gone")]
    KeyGone,
    /// The prompt closed without the owner's answer: the system cancelled it,
    /// or the screen went off or away. Not counted as a refusal (#929).
    #[error("dismissed")]
    Dismissed,
}

// An exception in the app's answer: declined, so nothing it keeps is undone.
impl From<uniffi::UnexpectedUniFFICallbackError> for UnlockRefusal {
    fn from(e: uniffi::UnexpectedUniFFICallbackError) -> Self {
        tracing::warn!(reason = %e.reason, "the app failed answering an unlock");
        UnlockRefusal::Declined
    }
}

impl From<UnlockRefusal> for core::unlock::KeyRefusal {
    fn from(r: UnlockRefusal) -> Self {
        match r {
            UnlockRefusal::Declined => core::unlock::KeyRefusal::Declined,
            UnlockRefusal::Unsupported => core::unlock::KeyRefusal::Unsupported,
            UnlockRefusal::KeyGone => core::unlock::KeyRefusal::KeyGone,
            UnlockRefusal::Dismissed => core::unlock::KeyRefusal::Dismissed,
        }
    }
}

/// Why a notification couldn't be dismissed or its action run.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, uniffi::Error)]
pub enum NotificationFailure {
    /// The notification or action is gone.
    #[error("no longer exists")]
    NotFound,
    /// Not possible here (e.g. notification access was revoked).
    #[error("not available")]
    Unsupported,
    /// `reason` is for logs; never put notification content in it.
    #[error("failed: {reason}")]
    Failed { reason: String },
}

impl From<uniffi::UnexpectedUniFFICallbackError> for NotificationFailure {
    fn from(e: uniffi::UnexpectedUniFFICallbackError) -> Self {
        NotificationFailure::Failed { reason: e.reason }
    }
}

impl From<NotificationFailure> for core::NotificationError {
    fn from(f: NotificationFailure) -> Self {
        match f {
            NotificationFailure::NotFound => core::NotificationError::NotFound,
            NotificationFailure::Unsupported => core::NotificationError::Unsupported,
            NotificationFailure::Failed { reason } => core::NotificationError::Failed(reason),
        }
    }
}

/// Why a media command didn't run.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, uniffi::Error)]
pub enum MediaFailure {
    /// The player is gone.
    #[error("no such player")]
    NotFound,
    /// The player can't do that (or media access was revoked).
    #[error("not available")]
    Unsupported,
    /// `reason` is for logs.
    #[error("failed: {reason}")]
    Failed { reason: String },
}

impl From<uniffi::UnexpectedUniFFICallbackError> for MediaFailure {
    fn from(e: uniffi::UnexpectedUniFFICallbackError) -> Self {
        MediaFailure::Failed { reason: e.reason }
    }
}

impl From<MediaFailure> for core::MediaError {
    fn from(f: MediaFailure) -> Self {
        match f {
            MediaFailure::NotFound => core::MediaError::NotFound,
            MediaFailure::Unsupported => core::MediaError::Unsupported,
            MediaFailure::Failed { reason } => core::MediaError::Failed(reason),
        }
    }
}

/// Why the camera's controls can't be changed as a PC asked
/// (`docs/protocol/webcam.md` §5).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, uniffi::Error)]
pub enum WebcamControlFailure {
    #[error("the camera isn't streaming to this PC")]
    NotStreaming,
    #[error("the camera can't do that")]
    Unsupported,
    #[error("failed: {reason}")]
    Failed { reason: String },
}

impl From<uniffi::UnexpectedUniFFICallbackError> for WebcamControlFailure {
    fn from(e: uniffi::UnexpectedUniFFICallbackError) -> Self {
        WebcamControlFailure::Failed { reason: e.reason }
    }
}

impl From<WebcamControlFailure> for core::WebcamControlRefusal {
    fn from(f: WebcamControlFailure) -> Self {
        match f {
            WebcamControlFailure::NotStreaming => core::WebcamControlRefusal::NotStreaming,
            WebcamControlFailure::Unsupported => core::WebcamControlRefusal::Unsupported,
            WebcamControlFailure::Failed { reason } => core::WebcamControlRefusal::Failed(reason),
        }
    }
}

/// Why a phone storage operation failed (`docs/protocol/storage.md`).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, uniffi::Error)]
pub enum StorageFailure {
    #[error("no longer exists")]
    NotFound,
    #[error("access denied")]
    Denied,
    #[error("invalid path: {reason}")]
    Invalid { reason: String },
    #[error("not enough space")]
    NoSpace,
    #[error("not available")]
    Unsupported,
    #[error("failed: {reason}")]
    Failed { reason: String },
}

impl From<uniffi::UnexpectedUniFFICallbackError> for StorageFailure {
    fn from(e: uniffi::UnexpectedUniFFICallbackError) -> Self {
        StorageFailure::Failed { reason: e.reason }
    }
}

impl From<StorageFailure> for core::StorageError {
    fn from(f: StorageFailure) -> Self {
        match f {
            StorageFailure::NotFound => core::StorageError::NotFound,
            StorageFailure::Denied => core::StorageError::Denied,
            StorageFailure::Invalid { reason } => core::StorageError::Invalid(reason),
            StorageFailure::NoSpace => core::StorageError::NoSpace,
            StorageFailure::Unsupported => core::StorageError::Unsupported,
            StorageFailure::Failed { reason } => core::StorageError::Failed(reason),
        }
    }
}

/// The phone's photos or texts couldn't be read. Not the same as having none:
/// a PC would take that for an answer.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, uniffi::Error)]
pub enum ReadFailure {
    /// `reason` is for logs; never put a name or a text in it.
    #[error("couldn't be read: {reason}")]
    Failed { reason: String },
}

impl From<uniffi::UnexpectedUniFFICallbackError> for ReadFailure {
    fn from(e: uniffi::UnexpectedUniFFICallbackError) -> Self {
        ReadFailure::Failed { reason: e.reason }
    }
}

/// What the app does for the core: ring the phone, act on its
/// notifications.
#[uniffi::export(with_foreign)]
pub trait Platform: Send + Sync {
    /// Ring loudly, even in silent mode, until `stop_ringing`.
    fn start_ringing(&self);
    fn stop_ringing(&self);
    /// A PC dismissed this notification.
    fn dismiss_notification(&self, key: String) -> Result<(), NotificationFailure>;
    /// A PC ran this notification's action; `reply` is the text for a reply
    /// action.
    fn run_notification_action(
        &self,
        key: String,
        action: String,
        reply: Option<String>,
    ) -> Result<(), NotificationFailure>;
    /// A PC sent this text: put it on the clipboard. False if that failed.
    fn set_clipboard(&self, text: String) -> bool;
    /// A PC sent this text (with optional HTML and RTF rich text): put it on
    /// the clipboard. False if that failed.
    fn set_clipboard_rich(&self, text: String, html: Option<String>, rtf: Option<String>) -> bool;
    /// A PC sent a password or the like: put it on the clipboard marked
    /// sensitive. False if that failed.
    fn set_clipboard_private(&self, text: String) -> bool;
    /// Takes that password off the clipboard, if it's still what's there.
    fn clear_clipboard_private(&self, text: String);
    /// A PC sent this image (`image/png` or `image/jpeg`): put it on the
    /// clipboard. False if that failed.
    fn set_clipboard_image(&self, mime: String, bytes: Vec<u8>) -> bool;
    /// A paired device asked one of this phone's media players to do
    /// something; `position` (milliseconds) is set for seeking.
    fn media_command(
        &self,
        player: String,
        action: MediaAction,
        position: Option<u64>,
    ) -> Result<(), MediaFailure>;
    /// Whether a computer could be reaching this phone through adb right now
    /// (USB debugging on with a cable in, or wireless debugging on). Pairing
    /// over the USB tunnel without pairing mode is taken only then.
    fn adb_may_be_connected(&self) -> bool;
    /// A paired PC sent a web link (http or https, checked) to open.
    /// False if it couldn't be shown.
    fn open_link(&self, from_id: String, url: String) -> bool;
    /// Play on phone: a paired PC offers to stream what its `player` plays
    /// (`title`). Show the offer; taking it starts PC mirroring with
    /// `watch` set to `player`, or with `file`, plays that video file read
    /// with `watch_file_read`. False if it couldn't be shown.
    fn watch_offered(
        &self,
        from_id: String,
        player: String,
        title: Option<String>,
        file: Option<WatchFileOffer>,
    ) -> bool;
    /// A paired PC sent an ongoing or completed task notification (`task.notify`).
    /// False if it couldn't be shown.
    fn task_notify(&self, from_id: String, task: TaskNotify) -> bool;
    /// A PC asked for a photo or video from the gallery: open it, or
    /// `null` when it's gone. `shows`, when not empty: the PC asked only to
    /// show it, and shows these still image formats (lowercase file
    /// extensions). A photo in another one goes as a JPEG of it named
    /// `….jpg`, where the phone can make one; otherwise as it is.
    fn open_photo(&self, id: String, shows: Vec<String>) -> Option<FileToSend>;
    /// Like `open_photo` for a PC that keeps the photo and asked for JPEG: a
    /// HEIC or HEIF photo at its full size, with its date and place, named
    /// `….jpg`; anything else, or one that can't be converted, as it is.
    fn open_photo_as_jpeg(&self, id: String) -> Option<FileToSend>;
    /// The video of the Live Photo `id`, for a PC's backup; `null` for any
    /// other photo.
    fn open_live_video(&self, id: String) -> Option<FileToSend>;
    /// A PC reads a part of the photo or video `id` (`photos.read`): the file
    /// `open_photo` gives without `shows`, as one that can be sought in and
    /// opened anew each time. `null` when it's gone, an error when it's there
    /// but can't be read now. A PC that plays a video asks for each MB of it,
    /// so do what's costly once and keep it until a while after
    /// `photo_read_over`. This may block for as long as it takes.
    fn open_photo_to_read(&self, id: String) -> Result<Option<FileToSend>, ReadFailure>;
    /// A read of `id` ended: once for each `open_photo_to_read`, also while
    /// that still runs, when the PC doesn't wait for it any more. It comes from
    /// another thread, so it can even be the first of the two. Must not block.
    fn photo_read_over(&self, id: String);
    /// Whether opening a photo can take long, as it may have to come from the
    /// cloud first. The PC then hears at once that photos are coming, and
    /// they're opened after that; otherwise it hears when they're open.
    fn photos_open_slowly(&self) -> bool;
    /// The transfer that `open_photo` or `open_photo_as_jpeg` gave the file at
    /// `path` for is over: a copy made for it can go. Must not block.
    fn photo_file_done(&self, path: String);
    /// Whether the user chose which photos the app may see, so there are more
    /// on the phone than `photo_list` gives. PCs say so.
    fn photos_limited(&self) -> bool;
    /// Opens a persisted content URI (passed earlier via `FileToSend::Uri`) as
    /// a detached readable file descriptor, or `null` when it can no longer be
    /// opened. The core takes ownership and closes it.
    fn open_uri(&self, uri: String) -> Option<i32>;
    /// A PC asked for this phone's photo albums (folders), Camera and
    /// Screenshots first, then by count.
    fn photo_albums(&self) -> Result<Vec<PhotoAlbum>, ReadFailure>;
    /// A PC asked for photos and videos in `album` (or all when null),
    /// newest first by date, then by media ID (highest first). When
    /// `before` is set, only items after the previous page's last one:
    /// older than `before`, or of that date with an ID below `before_id`
    /// (none of that date when `before_id` is empty).
    fn photo_list(
        &self,
        album: Option<String>,
        before: Option<i64>,
        before_id: String,
        limit: u32,
    ) -> Result<Vec<PhotoItem>, ReadFailure>;
    /// A PC asked for small JPEG thumbnails (at most 32 KiB each) for
    /// these gallery item IDs.
    fn photo_thumbs(&self, ids: Vec<String>) -> Vec<PhotoThumb>;
    /// A PC asked to move these gallery items to the trash. Returns how many went.
    fn photo_delete(&self, ids: Vec<String>) -> u32;
    /// Check for a missed idle broadcast before replaying a cellular call.
    fn end_call_if_idle(&self, id: String) -> bool;
    /// A PC asked to answer, decline or silence call `id` (the call in
    /// progress). False if the phone couldn't.
    fn call_command(&self, id: String, command: CallCommand) -> bool;
    /// A PC asked for recent calls before `before` (Unix ms; the latest when
    /// null), newest first.
    fn call_log(&self, before: Option<i64>, limit: u32) -> Result<Vec<CallLogEntry>, ReadFailure>;
    /// A PC asked to call `number` (or open the dialer with it filled in).
    /// False if the phone couldn't.
    fn call_dial(&self, number: String) -> bool;
    /// A PC asked which SIMs this phone calls with.
    fn call_sims(&self) -> Vec<CallSim>;
    /// Like `call_dial`, on the SIM `sim` (an id from `call_sims`).
    fn call_dial_on(&self, number: String, sim: String) -> bool;
    /// A PC asked for contacts matching `query` (or all with phone numbers
    /// when null), favorites first then alphabetical, skipping `offset`.
    fn contacts(&self, query: Option<String>, offset: u32, limit: u32) -> Result<Vec<Contact>, ReadFailure>;
    /// This phone's part of a problem report a paired PC is making: what it
    /// says about itself and its checks (`Reports.phone`).
    fn diag_facts(&self) -> Option<ReportDevice>;
    /// A PC asked for this phone's screen (and, with `audio`, its sound):
    /// ask the user (then call `mirror_open`, and `mirror_open_audio` for
    /// the sound). With `app` (and a `session` other than 0): run that app
    /// on a display of its own and stream it with `mirror_open`, its config
    /// packets carrying the session. False if it can't.
    fn mirror_requested(&self, pc_id: String, options: MirrorOptions) -> bool;
    /// Whether this phone's screen may be asked about or shown to another
    /// phone now. Asked twice a second while one asks or looks. Return quickly.
    fn phone_screen_look(&self) -> PhoneScreenLook;
    /// Another phone or tablet asks for this one's screen: ask the user, and
    /// answer with `phone_screen_answer`. Never answer it any other way.
    fn phone_screen_asked(&self, peer_id: String, question: PhoneScreenQuestion) -> PhoneScreenAsk;
    /// The question or view `ask` is over: take the question away and stop the
    /// capture. May come for one that never went up.
    fn phone_screen_over(&self, peer_id: String, ask: u64, why: PhoneScreenEnd);
    /// A finger, a key or text from the device that sees this screen. Return quickly.
    fn phone_screen_input(&self, peer_id: String, input: MirrorInputEvent);
    /// A PC asked to uninstall `pkg` (D349): true once it's gone.
    fn app_uninstall_requested(&self, pc_id: String, pkg: String) -> bool;
    /// A PC asked to do `action` (`info`, `force_stop`, `clear_data`, `off`
    /// or `on`) to `pkg`, an app of this phone's main user (#762). The core
    /// checked the PC may mirror; check the per-PC switch and the apps the
    /// phone protects, do it, and check it's done. Never log `pkg`.
    fn app_manage_requested(&self, pc_id: String, pkg: String, action: String) -> AppManageResult;
    /// The PC stopped watching the screen (session 0) or an app window.
    fn mirror_stop_requested(&self, pc_id: String, session: u32);
    /// The same from a PC that numbers its mirrorings (`MirrorOptions.run`): it's for the one
    /// numbered `run` and those before it. One started since, with a higher number, goes on, so
    /// compare: a late stop comes here too, for a question about it that's still up. With
    /// `asked_here` it's the PC's own screen, webcam or player that isn't shown here any more.
    fn mirror_run_stopped(&self, pc_id: String, session: u32, run: u64, asked_here: bool);
    /// This phone's user doesn't let the PC see it now: its switch went off, or the phone moved away
    /// from a PC that may only while it's near. Nothing is kept for it to come back to.
    fn mirror_forbidden(&self, pc_id: String);
    /// The PC needs a keyframe.
    fn mirror_keyframe_requested(&self, pc_id: String, session: u32);
    /// The PC clicked a notification (its key) of the app in its window
    /// `session`, which is open: open its screen there. Must return quickly.
    fn mirror_open_notification(&self, pc_id: String, session: u32, key: String);
    /// The PC resized an app window (`session` != 0) to `width x height`,
    /// at density `dpi` when given or `zoom` percent of its usual size when
    /// absent.
    fn mirror_resize_requested(
        &self,
        pc_id: String,
        session: u32,
        width: u32,
        height: u32,
        zoom: u32,
        dpi: Option<u32>,
    );
    /// The PC updated `stay_awake` or `screen_off` while mirroring the screen (`session == 0`).
    fn mirror_power_requested(&self, pc_id: String, stay_awake: bool, screen_off: bool);
    /// The PC wants the mirrored screen in landscape or portrait.
    fn mirror_rotate_requested(&self, pc_id: String, landscape: bool);
    /// The PC wants the phone's sound sent to it, or left on the phone, while
    /// mirroring the screen.
    fn mirror_sound_requested(&self, pc_id: String, on: bool);
    /// The PC set how loud the phone's sound plays there (`0..=100`, #577).
    fn mirror_volume_changed(&self, pc_id: String, level: u8);
    /// The PC's mouse or keyboard on the mirrored screen (only while this
    /// phone offers `mirror.input`) or an app window. Return quickly.
    fn mirror_input(&self, pc_id: String, session: u32, input: MirrorInputEvent);
    /// The PC's mouse came over the edge of its screen (#107), at the phone's
    /// `edge` ("left", "right", "top" or "bottom"), `y` (0 to 1) of the way
    /// down, or across on the last two: show a pointer there (Elevated), or
    /// say why not. Not on the main thread; may take a second.
    fn pointer_enter(&self, pc_id: String, edge: String, y: f32) -> PointerEntry;
    /// The PC's mouse moved by `dx`, `dy` counts with `buttons` held (bits:
    /// 1 left, 2 right, 4 middle) and the wheel turned `wheel` notches. Return quickly.
    fn pointer_move(&self, pc_id: String, dx: i32, dy: i32, buttons: u8, wheel: i8);
    /// Where the pointer is; None when it isn't showing.
    fn pointer_where(&self, pc_id: String) -> Option<PointerPosition>;
    /// The PC's mouse went back to the PC: put the pointer away.
    fn pointer_leave(&self, pc_id: String);
    /// A PC asked for this phone's camera as a webcam: start streaming (or
    /// ask the user) and call `webcam_open`. False if it can't or the user
    /// declined.
    fn webcam_requested(&self, pc_id: String, options: WebcamOptions) -> bool;
    /// The PC stopped watching the webcam stream.
    fn webcam_stop_requested(&self, pc_id: String);
    /// A PC asked for this phone's microphone (`docs/protocol/mic.md`): ask
    /// the user, then stream with `mic_open`. False if it couldn't ask.
    fn mic_requested(&self, pc_id: String) -> bool;
    /// The PC stopped listening to this phone's microphone: stop recording.
    fn mic_stop_requested(&self, pc_id: String);
    /// PC `pc_id` asks for something "Mirroring and control only while I'm
    /// near" covers while this phone can't tell if it's near: ask "Allow
    /// once?" and block until answered (`what`: `mirror`, `app_window`,
    /// `sound`, `camera`, `microphone`, `storage`, `photo_delete`,
    /// `phone_toggle`). False refuses.
    fn proximity_allow_once(&self, pc_id: String, pc_name: String, what: String) -> bool;
    /// A PC asked for call `call_id`'s sound (`call.audio.start`): get ready
    /// to carry it, then stream with `call_audio_open`. False refuses.
    fn call_audio_requested(&self, pc_id: String, call_id: String) -> bool;
    /// A PC asked which apps are in a voice chat now.
    fn call_audio_apps(&self, pc_id: String) -> Vec<VoiceChatApp>;
    /// A PC asked for an app's voice chat: the app `pkg`, or the app
    /// call `call_id`. False if the phone can't reach its sound.
    fn call_audio_app_requested(&self, pc_id: String, pkg: Option<String>, call_id: Option<String>) -> bool;
    /// The PC stopped taking the call's sound: give it back to the phone.
    fn call_audio_stop_requested(&self, pc_id: String);
    /// The PC needs a fresh H.264 keyframe on the webcam stream.
    fn webcam_keyframe_requested(&self, pc_id: String);
    /// A PC asked to change how the camera focuses, exposes and balances
    /// white (`webcam.control`): change all of it or none, and answer with
    /// what the camera can do now and where its controls are. Only asked
    /// while this phone offers `camera.controls`.
    fn webcam_control_requested(
        &self,
        pc_id: String,
        control: WebcamControlRequest,
    ) -> Result<WebcamControlsInfo, WebcamControlFailure>;
    /// A PC asked this phone to capture a photo or scan a document (`mode` is
    /// `"photo"` or `"scan"`). Return `true` if the capture UI was launched.
    fn camera_capture_requested(&self, pc_id: String, request_id: String, mode: String) -> bool;
    /// The PC cancelled an in-flight Continuity Camera capture request.
    fn camera_capture_cancelled(&self, pc_id: String, request_id: String);
    /// A PC asked for the apps it may open in windows (launchable ones);
    /// with `with_off`, also the launchable ones turned off, marked `off`.
    fn phone_apps(&self, with_off: bool) -> Vec<PhoneApp>;
    /// A PC asked for sharper icons of up to 16 of those apps
    /// (`mirror.apps.icons`), only when this phone offers it: one entry for
    /// each, under the same `pkg` and `user_id`, blank when there's no icon.
    fn phone_app_icons(&self, apps: Vec<AppIconKey>) -> Vec<PhoneAppIcon>;
    /// A PC asked for every app of the phone's main user (#762), only when
    /// this phone offers `mirror.apps.all`: preinstalled ones and ones
    /// without an icon too, turned off and removed ones, each marked. No
    /// icons needed.
    fn all_phone_apps(&self) -> Vec<PhoneApp>;
    /// A PC asked for the latest conversations, newest first.
    fn sms_threads(&self, limit: u32) -> Result<Vec<SmsThread>, ReadFailure>;
    /// A PC asked for a conversation's messages before `before` (Unix ms;
    /// the latest when null), newest first.
    fn sms_messages(
        &self,
        thread: String,
        before: Option<i64>,
        limit: u32,
    ) -> Result<Vec<SmsMessage>, ReadFailure>;
    /// A PC asked for the conversations after `before`, newest first and, of one date, from the
    /// higher number down; only when this phone offers `sms.history`.
    fn sms_threads_before(&self, before: SmsPlace, limit: u32) -> Result<Vec<SmsThread>, ReadFailure>;
    /// A PC asked for the conversations with exactly `people`, their numbers however they're
    /// written; only when this phone offers `sms.history`.
    fn sms_threads_with(&self, people: Vec<String>) -> Result<Vec<SmsThread>, ReadFailure>;
    /// A PC looks for `text` in every message: those that have it, after `before`, newest first
    /// and, of one date, picture messages before texts, then from the higher number down; and the
    /// conversations they're in. Only when this phone offers `sms.history`.
    fn sms_search(
        &self,
        text: String,
        before: Option<SmsPlace>,
        limit: u32,
    ) -> Result<SmsResults, ReadFailure>;
    /// A PC asked to send a text (checked: 1-20 recipients, not empty).
    /// False if it couldn't be sent.
    fn sms_send(&self, to: Vec<String>, body: String) -> bool;
    /// A PC asked to send a text or MMS with optional image attachments.
    /// False if it couldn't be sent.
    fn send_sms_with_attachments(
        &self,
        to: Vec<String>,
        body: String,
        attachments: Vec<SmsAttachment>,
    ) -> bool;
    /// A PC asked which SIMs this phone texts from (#474).
    fn sms_sims(&self) -> Vec<CallSim>;
    /// Like `send_sms_with_attachments`, on the SIM `sim` (an id from `sms_sims`).
    fn sms_send_on(
        &self,
        to: Vec<String>,
        body: String,
        attachments: Vec<SmsAttachment>,
        sim: String,
    ) -> bool;
    /// A PC asked for one group text (MMS) to everyone in `to`, at least two
    /// numbers, on the SIM `sim` or the default (#720; offered as
    /// `sms.group`). False if it couldn't be sent.
    fn sms_send_group(
        &self,
        to: Vec<String>,
        body: String,
        attachments: Vec<SmsAttachment>,
        sim: Option<String>,
    ) -> bool;
    /// A PC asked to mark the received texts of the conversation `thread`
    /// (the phone's number for it) read in the phone's own messages. False
    /// if the phone couldn't.
    fn sms_mark_read(&self, thread: String) -> bool;
    /// A PC asked to mark the latest received text of the conversation
    /// `thread` (or the received text `message` names) unread in the phone's
    /// own messages. False if the phone couldn't.
    fn sms_mark_unread(&self, thread: String, message: Option<String>) -> bool;
    /// A PC asked, after its user chose to, to delete the conversation
    /// `thread` (`messages` empty) or just those of its messages (ids from the
    /// phone's message list) from the phone's own messages. For a whole
    /// conversation `before` is the date (ms) of the newest message the PC
    /// showed: later ones stay. False if the phone couldn't delete them all.
    fn sms_delete(&self, thread: String, messages: Vec<String>, before: Option<i64>) -> bool;
    /// A PC asked for a message's attachment; null when it's gone.
    fn sms_part(&self, id: String) -> Option<SmsPartData>;
    /// A PC's backup asked for up to `limit` whole rows of `set` whose number
    /// (`_id`) is greater than `after`, in increasing order (#755). Only reads.
    /// `readable` false without the permission; null when reading failed.
    fn backup_rows(&self, set: BackupSet, after: i64, limit: u32) -> Option<BackupPage>;
    /// A PC's backup asked for a picture message part's bytes: its whole size
    /// and at most `max` bytes from `offset` (none past the end); null when
    /// it's gone or can't be read.
    fn backup_part(&self, id: i64, offset: u64, max: u32) -> Option<BackupPartChunk>;
    /// A PC's backup asked for up to `limit` contacts, as vCards, whose number
    /// (`_id`) is greater than `after`, in increasing order (#1591). Only
    /// reads. With `seen`, a mark given earlier, and nothing changed since,
    /// only `same`. `readable` false without the permission; null when
    /// reading failed.
    fn backup_contacts(&self, after: i64, limit: u32, seen: Option<String>) -> Option<BackupContactsPage>;
    /// A PC asked to change one of this phone's quick settings (`id`: `"dnd"`,
    /// `"ringer"`, `"flashlight"`, `"volume"`, `"brightness"`, `"wifi"`,
    /// `"bluetooth"`, `"location"`, `"ring_volume"`, `"notification_volume"`,
    /// `"alarm_volume"`, `"auto_brightness"`). False if the phone couldn't.
    fn set_phone_toggle(&self, id: String, value: PhoneToggleValue) -> bool;
    /// A PC shows this phone's wallpaper on its Home: read the home-screen
    /// wallpaper and shrink it to a JPEG (see [`PhoneWallpaper`]). Called off
    /// the main thread.
    fn phone_wallpaper(&self) -> PhoneWallpaper;
    /// Unlock the PC with this phone (ADR 0009), enrolling: ask the owner
    /// ("Let `pc_name` unlock with your fingerprint for `user_name`?"); after a
    /// strong biometric, encrypt `key` with a Keystore key for `pc` and `user`
    /// that needs a strong biometric for every use and is invalidated by a new
    /// fingerprint. Return it encrypted (IV included). Blocks until answered
    /// (the core gives up after 90 s).
    fn unlock_wrap(
        &self,
        pc: String,
        pc_name: String,
        user_name: String,
        user: String,
        key: Vec<u8>,
    ) -> Result<Vec<u8>, UnlockRefusal>;
    /// Unlock the PC with this phone: show "Unlock `pc_name` for
    /// `user_name`?"; after a strong biometric, decrypt `wrapped` with that
    /// Keystore key and return the key. Blocks until answered (30 s).
    fn unlock_unwrap(
        &self,
        pc: String,
        pc_name: String,
        user_name: String,
        user: String,
        wrapped: Vec<u8>,
    ) -> Result<Vec<u8>, UnlockRefusal>;
    /// Unlock the PC with this phone: delete the Keystore keys kept for `pc`
    /// (for `user`, or all of them).
    fn unlock_forget(&self, pc: String, user: Option<String>);
    /// Enroll a biometric-bound Linux unlock key and return the uncompressed P-256 point.
    fn linux_unlock_enroll(
        &self,
        pc: String,
        pc_name: String,
        user_name: String,
        uid: u32,
        timeout_ms: u64,
        attempt: Arc<LinuxUnlockAttempt>,
    ) -> Result<Vec<u8>, UnlockRefusal>;
    /// Prompt using the confirmed enrollment, then return a DER ECDSA signature.
    fn linux_unlock_sign(
        &self,
        pc: String,
        uid: u32,
        transcript: Vec<u8>,
        attempt: Arc<LinuxUnlockAttempt>,
    ) -> Result<Vec<u8>, UnlockRefusal>;
    /// Forget one Linux account or all Linux unlock keys for this paired PC.
    fn linux_unlock_forget(&self, pc: String, uid: Option<u32>);
    /// A PC asked to list a folder in this phone's storage (`""` is root).
    fn storage_list(&self, path: String) -> Result<Vec<StorageEntry>, StorageFailure>;
    /// What tells the storage `path` is on from another, such as an SD card's own ID, or
    /// none when Android doesn't say.
    fn storage_id(&self, path: String) -> Option<String>;
    /// How much room the storage `path` is on has, or none when Android doesn't say.
    fn storage_space(&self, path: String) -> Option<StorageSpace>;
    /// A PC asked to open a file in this phone's storage for ranged reading.
    fn storage_open_read(&self, path: String) -> Result<StorageReadFile, StorageFailure>;
    /// A folder on the same storage as `path` to keep an upload in until it's
    /// whole, or none to use the app's own folder (it's copied over then).
    fn storage_staging_dir(&self, path: String) -> Option<String>;
    /// A PC finished uploading a file to `staged_path`: move/copy it into
    /// `path` in this phone's storage.
    fn storage_write(
        &self,
        path: String,
        staged_path: String,
        modified: Option<i64>,
    ) -> Result<StorageWriteDone, StorageFailure>;
    /// A PC asked to create a folder at `path` in this phone's storage.
    fn storage_mkdir(&self, path: String) -> Result<(), StorageFailure>;
    /// A PC asked to rename or move `from` to `to` in this phone's storage.
    /// With `replace`, a file already at `to` is replaced (never a folder);
    /// without it, anything at `to` refuses the rename.
    fn storage_rename(&self, from: String, to: String, replace: bool) -> Result<(), StorageFailure>;
    /// A PC asked to delete `path` in this phone's storage (`confirmed`: the
    /// PC user confirmed permanent deletion if trash isn't available).
    fn storage_delete(&self, path: String, confirmed: bool) -> Result<(), StorageFailure>;
    /// A PC asked to delete the folder at `path` only if nothing at all is in it.
    fn storage_remove_empty_folder(&self, path: String) -> Result<(), StorageFailure>;
    /// A PC asked for a small JPEG thumbnail (<= 32 KiB, ~256 px) of a photo or
    /// video at `path` in this phone's storage (`storage.thumb`).
    fn storage_thumb(&self, path: String) -> Result<Vec<u8>, StorageFailure>;
    /// A paired phone this device lets in uses it as its touchpad and
    /// keyboard target (#651). False when it couldn't take it (no Elevated).
    fn device_input(&self, peer: String, input: DeviceInput) -> bool;
}

/// Encrypts the device key at rest (Android: a Keystore key, iOS: one in the
/// Keychain).
#[uniffi::export(with_foreign)]
pub trait KeyProtector: Send + Sync {
    fn protect(&self, plaintext: Vec<u8>) -> Result<Vec<u8>>;
    fn unprotect(&self, ciphertext: Vec<u8>) -> Result<Vec<u8>>;
}

/// Receives core events on a core thread. Hand them off; don't block.
#[uniffi::export(with_foreign)]
pub trait EventListener: Send + Sync {
    fn on_event(&self, event: Event);
}
