// SPDX-License-Identifier: MPL-2.0

use super::*;
use serde::{Deserialize, Serialize};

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
    /// Offered by PCs a phone may ask to show its screen (`mirror.view.ask`).
    pub const VIEW_ASK: &str = "mirror.view.ask";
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
    /// Offered with [`VIRTUAL_DISPLAY`] by phones that size an app window's
    /// display by the `dpi` on `mirror.resize` (#1590). A PC sends such a
    /// phone its window's real pixels and `dpi`; any other phone gets twice
    /// the window's logical size and no `dpi`, as before.
    pub const RESIZE_DPI: &str = "mirror.resize.dpi";
    /// Offered with [`VIRTUAL_DISPLAY`] by phones whose app windows can go on
    /// with what the app has open on the phone (`continue_open` on
    /// `mirror.start`), and give it back when they close.
    pub const APP_CONTINUE: &str = "mirror.app_continue";
    /// Offered with [`VIRTUAL_DISPLAY`] by phones that show their whole desktop
    /// (Samsung DeX, Android's desktop mode) in a window: [`DESKTOP_APP`] as
    /// the `app` of `mirror.start`.
    pub const DESKTOP: &str = "mirror.desktop";
    /// The `app` that stands for the phone's desktop. No app has this name.
    pub const DESKTOP_APP: &str = "app.nectarlink.desktop";
    /// Why a phone ended its desktop, as the `reason` of `mirror.stop`: Android
    /// keeps one app to the whole display there, in place of windows.
    pub const DESKTOP_NO_WINDOWS: &str = "desktop_no_windows";
    /// The display was there, but the phone put no desktop on it.
    pub const DESKTOP_NO_HOME: &str = "desktop_no_home";
    /// Android refused the display.
    pub const DESKTOP_NO_DISPLAY: &str = "desktop_no_display";
    /// The phone is locked and nothing came up.
    pub const DESKTOP_LOCKED: &str = "desktop_locked";
    /// The desktop was there and is gone, and the apps on it with it.
    pub const DESKTOP_CLOSED: &str = "desktop_closed";
    /// Offered by phones that can show a PC again what it saw until the
    /// connection was lost, without asking anyone: `no_prompt` on
    /// `mirror.start` for the screen or an app window. A PC sends that to no
    /// other phone, which would ask its user.
    pub const RESUME: &str = "mirror.resume";
    /// Offered by devices that number each mirroring they ask for (`run`) and go
    /// by the numbers: a stop, a notice or a stream of an earlier one leaves the
    /// newer one alone. Counts only between two devices that both offer it.
    pub const RUN: &str = "mirror.run";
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
    /// Offered by phones that take the PC's mouse as a mouse (`mouse` in
    /// `mirror.input`, #1856): with the Elevated shell helper, which injects it.
    pub const INPUT_MOUSE: &str = "mirror.input.mouse";
    /// Offered by phones that take the `lock` key while mirroring is on for
    /// the PC, though it doesn't show their screen and its mouse isn't there
    /// (#1633). Others drop it then.
    pub const LOCK: &str = "mirror.lock";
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
    /// Offered by phones that send sharper app icons a batch at a time
    /// (`mirror.apps.icons`), and mark each app with its icon's `icon_rev`.
    pub const APP_ICONS: &str = "mirror.apps.icons";
    /// The longest side of a `mirror.apps.icons.list` icon, in pixels.
    pub const HD_ICON_PX: u32 = 96;
    /// A `mirror.apps.icons.list` icon (PNG), at most.
    pub const MAX_HD_ICON_BYTES: usize = 48 * 1024;
    /// Apps per `mirror.apps.icons` request, so their icons fit in one frame.
    pub const MAX_ICON_BATCH: usize = 16;
    /// Offered by phones that take the PC's mouse over the edge of its screen,
    /// with a pointer of their own (`pointer.*`, docs/protocol/mirror.md).
    pub const POINTER: &str = "mirror.pointer";
    /// Offered with [`POINTER`] by devices that take the mouse at their top or
    /// bottom edge too (`pointer.enter`), for a PC that has them above or below.
    pub const POINTER_EDGES: &str = "mirror.pointer.edges";
    /// Offered with [`POINTER`] by devices that take the mouse's moves as totals,
    /// in datagrams (`crate::pointer`).
    pub const POINTER_MOTION: &str = "mirror.pointer.motion";
    /// `mirror.notice`: the phone refuses the PC's taps and keys (on Xiaomi,
    /// until USB debugging (Security settings) is on).
    pub const NOTICE_INPUT_BLOCKED: &str = "input_blocked";
    /// `mirror.notice`: the PC asked for the app's Send (`mirror.input` key
    /// `send`), and the phone pressed a plain Enter, as Assist is off there.
    pub const NOTICE_SEND_NEEDS_ASSIST: &str = "send_needs_assist";
    /// `mirror.notice`: the PC's `enter` left its text in a box that has a Send
    /// button beside it, so the PC can ask whether Enter should send.
    pub const NOTICE_ENTER_BY_SEND: &str = "enter_by_send";
    /// `mirror.notice`: the phone asks its user first. For session 0 the PC
    /// wanted to type there without mirroring it, which it may not yet; for an
    /// app window nobody answered in time, and its `mirror.stop` follows.
    pub const NOTICE_ASKS_FIRST: &str = "asks_first";
    /// `mirror.notice` for an app window: the phone has no way to ask its user
    /// now (its notifications are off). The window's `mirror.stop` follows.
    pub const NOTICE_CANT_ASK: &str = "cant_ask";
    /// `mirror.notice` for session 0: the phone doesn't show the screen the PC
    /// waits for. Sent where a `mirror.stop` would end something else that is
    /// on as session 0.
    pub const NOTICE_DECLINED: &str = "declined";
    /// `mirror.notice`: the PC could not start or continue sharing its screen.
    pub const NOTICE_PC_CAPTURE_FAILED: &str = "pc_capture_failed";
    /// `mirror.notice`: the PC has no screen that a phone could use as a monitor
    /// of its own ([`MONITOR_PHONE`]): no virtual display driver, or a desktop
    /// that made none. It ends that view, as `pc_capture_failed` does.
    pub const NOTICE_PC_NO_MONITOR: &str = "pc_no_monitor";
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
    /// Offered by PCs that can show their screen, with its sound, to another
    /// PC that asks (docs/protocol/mirror.md §9): whether or not one may
    /// yet, as the PC asks its user. A PC asks only a PC that offers it.
    pub const CAPTURE_PC: &str = "mirror.capture.pc";
    /// Offered by PCs whose screen can serve another PC as one more monitor
    /// (`MirrorStart::monitor`): up to [`MONITOR_EDGE`] pixels, and on Linux
    /// with a screen of its own. A PC sends `monitor` only to one that offers it.
    pub const MONITOR: &str = "mirror.monitor";
    /// Offered by PCs that can serve a phone or tablet as a monitor of its own
    /// (`MirrorStart::monitor`, docs/protocol/mirror.md §9.3), allowed yet or not:
    /// on Linux only where the desktop makes new screens. A phone sends `monitor`
    /// only to one that offers it.
    pub const MONITOR_PHONE: &str = "mirror.monitor.phone";
    /// The longer side of a picture sent for a monitor, at most.
    pub const MONITOR_EDGE: u32 = 3840;
    /// Error code of a PC that asks its user before it shows another PC its
    /// screen: the video follows a yes, [`NOTICE_PC_REFUSED`] a no.
    pub const ERR_ASKING: &str = "ASKING";
    /// Error code of a PC that views the asking PC's screen itself: only one
    /// of two PCs shows the other its screen at a time.
    pub const ERR_VIEWS_YOU: &str = "VIEWS_YOU";
    /// Error code of a PC whose user stopped a view that asks to come back by
    /// itself ([`MirrorStart::no_prompt`]): the viewer waits for its own user.
    pub const ERR_STOPPED: &str = "STOPPED";
    /// Error code of a PC whose screen another device sees now, to a monitor that asks to
    /// come back by itself ([`MirrorStart::no_prompt`]): it waits, and asks again later.
    pub const ERR_IN_USE: &str = "IN_USE";
    /// `mirror.notice` for session 0, to a PC that uses this one's screen as a monitor:
    /// another device sees it now. The view ends, and may come back once that one is done.
    pub const NOTICE_PC_IN_USE: &str = "pc_in_use";
    /// `mirror.notice` for session 0: the PC's user said no to showing its
    /// screen (or, to a phone, its webcam), nobody answered, or the PC doesn't ask
    /// again yet.
    pub const NOTICE_PC_REFUSED: &str = "pc_refused";
    /// `mirror.notice` for session 0, from a PC to a phone whose camera or microphone
    /// stream it reset: another phone is its webcam, or its microphone.
    pub const NOTICE_WEBCAM_IN_USE: &str = "webcam_in_use";
    pub const NOTICE_MIC_IN_USE: &str = "mic_in_use";
    /// Offered by phones and tablets whose screen another phone or tablet can
    /// ask for (docs/protocol/mirror.md §10): their user answers each time.
    pub const CAPTURE_PHONE: &str = "mirror.capture.phone";
    /// Offered by phones and tablets that can see another one's screen.
    pub const VIEW_PHONE: &str = "mirror.view.phone";
    /// Error codes of a phone that doesn't put another phone's question up:
    /// it's locked, the two aren't directly on one network, there were too
    /// many questions, or it has no way to ask now.
    pub const ERR_PHONE_LOCKED: &str = "PHONE_LOCKED";
    pub const ERR_NOT_LOCAL: &str = "NOT_LOCAL";
    pub const ERR_ASK_LATER: &str = "ASK_LATER";
    pub const ERR_CANT_ASK: &str = "CANT_ASK";
    /// `mirror.notice` for session 0, from a phone to the phone or tablet that
    /// asked for its screen or sees it: why that's over.
    pub const NOTICE_PHONE_REFUSED: &str = "phone_refused";
    pub const NOTICE_PHONE_NO_ANSWER: &str = "phone_no_answer";
    pub const NOTICE_PHONE_LOCKED: &str = "phone_locked";
    pub const NOTICE_PHONE_STOPPED: &str = "phone_stopped";
    /// It ended by itself: half an hour is over, or nobody touched the phone.
    pub const NOTICE_PHONE_TIME_UP: &str = "phone_time_up";
    pub const NOTICE_PHONE_NOT_LOCAL: &str = "phone_not_local";
    pub const NOTICE_PHONE_CAPTURE_FAILED: &str = "phone_capture_failed";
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

/// Whether `rev` can be an icon's revision: 1 to 32 lowercase hex digits, so
/// it is also safe in a cache file's name.
pub fn is_icon_rev(rev: &str) -> bool {
    (1..=32).contains(&rev.len()) && rev.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Whether `png` is an icon `mirror.apps.icons.list` may carry: a PNG within
/// [`mirror::MAX_HD_ICON_BYTES`], at most [`mirror::HD_ICON_PX`] a side by its
/// header.
pub fn is_valid_hd_icon(png: &[u8]) -> bool {
    let side = 1..=mirror::HD_ICON_PX;
    png.len() <= mirror::MAX_HD_ICON_BYTES
        && png.starts_with(b"\x89PNG\r\n\x1a\n")
        && picture_size(std::io::Cursor::new(png))
            .is_some_and(|(width, height)| side.contains(&width) && side.contains(&height))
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
    /// Without `sound_only`, to a phone offering [`mirror::RESUME`]: the PC
    /// comes back by itself after a lost connection (#1877). The phone shows
    /// it only what it saw until then, and refuses rather than ask.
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
    /// The viewer shows it as a monitor of this size (`session == SCREEN`),
    /// sent to a PC that offers [`mirror::MONITOR`], or by a phone to one that
    /// offers [`mirror::MONITOR_PHONE`]; others ignore it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub monitor: Option<MirrorMonitor>,
    /// Go on with what [`MirrorStart::app`] has open on the phone instead of
    /// starting it anew beside that, and give it back when the window closes.
    /// Only with `app`, and only to a phone offering
    /// [`mirror::APP_CONTINUE`]; others ignore it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub continue_open: bool,
    /// Which one this is, by the side that asks: higher than any it asked for
    /// before. Only between devices that both offer [`mirror::RUN`]. It says
    /// what a stop is for and never allows anything.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run: Option<u64>,
}

/// The monitor another PC's screen is shown on ([`MirrorStart::monitor`]), in
/// its own pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct MirrorMonitor {
    pub width: u32,
    pub height: u32,
}

impl MirrorMonitor {
    /// A side of a monitor, in pixels.
    pub const SIDE: std::ops::RangeInclusive<u32> = 320..=16_384;

    pub fn is_valid(&self) -> bool {
        Self::SIDE.contains(&self.width) && Self::SIDE.contains(&self.height)
    }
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
            .field("monitor", &self.monitor)
            .field("continue_open", &self.continue_open)
            .field("run", &self.run)
            .finish()
    }
}

impl MirrorStart {
    /// Whether this asks for the phone's desktop ([`mirror::DESKTOP_APP`]).
    pub fn shows_desktop(&self) -> bool {
        self.app.as_deref() == Some(mirror::DESKTOP_APP)
    }

    /// The screen without an app, or an app with a session of its own.
    pub fn is_valid(&self) -> bool {
        // Only an app has something open to go on with.
        if self.continue_open && self.app.is_none() {
            return false;
        }
        // The desktop is the phone's own: nobody else's, and no notification opens it.
        if self.shows_desktop()
            && (self.continue_open || self.app_user.is_some() || self.notification_key.is_some())
        {
            return false;
        }
        // A monitor shows a whole screen.
        if self.monitor.is_some_and(|monitor| {
            !monitor.is_valid()
                || self.session != mirror::SCREEN
                || self.app.is_some()
                || self.watch.is_some()
                || self.window.is_some()
                || self.camera
                || self.sound_only
        }) {
            return false;
        }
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
    /// Ends the one with this number ([`MirrorStart::run`]) and those before it.
    /// Without it, whatever is on or asked for as `session`, in both directions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run: Option<u64>,
    /// With `run`: it comes from the device that was asked, whose screen or sound
    /// it is, so the number is the receiver's own.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub shared: bool,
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
    /// Which one it's about, by the receiver's number ([`MirrorStart::run`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run: Option<u64>,
}

impl MirrorNotice {
    pub fn is_valid(&self) -> bool {
        (1..=32).contains(&self.code.len()) && self.code.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')
    }
}

/// One of a PC's screens (`mirror.displays`).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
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
    /// The number its system's own settings show for it, when the PC can tell.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub number: Option<u32>,
    /// The monitor's name, such as "DELL U2723QE", when it has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Made by a driver, with no monitor behind it, so another PC can be that
    /// monitor. `None` from a PC that can't tell.
    #[serde(default, rename = "virtual", skip_serializing_if = "Option::is_none")]
    pub is_virtual: Option<bool>,
}

impl MirrorDisplay {
    /// The longest [`name`](Self::name), in bytes.
    pub const MAX_NAME: usize = 128;
    /// The highest [`number`](Self::number).
    pub const MAX_NUMBER: u32 = 99;

    /// What to call it: the number its system gives it, or its place in the
    /// list (`index`, from 0) where the PC doesn't say.
    pub fn shown_number(&self, index: usize) -> u32 {
        self.number.unwrap_or(index as u32 + 1)
    }
}

/// Never prints the snapshot, nor the monitor's name.
impl std::fmt::Debug for MirrorDisplay {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MirrorDisplay")
            .field("id", &self.id)
            .field("width", &self.width)
            .field("height", &self.height)
            .field("primary", &self.primary)
            .field("preview", &self.preview.len())
            .field("number", &self.number)
            .field("name", &self.name.is_some())
            .field("virtual", &self.is_virtual)
            .finish()
    }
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
                    && d.number.is_none_or(|n| (1..=MirrorDisplay::MAX_NUMBER).contains(&n))
                    && d.name.as_ref().is_none_or(|n| {
                        (1..=MirrorDisplay::MAX_NAME).contains(&n.len()) && !n.chars().any(char::is_control)
                    })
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
    /// Display density in dots per inch, matched to the PC's display scaling
    /// and zoom. Only to a phone offering [`mirror::RESIZE_DPI`]. Omitted by
    /// older PCs and when Flex mode is off; the phone then uses its own
    /// density scaled by `zoom`. Older phones ignore it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dpi: Option<u32>,
}

impl MirrorResize {
    pub const ZOOM: std::ops::RangeInclusive<u32> = 50..=200;
    pub const DPI: std::ops::RangeInclusive<u32> = 72..=1000;

    fn usual_zoom() -> u32 {
        100
    }

    pub fn is_valid(&self) -> bool {
        self.session != mirror::SCREEN
            && (64..=4096).contains(&self.width)
            && (64..=4096).contains(&self.height)
            && Self::ZOOM.contains(&self.zoom)
            && self.dpi.is_none_or(|d| Self::DPI.contains(&d))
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
    /// The revision of this app's sharper icon ([`is_icon_rev`]), from a
    /// phone offering [`mirror::APP_ICONS`]: it changes when the icon does,
    /// so a PC asks for one (`mirror.apps.icons`) only when it lacks it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon_rev: Option<String>,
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
            .field("icon_rev", &self.icon_rev)
            .finish_non_exhaustive()
    }
}

/// One app whose icon `mirror.apps.icons` asks for.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct AppIconKey {
    /// Package name.
    pub pkg: String,
    /// As [`PhoneApp::user_id`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_id: Option<u32>,
}

impl AppIconKey {
    /// A real package name, of the main user or a profile id there can be.
    pub fn is_valid(&self) -> bool {
        is_package_name(&self.pkg) && self.user_id.is_none_or(|u| u <= mirror::MAX_APP_USER)
    }
}

/// Body of `mirror.apps.icons`: send these apps' sharper icons.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppIconsGet {
    pub apps: Vec<AppIconKey>,
}

impl AppIconsGet {
    /// 1 to [`mirror::MAX_ICON_BATCH`] apps, each one valid.
    pub fn is_valid(&self) -> bool {
        (1..=mirror::MAX_ICON_BATCH).contains(&self.apps.len()) && self.apps.iter().all(AppIconKey::is_valid)
    }
}

/// One app's icon in `mirror.apps.icons.list`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhoneAppIcon {
    pub pkg: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_id: Option<u32>,
    /// The icon's revision ([`is_icon_rev`]), as [`PhoneApp::icon_rev`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rev: Option<String>,
    /// The icon ([`is_valid_hd_icon`]), or `None` when the phone has none to
    /// send.
    #[serde(default, skip_serializing_if = "Option::is_none", with = "serde_bytes")]
    pub png: Option<Vec<u8>>,
}

/// Never prints icon bytes (protocol v0 §11).
impl std::fmt::Debug for PhoneAppIcon {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PhoneAppIcon")
            .field("pkg", &self.pkg)
            .field("user_id", &self.user_id)
            .field("rev", &self.rev)
            .field("png", &self.png.as_ref().map(Vec::len))
            .finish()
    }
}

/// Answer to `mirror.apps.icons` (`mirror.apps.icons.list`): one entry per
/// app asked for.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppIconsList {
    #[serde(default)]
    pub icons: Vec<PhoneAppIcon>,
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

/// The number of the mirroring a stream belongs to ([`MirrorStart::run`]), in
/// each of its config packets, picture or sound, beside the format.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MirrorRun {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run: Option<u64>,
}

impl MirrorRun {
    /// The number in a config packet's data, if it has one.
    pub fn of(config: &[u8]) -> Option<u64> {
        ciborium::from_reader::<MirrorRun, _>(config).ok()?.run
    }

    /// `config`, a config packet's data, with the number `run`.
    pub fn put(config: Vec<u8>, run: u64) -> Vec<u8> {
        use ciborium::Value;
        let Ok(Value::Map(mut fields)) = ciborium::from_reader::<Value, _>(config.as_slice()) else {
            return config;
        };
        let name = Value::Text("run".into());
        fields.retain(|(field, _)| *field != name);
        fields.push((name, Value::Integer(run.into())));
        let mut out = Vec::new();
        match ciborium::into_writer(&Value::Map(fields), &mut out) {
            Ok(()) => out,
            Err(_) => config,
        }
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
        ciborium::from_reader(bytes)
            .map_err(|e| crate::ProtocolError::BadMessage(crate::error::decoding_error(&e)))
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
        ciborium::from_reader(bytes)
            .map_err(|e| crate::ProtocolError::BadMessage(crate::error::decoding_error(&e)))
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
