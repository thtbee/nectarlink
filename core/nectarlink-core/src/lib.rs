// SPDX-License-Identifier: MPL-2.0
//! The NectarLink engine: device identity, pairing, sessions with paired
//! devices, and storage. Shared by the Windows and Android apps.
//!
//! The entry point is [`Node`]. Commands are async methods; everything that
//! changes is reported as a [`NodeEvent`]. See
//! `docs/architecture/core-api.md` for the design.

mod actions;
#[cfg_attr(not(feature = "adb"), allow(dead_code, unused_imports))]
mod adb_proof;
pub mod backup;
pub mod beacon;
pub mod bluetooth;
mod call_audio;
mod calls;
mod chat;
pub mod clip_kind;
mod clipboard;
pub mod clipboard_history;
mod config;
mod congestion;
mod contacts;
pub mod continuity_camera;
mod data_key;
pub mod deck;
pub mod diag;
mod diag_ask;
#[cfg(target_os = "linux")]
pub mod direct_network;
pub mod doorbell;
// Without the adb feature, what only a PC's side uses is left over.
#[cfg_attr(not(feature = "adb"), allow(dead_code, unused_imports))]
pub(crate) mod elevated_usb;
mod error;
mod events;
pub mod features;
pub mod handoff;
mod hotspot;
mod identity;
pub mod input_drops;
pub mod iphone_bridge;
pub mod iphone_texts;
mod link_test;
pub mod linux_unlock;
pub mod localsend;
mod loopback;
mod media;
pub mod mic;
mod mirror;
mod node;
mod notifications;
pub mod otp;
mod pairing;
pub mod palette;
mod path_choice;
mod pen;
mod phone_screen;
mod photos;
mod pkarr;
pub mod play_on_phone;
mod pointer;
pub mod proximity;
pub mod relays;
pub mod remote;
mod resync;
mod ring;
pub mod secure_desktop;
pub mod send_helper;
mod session;
mod sms;
pub mod state_file;
pub mod storage;
mod store;
#[cfg(feature = "test-support")]
mod test_support;
#[cfg(feature = "test-support")]
pub use test_support::{ClosedBy, Hold, SessionEnd};
pub mod threads;
pub mod timeline;
mod tls;
pub mod toggles;
mod traffic;
mod transfer;
mod typed_late;
pub mod unlock;
#[cfg_attr(not(feature = "adb"), allow(dead_code, unused_imports))]
pub mod usb;
mod usb_net;
pub mod wallpaper;
pub mod web_share;
pub mod webcam;
pub mod whats_new;
mod wifi_share;

pub use actions::{PC_WAKE, PowerAction};
/// What stops a fetch ([`StorageFetchOptions::cancel`]).
pub use tokio_util::sync::CancellationToken;
/// Text or bytes wiped from memory once they go: a Wi-Fi password, on its way through an app.
pub use zeroize::Zeroizing;
/// Offered by PCs that can hibernate right now.
pub const PC_HIBERNATE: &str = nectarlink_protocol::messages::pc_power::HIBERNATE;
/// Offered by PCs a phone may shut down.
pub const PC_SHUTDOWN: &str = nectarlink_protocol::messages::pc_power::SHUTDOWN;
/// A PC can restart on a paired phone's request.
pub const PC_RESTART: &str = nectarlink_protocol::messages::pc_power::RESTART;
/// A PC can turn its screens off on a paired phone's request.
pub const PC_SCREEN_OFF: &str = nectarlink_protocol::messages::pc_power::SCREEN_OFF;
/// Whether this build plays a phone's sound sent as Opus: the `opus` feature,
/// which brings the decoder (#1043). An app offers [`MIRROR_AUDIO_OPUS`] only
/// when it does, or the phone's Opus sound would end as a format it can't play.
pub const PLAYS_OPUS: bool = cfg!(feature = "opus");
pub use calls::CallCommand;
pub use clip_kind::{
    ClipKind, ClipSuggestion, classify_clip, maps_web_url, percent_encode, tracking_search_url,
};
pub use clipboard::{Copied, same_picture};
pub use clipboard_history::{
    ClipboardHistoryEntry, ClipboardItemKind, MAX_CLIPBOARD_AGE_SECS, MAX_CLIPBOARD_HISTORY,
};
pub use config::{Congestion, DEFAULT_PORT, NodeConfig, NoopPlatform, Platform, StartEmpty, TransportTuning};
pub use data_key::{DataKey, KEY_STORE_FILES, reseal_file};
pub use deck::{
    COMMANDS_TOGGLE as DECK_COMMANDS_TOGGLE, DECK_ACTIONS, DeckAction, DeckConfig, DeckLayout, DeckPage,
    DeckPageConfig, DeckPress, DeckState, DeckTile, DeckTileConfig, INPUT_TOGGLE as DECK_INPUT_TOGGLE,
    MAX_DECK_ID_BYTES, MAX_DECK_LABEL_BYTES, MAX_DECK_PAGES, MAX_DECK_TILES_PER_PAGE, MAX_MACRO_DELAY_MS,
    MAX_MACRO_STEPS, MAX_MACRO_TOTAL_DELAY_MS, MacroStep, PC_AUDIO, PC_AUDIO_OUTPUTS, PC_BRIGHTNESS,
    PC_RADIOS, PcBacklight, PcOutput, deck_colors, deck_icons, deck_kinds, format_shortcut,
    is_valid_app_path, is_valid_command, is_valid_deck_id, is_valid_http_url, is_valid_shortcut,
    is_valid_snippet,
};
pub use diag_ask::{PeerLog, PeerPart};
pub use error::{Error, QueueFullError, QueueFullKind, Result, Side};
pub use events::{
    ConnectionPath, DiscoveredDevice, LinkState, NodeEvent, PairedDevice, PairingEvent, PairingFailure,
    PairingUnreached,
};
pub use features::{CapabilityMatrix, FeatureState};
pub use handoff::{
    HandoffKind, HandoffLink, address_to_geo_uri, extract_handoff_link, format_video_timestamp,
    geo_to_maps_https, is_safe_handoff_document, parse_video_timestamp, timeline_link_title_and_detail,
    with_video_timestamp,
};
pub use identity::{
    KeyProtector, PlainKeyProtector, default_protector, install_id_from, opens_device_key, seal_device_key,
    set_device_key_aside, stored_key_method, unseal_device_key,
};
pub use link_test::{LinkTest, ThroughputSkipped};
pub use localsend::{
    LOCALSEND_DEFAULT_PORT, LOCALSEND_MULTICAST_ADDR, LOCALSEND_PROTOCOL_VERSION, LocalSendPeer,
    peer_device_id as localsend_peer_device_id,
};
pub use loopback::stay_on_loopback;
pub use media::{MediaAction, MediaError};
pub use mic::{MicSink, TOGGLE as MIC_TOGGLE};
pub use mirror::{
    ASKS_FIRST, AppManageError, AppManageRefusal, CONNECTION_LOST as MIRROR_CONNECTION_LOST, MirrorEndReason,
    MirrorSend, MirrorSink, MirrorStream, PC_CAMERA_TOGGLE, PC_MIRROR_TOGGLE, PC_SCREEN_TOGGLE,
    PHONE_ASLEEP as MIRROR_PHONE_ASLEEP, PcViewAnswer,
};
#[cfg(feature = "adb")]
pub use nectarlink_adb::{
    configured_server as configured_adb_server, locate_adb, server_answers as adb_server_answers,
    start_server as start_adb_server,
};
pub use nectarlink_protocol::messages::clip::{
    IMAGE_TYPES as CLIP_IMAGE_TYPES, MAX_IMAGE_BYTES as CLIP_MAX_IMAGE_BYTES,
};
pub use nectarlink_protocol::{
    DeviceId, PacketKind,
    messages::{
        AppIconKey, AppIconsGet, AppIconsList, AudioOutputDevice, Battery, CLIP_MAX_BYTES, CallAudioApp,
        CallAudioApps, CallControls, CallLogEntry, CallSim, CallSims, CallState, CameraCaptureCancel,
        CameraCaptureMode, CameraCaptureOk, CameraCaptureRequest, CameraCaptureResultMeta, Contact,
        ContactNumber, DeviceInfo, DeviceKind, LivePoint, LiveSegment, LockScreen, MediaPlayer,
        MirrorAudioConfig, MirrorConfig, MirrorDisplay, MirrorInput, MirrorMonitor, MirrorMouse, MirrorPower,
        MirrorResize, MirrorRotate, MirrorStart, MirrorWindow, Notification, NotificationAction,
        NotificationChatMessage, NotificationConversation, NotificationLive, PcAudioSet, PcRadioSet,
        PcWakeInfo, PhoneApp, PhoneAppIcon, PhoneToggleSet, PhoneToggleValue, PhoneToggles, PhotoAlbum,
        PhotoBackupState, PhotoBackupStep, PhotoItem, PhotoItems, PhotoNew as Photo, PhotoThumb, PointerAt,
        PointerEdge, PointerMove, PointerScreen, PowerLevel, ScreenCorners, ScreenRect, ScreenShape,
        SmsAttachment, SmsFound, SmsMessage, SmsPart, SmsPlace, SmsResults, SmsThread, StorageChanged,
        StorageDelete, StorageEntries, StorageEntry, StorageList, StorageMkdir, StorageRead, StorageReadMeta,
        StorageRename, StorageSpace, StorageThumb, StorageThumbData, StorageVersion, StorageWriteAccept,
        StorageWriteDone, StorageWriteOffer, TaskNotify, TouchAction, WatchFile, WebcamConfig, WebcamControl,
        WebcamControlState, WebcamControls, WebcamExposureCaps, WebcamFocusCaps, WebcamPicture, WebcamStart,
        WebcamWhiteBalanceCaps, app_key, app_manage,
        calls::{
            AUDIO as CALLS_AUDIO, AUDIO_APP as CALLS_AUDIO_APP, AUDIO_RATE as CALLS_AUDIO_RATE,
            AUDIO_TEST as CALLS_AUDIO_TEST, CONTROL as CALLS_CONTROL, DIAL as CALLS_DIAL,
            IN_CALL as CALLS_IN_CALL, LOG as CALLS_LOG, SHOW as CALLS_SHOW, SILENCED as CALLS_SILENCED,
            SIMS as CALLS_SIMS, STATE as CALLS_STATE,
        },
        contacts::{READ as CONTACTS_READ, SHOW as CONTACTS_SHOW},
        continuity_camera::{
            CAPTURE as CAMERA_CAPTURE, MAX_IMAGE_BYTES as CAMERA_CAPTURE_MAX_IMAGE_BYTES,
            RECEIVE as CAMERA_CONTINUITY,
        },
        format_mac, ipv4_broadcast, is_app_key, is_icon_rev, is_package_name, is_valid_hd_icon,
        is_valid_storage_dir_path, is_valid_storage_id, is_valid_storage_name, is_valid_storage_path,
        magic_packet,
        media_watch::{MAX_READ as MEDIA_WATCH_MAX_READ, STREAM as MEDIA_STREAM, WATCH as MEDIA_WATCH},
        mic::{LISTEN as MIC_LISTEN, STREAM as MIC_STREAM},
        mirror::{
            APP_CONTINUE as MIRROR_APP_CONTINUE, APP_ICONS as MIRROR_APP_ICONS,
            APP_LIST_ALL as MIRROR_APP_LIST_ALL, APP_MANAGE as MIRROR_APP_MANAGE,
            APP_PROFILES as MIRROR_APP_PROFILES, AUDIO as MIRROR_AUDIO, AUDIO_OPUS as MIRROR_AUDIO_OPUS,
            AUDIO_PLAYBACK as MIRROR_AUDIO_PLAYBACK, AV1 as MIRROR_AV1, CAMERA as MIRROR_CAMERA,
            CAPTURE as MIRROR_CAPTURE, CAPTURE_PC as MIRROR_CAPTURE_PC,
            CAPTURE_PHONE as MIRROR_CAPTURE_PHONE, CAPTURE_SOUND as MIRROR_CAPTURE_SOUND,
            DESKTOP as MIRROR_DESKTOP, DESKTOP_APP as MIRROR_DESKTOP_APP,
            DESKTOP_CLOSED as MIRROR_DESKTOP_CLOSED, DESKTOP_LOCKED as MIRROR_DESKTOP_LOCKED,
            DESKTOP_NO_DISPLAY as MIRROR_DESKTOP_NO_DISPLAY, DESKTOP_NO_HOME as MIRROR_DESKTOP_NO_HOME,
            DESKTOP_NO_WINDOWS as MIRROR_DESKTOP_NO_WINDOWS, DISPLAYS as MIRROR_DISPLAYS,
            H264 as MIRROR_H264, H265 as MIRROR_H265, HD_ICON_PX as MIRROR_HD_ICON_PX, HEVC as MIRROR_HEVC,
            INPUT as MIRROR_INPUT, INPUT_MOUSE as MIRROR_INPUT_MOUSE, LISTEN as MIRROR_LISTEN,
            LISTEN_ASK as MIRROR_LISTEN_ASK, LOCK as MIRROR_LOCK, MAX_APP_USER as MIRROR_MAX_APP_USER,
            MAX_HD_ICON_BYTES as MIRROR_MAX_HD_ICON_BYTES, MAX_ICON_BATCH as MIRROR_MAX_ICON_BATCH,
            MAX_POINTER as MIRROR_MAX_POINTER, MAX_TEXT_BYTES as MIRROR_MAX_TEXT_BYTES,
            MONITOR as MIRROR_MONITOR, MONITOR_EDGE as MIRROR_MONITOR_EDGE,
            NOTICE_ASKS_FIRST as MIRROR_NOTICE_ASKS_FIRST, NOTICE_CANT_ASK as MIRROR_NOTICE_CANT_ASK,
            NOTICE_DECLINED as MIRROR_NOTICE_DECLINED, NOTICE_ENTER_BY_SEND as MIRROR_NOTICE_ENTER_BY_SEND,
            NOTICE_INPUT_BLOCKED as MIRROR_NOTICE_INPUT_BLOCKED,
            NOTICE_MIC_IN_USE as MIRROR_NOTICE_MIC_IN_USE,
            NOTICE_PC_CAPTURE_FAILED as MIRROR_NOTICE_PC_CAPTURE_FAILED,
            NOTICE_PC_DESKTOP_BACK as MIRROR_NOTICE_PC_DESKTOP_BACK,
            NOTICE_PC_IN_USE as MIRROR_NOTICE_PC_IN_USE, NOTICE_PC_LOCKED as MIRROR_NOTICE_PC_LOCKED,
            NOTICE_PC_REFUSED as MIRROR_NOTICE_PC_REFUSED,
            NOTICE_PC_SECURE_SCREEN as MIRROR_NOTICE_PC_SECURE_SCREEN,
            NOTICE_SCREEN_LIT_ALERT as MIRROR_NOTICE_SCREEN_LIT_ALERT,
            NOTICE_SCREEN_LIT_HERE as MIRROR_NOTICE_SCREEN_LIT_HERE,
            NOTICE_SEND_NEEDS_ASSIST as MIRROR_NOTICE_SEND_NEEDS_ASSIST,
            NOTICE_WEBCAM_IN_USE as MIRROR_NOTICE_WEBCAM_IN_USE,
            NOTIFICATION_LINK as MIRROR_NOTIFICATION_LINK, OPUS as MIRROR_OPUS,
            OPUS_RATE as MIRROR_OPUS_RATE, PCM as MIRROR_PCM, PEN as MIRROR_PEN, POINTER as MIRROR_POINTER,
            POINTER_EDGES as MIRROR_POINTER_EDGES, POINTER_MOTION as MIRROR_POINTER_MOTION,
            RESIZE_DPI as MIRROR_RESIZE_DPI, RESUME as MIRROR_RESUME, RUN as MIRROR_RUN,
            SCREEN as MIRROR_SCREEN, SCREEN_PICKUP as MIRROR_SCREEN_PICKUP, SOUND as MIRROR_SOUND,
            TOUCH_MULTI as MIRROR_TOUCH_MULTI, VIEW as MIRROR_VIEW, VIEW_ASK as MIRROR_VIEW_ASK,
            VIEW_PHONE as MIRROR_VIEW_PHONE, VIRTUAL_DISPLAY as MIRROR_VIRTUAL_DISPLAY,
            VOLUME as MIRROR_VOLUME, WINDOWS as MIRROR_WINDOWS,
        },
        mirror_keys, notify_limits, parse_app_key, parse_mac,
        photos::{
            MAX_GET_ITEMS as PHOTO_MAX_GET_ITEMS, MAX_PAGE as PHOTO_MAX_PAGE, MAX_READ as PHOTO_MAX_READ,
            MAX_THUMB_BATCH as PHOTO_MAX_THUMB_BATCH, MAX_THUMB_BYTES as PHOTO_MAX_THUMB_BYTES,
            READ as PHOTOS_READ, SHOW as PHOTOS_SHOW, STREAM as PHOTOS_STREAM,
        },
        platform::{ASSIST_BLOCKED as INPUT_ASSIST_BLOCKED, HARMONY as OS_HARMONY},
        ringer_modes, screen_limits,
        sms::{
            DELETE as SMS_DELETE, GROUP as SMS_GROUP, HISTORY as SMS_HISTORY, MARK_READ as SMS_MARK_READ,
            MARK_UNREAD as SMS_MARK_UNREAD, MAX_ATTACHMENT_BYTES as SMS_MAX_ATTACHMENT_BYTES,
            MAX_ATTACHMENTS as SMS_MAX_ATTACHMENTS, MAX_DELETE as SMS_MAX_DELETE,
            MAX_SEARCH_BYTES as SMS_MAX_SEARCH_BYTES, READ as SMS_READ, SEND as SMS_SEND, SHOW as SMS_SHOW,
            SIMS as SMS_SIMS,
        },
        storage::{
            MAX_THUMB_BYTES as STORAGE_MAX_THUMB_BYTES, MOUNT as STORAGE_MOUNT, READ as STORAGE_READ,
            THUMB as STORAGE_THUMB, THUMB_PX as STORAGE_THUMB_PX, WRITE as STORAGE_WRITE,
        },
        task_notify, toggle_ids,
        toggles::{
            AUTO_BRIGHTNESS as TOGGLES_AUTO_BRIGHTNESS, BLUETOOTH as TOGGLES_BLUETOOTH,
            BRIGHTNESS as TOGGLES_BRIGHTNESS, DND as TOGGLES_DND, FLASHLIGHT as TOGGLES_FLASHLIGHT,
            LOCATION as TOGGLES_LOCATION, PC_ACTIVE_OPT_IN as TOGGLES_PC_ACTIVE_OPT_IN,
            PC_ACTIVE_WANT as TOGGLES_PC_ACTIVE_WANT, READ as TOGGLES_READ, RINGER as TOGGLES_RINGER,
            SHOW as TOGGLES_SHOW, VOLUME as TOGGLES_VOLUME, VOLUMES as TOGGLES_VOLUMES, WIFI as TOGGLES_WIFI,
        },
        webcam::{
            ADDON_VCAM as WEBCAM_ADDON_VCAM, CAMERA_BACK as WEBCAM_CAMERA_BACK,
            CAMERA_FRONT as WEBCAM_CAMERA_FRONT, CONTROLS as WEBCAM_CONTROLS, H264 as WEBCAM_H264,
            H265 as WEBCAM_H265, HEVC as WEBCAM_HEVC, SCREEN as WEBCAM_SCREEN, STREAM as WEBCAM_STREAM,
            VIRTUAL as WEBCAM_VIRTUAL,
        },
    },
    pairing::PairingUri,
};
pub use node::{
    DataRetentionCounts, LanAnnouncement, Node, PeerDiagnostics, PeerPermissions, VISIT_BYTES, Visit,
};
pub use notifications::{
    CHAT_ID as NOTIFY_CHAT_ID, NotificationError, NotificationShown, SAME_PICTURES as NOTIFY_SAME_PICTURES,
    SHOW as NOTIFY_SHOW,
};
pub use palette::{
    ACHROMATIC_SEED_RGB, MAX_SAMPLE_SIDE, Palette as ThemePaletteMap, RolePalette, ThemeScheme,
    achromatic_scheme, downsample_rgb, downsample_rgba, extract_artwork_scheme_rgb,
    extract_artwork_scheme_rgba, scheme_from_seed_rgb, scheme_json, seed_from_grid, seed_from_pixels,
};
pub use pen::{PenContact, PenSample, PenTool};
pub use phone_screen::{
    MAX_SIZE as PHONE_SCREEN_MAX_SIZE, PhoneScreenAsk, PhoneScreenEnd, PhoneScreenLook, PhoneScreenQuestion,
    TOGGLE as PHONE_SCREEN_TOGGLE,
};
pub use photos::PhotoPart;
pub use play_on_phone::PlayOnPhone;
pub use pointer::{ERR_POINTER_BUSY, POINTER_BUSY};
pub use proximity::{
    Gates as ProximityGates, Level as ProximityLevel, PcBeacon, Radio as ProximityRadio,
    Reason as ProximityReason, ScanTarget as ProximityScanTarget, Settings as ProximitySettings,
    State as ProximityState, View as ProximityView,
};
pub use remote::{
    ACCESSIBILITY_REQUIRED, ButtonAction, ERR_ACCESSIBILITY_REQUIRED, INPUT_GAMEPAD, INPUT_GESTURES,
    INPUT_HOLD, INPUT_INJECT, INPUT_MAGNIFIER, INPUT_POSITIONS, INPUT_RUMBLE, KeyMod, MAGNIFIER_UNAVAILABLE,
    MagnifyAction, MouseButton, PAD_DRIVER_MISSING, PadRumble, PadState, RemoteHold, RemoteInput,
    SlideAction, TouchGesture, held_keys, key_positions, remote_keys,
};
pub use resync::Resync;
pub use secure_desktop::{
    INPUT_SECURE_DESKTOP, SdEnd, SdEnrollDone, SdEnrollEnd, SdEnrollHost, SdEnrollPhone, SdEnrollStart,
    SdHostHello, SdHostPayload, SdPacket, SdPhoneHello, SdPhonePayload, SecureDesktopError,
};
pub use session::is_lan_ip;
pub use storage::{
    FolderStorage, MAX_LISTED as MAX_STORAGE_LISTED, PC_FOLDERS_TOGGLE, StorageError, StorageFetchOptions,
    StorageFetchProgress, StorageFetched, StorageFolder, StorageReadFile, StorageSaveStarted,
    TOGGLE as STORAGE_TOGGLE,
};
#[cfg(feature = "perf-tests")]
pub use store::lock_timing;
pub use store::{
    CHAT_RETENTION_SECS, ChatMessageRecord, ChatThreadRecord, DataFit, MAX_CHAT_MESSAGES_PER_THREAD,
    MAX_CHAT_THREADS_PER_PEER, MAX_QUEUE_ACTIVE_BYTES, MAX_QUEUE_ACTIVE_ITEMS,
    MAX_QUEUE_CLIPBOARD_IMAGE_BYTES, NotSent, OfflineClipboardExpiry, QueueItem, QueueKind, QueuePayload,
    QueueStatus, QueuedFileSpec, RestoredStorage, TRIAL_FOLDER, file_mtime_ms,
};
pub use timeline::{
    DEFAULT_TIMELINE_MAX_DAYS, DEFAULT_TIMELINE_MAX_ENTRIES, DEFAULT_TIMELINE_PAGE_LIMIT, FileDetail,
    FileDetailKind, MAX_TIMELINE_PAGE_LIMIT, NoteState, SessionKind, TimelineEntry, TimelineKind,
    TimelinePage, TimelineQuery, TimelineRetention, format_clip_display,
};
pub use traffic::KindTraffic as LinkTraffic;
pub use transfer::{
    Direction, FileSource, INCOMING_STAGING_DIR, OutgoingFile, RECORDER, RecordingMarker, Transfer,
    TransferFailure, TransferState, incoming_staging_sub_dir, is_from_app, mark_from_elsewhere,
    outgoing_paths, safe_file_name, save_received, storable_name,
};
pub use typed_late::TOO_LATE as TYPED_TOO_LATE;
#[cfg(feature = "adb")]
pub use usb::{AdbLook, AdbPairing, AdbPhone, DEFAULT_ADB_ADDR, ForwardOwner, ProvedAdb};
pub use usb::{AdbProbeAnswer, DEFAULT_USB_PORT, USB_PORT_COUNT};
pub use wallpaper::Wallpaper;
pub use webcam::{TOGGLE as WEBCAM_TOGGLE, WebcamControlRefusal, WebcamSink};
pub use wifi_share::{
    JOIN as WIFI_JOIN, OFFER_TTL as WIFI_OFFER_TTL, TOGGLE as WIFI_SHARE_TOGGLE, WifiNetwork, WifiOfferId,
    WifiOffered, WifiOutcome, WifiRefusal, WifiSecurity, WifiShareEnd, shown_ssid,
};

pub(crate) fn device_id(key: &iroh::PublicKey) -> DeviceId {
    DeviceId(*key.as_bytes())
}

pub(crate) fn public_key(id: &DeviceId) -> Result<iroh::PublicKey> {
    iroh::PublicKey::from_bytes(id.as_bytes()).map_err(|_| Error::Protocol("invalid device ID".into()))
}

pub(crate) fn now_unix() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or_default()
}

pub(crate) fn now_unix_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or_default()
}

/// Whether this version can use the data in `data_dir`, which a newer one may have changed.
/// Changes nothing. For an updater that wants to go back to this version.
pub fn data_fit(data_dir: &std::path::Path) -> Result<DataFit> {
    store::data_fit(data_dir)
}

/// Copies the database in `data_dir`, which may be in use, into the folder `to`, for a newer
/// version to try itself on. Nothing when there's none yet.
pub fn copy_database(data_dir: &std::path::Path, to: &std::path::Path) -> Result<()> {
    store::copy_database(data_dir, to)
}

/// Opens the database copied into `dir` ([`copy_database`]), which upgrades it, and closes it.
pub fn upgrade_copy(dir: &std::path::Path) -> Result<()> {
    store::Store::open(dir).map(drop)
}

/// Adds a made-up paired phone to the store in `data_dir`, so the desktop
/// app's UI check (`--ui-check`, in a throwaway data folder) also loads the
/// pages that only show with a phone. It never connects. Not for a real data
/// folder.
#[doc(hidden)]
pub fn add_ui_check_phone(data_dir: &std::path::Path) -> Result<DeviceId> {
    let id = device_id(&iroh::SecretKey::from_bytes(&[7; 32]).public());
    let info = DeviceInfo {
        name: "UI check phone".into(),
        kind: DeviceKind::Phone,
        os: "android".into(),
        os_ver: "16".into(),
        model: Some("Pixel".into()),
        accent: None,
        screen: None,
        install_id: None,
        app: None,
    };
    store::Store::open(data_dir)?.upsert_peer(&id, &info, now_unix())?;
    Ok(id)
}

/// On Android: lets the network code read the phone's own DNS servers
/// (through Java), instead of falling back to public ones that some
/// networks block. Call once, before any [`Node`] starts.
///
/// # Safety
///
/// `java_vm` must be the process's `JavaVM` and `context` a JNI global
/// reference to the application `Context`; both must stay valid until the
/// process exits.
#[cfg(target_os = "android")]
#[allow(unsafe_code)]
pub unsafe fn install_android_context(java_vm: *mut std::ffi::c_void, context: *mut std::ffi::c_void) {
    // SAFETY: as this function's contract says.
    unsafe { iroh::dns::install_android_jni_context(java_vm, context) }
}
