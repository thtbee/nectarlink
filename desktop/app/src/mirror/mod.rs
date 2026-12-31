// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! A phone's screen on this PC (docs/protocol/mirror.md): asks the phone,
//! decodes its video on a thread of its own and hands each picture to the
//! mirror window's `VideoView`. Only the newest picture is shown; when the
//! decoder falls behind or loses its place, the phone is asked for a
//! keyframe. The phone's sound, when it sends it, plays on the PC's
//! speakers.

use crate::i18n::tr;
use std::{
    collections::{HashMap, HashSet, hash_map::Entry},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering},
        mpsc::{Receiver, RecvTimeoutError, SyncSender, TrySendError, sync_channel},
    },
    time::{Duration, Instant, SystemTime},
};

use cxx_qt_lib::{QList, QString, QStringList, QUrl};
use nectarlink_core::{
    AppIconKey, DeviceId, Error, LinkState, MIRROR_SCREEN, MirrorAudioConfig, MirrorConfig, MirrorSink,
    MirrorStart, NodeEvent, PhoneAppIcon,
};

use crate::{
    bridge::{
        app::{describe, show_message},
        native::ffi,
    },
    core_host,
    platform::{
        audio_out::Player,
        h264::{Decoder, to_bgrx},
        image::{Bitmap, encode_png},
        mp4::{MirrorRecorder, VideoCodec, can_record, local_timestamp_filename, merge_sps_pps},
        toast::{self, Toast},
    },
    state::Changes,
    transfers::{ACTION_OPEN, ACTION_SHOW, TOAST_GROUP},
};

/// How sharp the screen and app windows are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Quality {
    Balanced,
    Sharper,
    Smoother,
    /// Balanced, stepped down (1, 2) while this PC can't keep up and back up
    /// once it does (#464, #523).
    Adaptive(u8),
}

impl Quality {
    pub fn parse(name: &str) -> Quality {
        match name {
            "sharper" => Quality::Sharper,
            "smoother" => Quality::Smoother,
            "adaptive" => Quality::Adaptive(0),
            _ => Quality::Balanced,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Quality::Balanced => "balanced",
            Quality::Sharper => "sharper",
            Quality::Smoother => "smoother",
            Quality::Adaptive(_) => "adaptive",
        }
    }

    /// The quality to ask `device` for now: Adaptive at the step it's on.
    fn for_device(self, device: &DeviceId) -> Quality {
        match self {
            Quality::Adaptive(_) => Quality::Adaptive(adaptive::level(device)),
            other => other,
        }
    }
}

/// The whole screen's size and bitrate. The frame rate stays, as recording relies
/// on it. Over the relay it's never more than Balanced: that may be the phone's
/// mobile data.
fn screen_options(quality: Quality, on_relay: bool) -> MirrorStart {
    match quality {
        Quality::Sharper if !on_relay => MirrorStart { max_size: 4096, bitrate: 20_000_000, ..OPTIONS },
        Quality::Smoother | Quality::Adaptive(1) => {
            MirrorStart { max_size: 1280, bitrate: 4_000_000, ..OPTIONS }
        }
        Quality::Adaptive(2..) => MirrorStart { max_size: 960, bitrate: 2_000_000, ..OPTIONS },
        _ => OPTIONS,
    }
}

/// An app window's. One with Flex mode off (`flexible` false) runs on a display
/// just like the phone's own screen, whatever the quality: some games work out
/// taps with the phone's own density, so on any other they land off (#1535).
fn app_options(quality: Quality, on_relay: bool, flexible: bool) -> MirrorStart {
    let options = screen_options(quality, on_relay);
    // Any other app display is limited to 1920 pixels by Android's app-window path.
    let max_size = if flexible { options.max_size.min(OPTIONS.max_size) } else { PHONE_SIZE };
    MirrorStart { max_size, ..options }
}

/// `max_size` that asks for an app window at the phone's own size and density.
/// Phones from before it take it as 1920.
const PHONE_SIZE: u32 = 4096;

/// The frame rate chosen in Settings (#442). Over the relay it stays at
/// most 60: more frames there only queue up behind each other.
fn with_frame_rate(options: MirrorStart, on_relay: bool) -> MirrorStart {
    let fps = crate::settings::mirror_fps();
    MirrorStart { fps: if on_relay { fps.min(OPTIONS.fps) } else { fps }, ..options }
}

fn on_relay(device: &DeviceId) -> bool {
    core_host::host().hub.read(|s| {
        s.devices.iter().any(|d| {
            d.id == *device
                && matches!(
                    d.link,
                    nectarlink_core::LinkState::Online { path: nectarlink_core::ConnectionPath::Relay, .. }
                )
        })
    })
}

/// Whether a screen that ends now was only asked for: its user said no, and the
/// phone never stopped sharing anything.
fn never_shared(window: &Window, phase: Option<&Phase>) -> bool {
    window.session == MIRROR_SCREEN && matches!(phase, Some(Phase::Asking))
}

/// Whether a window that was `showing` an app ended because Elevated did on its
/// phone, as it does with the cable a PC started it over: `app_windows` is what
/// the phone offers for them now. An app closed on the phone leaves that as it is.
fn ended_with_elevated(
    session: u32,
    showing: bool,
    app_windows: Option<nectarlink_core::FeatureState>,
) -> bool {
    session != MIRROR_SCREEN
        && showing
        && matches!(
            app_windows,
            Some(
                nectarlink_core::FeatureState::Locked { .. }
                    | nectarlink_core::FeatureState::Unsupported { .. }
            )
        )
}

/// Whether a stream that ended should be asked for again at Balanced: Sharper or
/// Smoother was asked for, the phone started, and no picture ever came, which is
/// how a phone's encoder refusing that size looks from here.
fn retry_at_balanced(unproven: bool, showing: bool) -> bool {
    unproven && showing
}

/// Whether `device` is an iPhone or iPad. Each start of its screen asks its user to
/// pick the screen again, so nothing here starts it by itself.
fn is_iphone(device: &DeviceId) -> bool {
    core_host::host().hub.read(|s| s.device(device).is_some_and(|d| d.is_iphone()))
}

/// Phones asked for a quality other than Balanced that haven't sent a picture yet.
static UNPROVEN_QUALITY: Mutex<Option<std::collections::HashSet<DeviceId>>> = Mutex::new(None);

fn set_unproven(device: DeviceId, unproven: bool) -> bool {
    let mut set = UNPROVEN_QUALITY.lock().unwrap_or_else(|e| e.into_inner());
    let set = set.get_or_insert_with(Default::default);
    if unproven { !set.insert(device) } else { set.remove(&device) }
}

/// What the PC asks for: the phone scales its screen to fit.
const OPTIONS: MirrorStart = MirrorStart {
    max_size: 1920,
    fps: 60,
    bitrate: 8_000_000,
    audio: true,
    session: MIRROR_SCREEN,
    app: None,
    stay_awake: false,
    screen_off: false,
    watch: None,
    sound_only: false,
    display: None,
    app_user: None,
    window: None,
    no_prompt: false,
    notification_key: None,
    camera: false,
    monitor: None,
    continue_open: false,
    run: None,
};
/// A short burst, rather than seconds of old frames behind the user's input.
const BACKLOG: usize = 8;
/// How often decode times are logged.
const STATS_EVERY: Duration = Duration::from_secs(10);
/// Even while it's behind, the decoder shows a picture at least this often:
/// skipping every one froze the window on its last picture (#125).
const SHOW_AT_LEAST_EVERY: Duration = Duration::from_millis(200);
/// How long an in-window status notice stays visible.
const NOTICE_DURATION: Duration = Duration::from_secs(3);
/// How long guidance shown after clicking "Notify phone" stays visible.
const CONTROL_NOTICE_DURATION: Duration = Duration::from_secs(8);

const _: () = assert!(CONTROL_NOTICE_DURATION.as_secs() > NOTICE_DURATION.as_secs());
/// How long the notice that says why the phone's screen is off, and how to
/// get it back, stays up (#1424).
const SCREEN_OFF_NOTICE_DURATION: Duration = Duration::from_secs(8);

/// The same for what to do in the other PC's sharing dialog.
const MONITOR_NOTICE_DURATION: Duration = Duration::from_secs(12);

mod apps;
mod audio;
mod back;
mod decode;
mod groups;
mod input;
mod pc;
mod record;
mod recording;
mod state;
mod typed;
mod window;

pub use apps::*;
pub use audio::*;
pub use back::is_returning;
pub use decode::*;
pub use groups::open_group;
pub use input::*;
#[cfg(all(test, windows))]
pub(crate) use pc::first_choice_for_a_monitor;
pub use pc::{close_copy_hint, monitor_screen, pc_json, pick_screen, set_monitor, toggle_pc_sound};
pub use record::*;
pub use state::*;
pub use window::*;

/// Monotonic token for auto-clearing window notices.
static NOTICE_SEQ: AtomicU64 = AtomicU64::new(1);

/// Whether `device` is set to stay awake while mirroring.
pub fn stay_awake(device: &DeviceId) -> bool {
    state(|s| s.stay_awake.contains(device))
}

/// Whether `device`'s physical screen is turned off while mirroring.
pub fn screen_off(device: &DeviceId) -> bool {
    state(|s| s.screen_off.contains(device))
}

/// Toggles keeping the phone awake while mirroring (its screen or app windows).
pub fn set_stay_awake(window: Window, on: bool) {
    let screen_off = state(|s| {
        if on {
            s.stay_awake.insert(window.device);
        } else {
            s.stay_awake.remove(&window.device);
        }
        s.screen_off.contains(&window.device)
    });
    set_notice(
        window,
        if on {
            tr!("Mirror", "Keeping phone awake while mirroring")
        } else {
            tr!("Mirror", "Phone sleep timeout restored")
        },
    );
    core_host::host().hub.changed(Changes::MIRROR);
    let Some(node) = core_host::node() else { return };
    core_host::spawn(async move {
        if let Err(e) = node.mirror_power(window.device, on, screen_off).await {
            tracing::debug!(error = %e, "mirror.power didn't reach the phone");
        }
    });
}

/// Toggles turning the phone's physical screen off while mirroring (its
/// screen or app windows), for this mirroring only: until the phone's last
/// window closes. Only Keep phone screen off in Settings is remembered
/// (#1424): a stray click once kept a phone dark for every mirroring after.
pub fn set_screen_off(window: Window, on: bool) {
    let stay_awake = state(|s| {
        if on {
            s.screen_off.insert(window.device);
        } else {
            s.screen_off.remove(&window.device);
        }
        // Chosen here: nothing left to explain.
        s.kept_off_unsaid.remove(&window.device);
        s.stay_awake.contains(&window.device)
    });
    let kept = crate::settings::keep_screen_off_phones().contains(&window.device.to_string());
    if on && !kept {
        set_notice_for(
            window,
            tr!("Mirror", "Phone screen off until you close the mirror."),
            SCREEN_OFF_NOTICE_DURATION,
        );
    } else {
        set_notice(
            window,
            if on {
                tr!("Mirror", "Phone screen turned off")
            } else {
                tr!("Mirror", "Phone screen turned back on")
            },
        );
    }
    core_host::host().hub.changed(Changes::MIRROR);
    let Some(node) = core_host::node() else { return };
    core_host::spawn(async move {
        if let Err(e) = node.mirror_power(window.device, stay_awake, on).await {
            tracing::debug!(error = %e, "mirror.power didn't reach the phone");
        }
    });
}

/// Turns the mirrored phone's screen to landscape or portrait (#473). The
/// phone does it with Elevated and puts its own rotation back afterwards.
pub fn rotate(window: Window, landscape: bool) {
    set_notice(
        window,
        if landscape {
            crate::i18n::tr!("Mirror", "Turning the phone to landscape")
        } else {
            crate::i18n::tr!("Mirror", "Turning the phone to portrait")
        },
    );
    core_host::host().hub.changed(Changes::MIRROR);
    let Some(node) = core_host::node() else { return };
    core_host::spawn(async move {
        if let Err(e) = node.mirror_rotate(window.device, landscape).await {
            tracing::debug!(error = %e, "mirror.rotate didn't reach the phone");
        }
    });
}

/// Saves whether `device`'s screen stays off from the start of each mirroring
/// or app window: Keep phone screen off in Settings > Devices. The toolbar
/// button doesn't set it (#1424).
pub fn remember_screen_off(device: DeviceId, on: bool) {
    let phones = crate::settings::with_keep_screen_off(
        crate::settings::keep_screen_off_phones(),
        &device.to_string(),
        on,
    );
    crate::settings::set_keep_screen_off_phones(phones.clone());
    let saved =
        crate::settings::Settings::update(&core_host::host().data_dir, |s| s.keep_screen_off = phones);
    if let Err(e) = saved {
        tracing::warn!(error = %e, "can't save settings");
    }
    core_host::host().hub.changed(Changes::MIRROR);
}

/// The status banner for `window`, while it's up.
pub fn last_notice(window: &Window) -> String {
    state(|s| {
        s.notices
            .get(window)
            .filter(|(_, until, _)| Instant::now() < *until)
            .map(|(text, _, _)| text.clone())
            .unwrap_or_default()
    })
}

pub(crate) fn set_notice(window: Window, text: impl Into<String>) {
    set_notice_for(window, text, NOTICE_DURATION);
}

fn set_notice_for(window: Window, text: impl Into<String>, duration: Duration) {
    let token = NOTICE_SEQ.fetch_add(1, Ordering::Relaxed);
    state(|s| {
        s.notices.insert(window, (text.into(), Instant::now() + duration, token));
    });
    core_host::host().hub.changed(Changes::MIRROR);
    core_host::spawn(async move {
        tokio::time::sleep(duration).await;
        let cleared = state(|s| {
            if s.notices.get(&window).is_some_and(|(_, _, t)| *t == token) {
                s.notices.remove(&window);
                true
            } else {
                false
            }
        });
        if cleared {
            core_host::host().hub.changed(Changes::MIRROR);
        }
    });
}

/// What `device` is set to while mirroring: `(stay_awake, screen_off)`.
fn power(s: &State, device: &DeviceId) -> (bool, bool) {
    (s.stay_awake.contains(device), s.screen_off.contains(device))
}

/// The Android release in a phone's OS version (`"17.1"` → 17).
fn android_release(os_ver: &str) -> Option<u32> {
    os_ver.split('.').next()?.trim().parse().ok()
}

/// Whether keeping the phone awake does anything for a window in `session`
/// on a phone with Android `android`: always for its screen, and for an app
/// window only before Android 14. From 14 an app window keeps running while
/// the phone sleeps (its display is in a power group of its own, the helper's
/// `VirtualDevice`). Unknown versions count as older. Turning the screen off
/// applies to every window.
fn shows_stay_awake(session: u32, android: Option<u32>) -> bool {
    session == MIRROR_SCREEN || android.is_none_or(|v| v < 14)
}

/// [`shows_stay_awake`] for `window`: whether it has a stay awake button.
pub fn can_stay_awake(window: &Window) -> bool {
    // An iPhone's app can't keep its screen on while another one is open.
    if is_iphone(&window.device) {
        return false;
    }
    let android = core_host::host()
        .hub
        .read(|s| s.device(&window.device).and_then(|d| android_release(&d.info.os_ver)));
    shows_stay_awake(window.session, android)
}

/// Whether `device`'s phone screen is currently being mirrored (or asked for) in a mirror window.
pub fn is_showing_screen(device: DeviceId) -> bool {
    matches!(phase(&Window::screen(device)), Some(Phase::Asking | Phase::Showing))
}

/// Latest decoded frame of `device`'s mirrored screen, as tightly packed BGRX,
/// for immediately seeding the webcam when tapping an open mirror window.
pub fn latest_screen_frame(device: DeviceId) -> Option<(u32, u32, Vec<u8>)> {
    latest_bitmap(&Window::screen(device)).map(|b| (b.width, b.height, b.bgra))
}

/// The phone asked to show its screen here (`mirror.view.ask`). One that's showing or
/// was asked for already comes to the front as it is.
pub fn start_from_phone(device: DeviceId) {
    if !is_showing_screen(device) {
        start(device);
    }
    state(|s| s.focus_requested = Some(Window::screen(device)));
    core_host::host().hub.changed(Changes::MIRROR);
}

/// Mirror was clicked for `device`: its window comes to the front when it shows
/// already, as asking again would end that mirroring and its recording. While
/// it only waits, the click does ask again: the phone may have let the request go.
pub fn show(device: DeviceId) {
    if state(|s| s.bring_to_front(Window::screen(device))) {
        core_host::host().hub.changed(Changes::MIRROR);
    } else {
        start(device);
    }
}

/// Asks the phone, or another PC, for its screen, also when it shows already: a
/// click on Mirror goes through [`show`].
pub fn start(device: DeviceId) {
    if crate::pc_viewers::is_pc(&device) {
        pc::start(device);
        return;
    }
    let another = state(|s| {
        let id = Some(device.to_string());
        let another = s.saved.last_screen != id;
        if another {
            s.saved.last_screen = id;
            s.saved.save();
        }
        another
    });
    if another {
        crate::app_shortcuts::sync_menu();
    }
    // The webcam was sharing this screen itself (#1351): that share ends
    // first and the window asks once it has, as a restart does, or the old
    // stream's end would end the new window. The webcam then shows the
    // window's pictures.
    if crate::webcam::release_screen(device) {
        let window = Window::screen(device);
        ffi::video_clear(&window.key());
        state(|s| {
            // As below: the restart's start then finds the window opening and keeps it.
            s.reset_screen_off(&device);
            s.windows.insert(
                window,
                Shown {
                    phase: Phase::Asking,
                    app: None,
                    pkg: None,
                    restarting: true,
                    pending_notification: None,
                },
            );
        });
        core_host::host().hub.changed(Changes::MIRROR);
        if let Some(node) = core_host::node() {
            let run = node.mirror_run(device, MIRROR_SCREEN);
            stop_then_ask(node, window, run);
        }
        return;
    }
    if keyboard_device() == Some(device) {
        set_remote_keyboard(None);
    }
    let window = Window::screen(device);
    ffi::video_clear(&window.key());
    let (stay_awake, screen_off) = state(|s| {
        // The phone's screen starts as it's set to, unless app windows already turned it off.
        s.reset_screen_off(&device);
        // Clicked: no longer by itself.
        s.returning.remove(&window);
        s.windows.insert(
            window,
            Shown {
                phase: Phase::Asking,
                app: None,
                pkg: None,
                restarting: false,
                pending_notification: None,
            },
        );
        power(s, &device)
    });
    let relayed = on_relay(&device);
    let quality = crate::settings::mirror_quality().for_device(&device);
    let options = with_frame_rate(screen_options(quality, relayed), relayed);
    set_unproven(device, options.max_size != OPTIONS.max_size);
    request(window, MirrorStart { stay_awake, screen_off, ..options });
}

/// Opens one of the phone's apps in a window of its own (or does nothing
/// when it's already open; reuses an ended window for that app).
pub fn start_app(device: DeviceId, app_key: String, label: String) {
    start_app_with_notification(device, app_key, label, None);
}

/// Whether `device` shows its desktop in a window now (`mirror.desktop`).
pub fn offers_desktop(device: DeviceId) -> bool {
    core_host::node().is_some_and(|node| node.peer_offers(device, nectarlink_core::MIRROR_DESKTOP))
}

/// Opens the phone's desktop (Samsung DeX, Android's desktop mode) in a window.
pub fn start_desktop(device: DeviceId) {
    start_app(device, nectarlink_core::MIRROR_DESKTOP_APP.to_owned(), tr!("Mirror", "Desktop"));
}

/// Opens one of the phone's apps in a window of its own from one of its
/// notifications (`notification_key`): on that notification's screen where
/// the phone can, and in the app's window if it's open already, which comes
/// to the front (#879).
pub fn start_app_from_notification(
    device: DeviceId,
    app_key: String,
    label: String,
    notification_key: String,
) {
    let key = (!notification_key.is_empty()).then_some(notification_key);
    start_app_with_notification(device, app_key, label, key);
}

fn start_app_with_notification(
    device: DeviceId,
    app_key: String,
    label: String,
    notification_key: Option<String>,
) {
    let Some((raw_pkg, app_user)) = nectarlink_core::parse_app_key(&app_key) else { return };
    let pkg = raw_pkg.to_owned();
    let key = nectarlink_core::app_key(&pkg, app_user);
    let from_notification = notification_key.is_some();
    let paired = core_host::host().hub.read(|s| s.device(&device).is_some());
    let opened = state(|s| {
        s.asked_by_hand(&device, &key);
        if let Some(open) = open_app_window(&mut s.windows, &device, &key, notification_key.clone()) {
            // From a notification: the window comes to the front too.
            if from_notification {
                s.focus_requested = Some(open.0);
            }
            return Err(open);
        }
        // A shortcut can name one that isn't paired any more: nothing is kept about that.
        if paired {
            record_recent(s, &device, &key);
        }
        let ended = s
            .windows
            .iter()
            .find(|(w, shown)| w.device == device && shown.pkg.as_deref() == Some(key.as_str()))
            .map(|(w, _)| *w);
        let window =
            ended.unwrap_or_else(|| Window { device, session: NEXT_SESSION.fetch_add(1, Ordering::Relaxed) });
        s.reset_screen_off(&device);
        let goes_on = s.saved.continues.contains(&format!("{device}/{key}"));
        s.windows.insert(
            window,
            Shown {
                phase: Phase::Asking,
                app: Some(label),
                pkg: Some(key),
                restarting: false,
                pending_notification: None,
            },
        );
        Ok((window, goes_on))
    });
    let (window, continue_open) = match opened {
        Ok(started) => started,
        Err((window, now)) => {
            if let Some(notification) = now {
                open_notification_in_window(window, notification);
            }
            if from_notification {
                core_host::host().hub.changed(Changes::MIRROR);
            }
            return;
        }
    };
    let relayed = on_relay(&device);
    let quality = crate::settings::mirror_quality().for_device(&device);
    let options = with_frame_rate(app_options(quality, relayed, flexible(&window)), relayed);
    ffi::video_clear(&window.key());
    request(
        window,
        MirrorStart {
            audio: false,
            session: window.session,
            app: Some(pkg),
            app_user,
            notification_key,
            continue_open,
            ..options
        },
    );
}

/// The window of `key` on `device` that's open or opening, for a click that
/// would open another. Clicked from a `notification` (#879), that opens in
/// it: given back to send now when the window shows, or kept until it does
/// while it's starting (the newest click wins).
fn open_app_window(
    windows: &mut HashMap<Window, Shown>,
    device: &DeviceId,
    key: &str,
    notification: Option<String>,
) -> Option<(Window, Option<String>)> {
    let (&window, shown) = windows.iter_mut().find(|(w, shown)| {
        w.device == *device
            && shown.pkg.as_deref() == Some(key)
            && matches!(shown.phase, Phase::Asking | Phase::Showing)
    })?;
    if shown.phase == Phase::Asking && notification.is_some() {
        shown.pending_notification = notification;
        return Some((window, None));
    }
    Some((window, notification))
}

/// Opens a clicked notification's screen (`key`) in its app's open window.
fn open_notification_in_window(window: Window, key: String) {
    let Some(node) = core_host::node() else { return };
    core_host::spawn(async move {
        if let Err(error) = node.mirror_open_notification(window.device, window.session, key).await {
            tracing::debug!(%error, "couldn't open a notification in the app window");
        }
    });
}

/// Each request's number per window, so an earlier request's timer can't
/// end a retry of the same window.
static ATTEMPTS: Mutex<Option<HashMap<Window, u64>>> = Mutex::new(None);

fn next_attempt(window: Window) -> u64 {
    let mut attempts = ATTEMPTS.lock().unwrap_or_else(|e| e.into_inner());
    let n = attempts.get_or_insert_with(HashMap::new).entry(window).or_default();
    *n += 1;
    *n
}

/// The number each window's mirroring was asked for with, where the phone goes by numbers: what's
/// stopped later is that one, not one asked for since.
static RUNS: Mutex<Option<HashMap<Window, u64>>> = Mutex::new(None);

/// Numbers what `window` is asked for next. Before anything is sent, so a stop from now on
/// is for this one, also when it's quicker than the request.
fn number(node: &nectarlink_core::Node, window: Window) -> Option<u64> {
    let run = node.mirror_new_run(window.device, window.session);
    let mut runs = RUNS.lock().unwrap_or_else(|e| e.into_inner());
    let runs = runs.get_or_insert_with(HashMap::new);
    match run {
        Some(run) => runs.insert(window, run),
        None => runs.remove(&window),
    };
    run
}

/// The number `window` was last asked for with, if it had one.
fn run_of(window: &Window) -> Option<u64> {
    RUNS.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|runs| runs.get(window)).copied()
}

fn is_latest_attempt(window: Window, attempt: u64) -> bool {
    ATTEMPTS.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|a| a.get(&window)) == Some(&attempt)
}

fn request(window: Window, mut options: MirrorStart) {
    // An app window's start can't carry these (`MirrorStart::is_valid`), so
    // asking with them failed every app window after one was turned on
    // (#124). The phone takes them with `mirror.power` once the window shows
    // (see `on_event`).
    if options.app.is_some() {
        options.stay_awake = false;
        options.screen_off = false;
    }
    if muted() {
        options.audio = false;
    }
    let attempt = next_attempt(window);
    let sound_stop = if window.session == MIRROR_SCREEN {
        crate::phone_sound::stop_before_screen(window.device)
    } else {
        None
    };
    core_host::host().hub.changed(Changes::MIRROR);
    let Some(node) = core_host::node() else {
        // Not started yet, or it couldn't: Try again instead of waiting for good.
        set_phase(window, Phase::Ended(Some(tr!("Mirror", "The phone isn't connected."))));
        return;
    };
    let app = options.app.is_some();
    let desktop = options.shows_desktop();
    let run = number(&node, window);
    options.run = run;
    core_host::spawn(async move {
        // The phone's sound session ends before its screen is asked for (#893).
        if let Some(stop) = sound_stop {
            stop.await;
        }
        if let Err(e) = node.mirror_start(window.device, options).await {
            let iphone = is_iphone(&window.device);
            let reason = match e {
                Error::Offline if iphone => iphone_asleep_reason(&phone_name(window.device)),
                Error::Unsupported if iphone && !crate::bridge::app::on_bluetooth(window.device) => tr!(
                    "Mirror",
                    "%1 can't share its screen yet. That needs iOS 27 or later and an up-to-date NectarLink.",
                    phone_name(window.device)
                ),
                Error::Denied => tr!("Mirror", "Mirroring is turned off for this phone."),
                Error::PhoneAway => tr!(
                    "Mirror",
                    "%1 is away from this PC. Bring it closer to mirror its screen.",
                    phone_name(window.device)
                ),
                Error::Unsupported if crate::bridge::app::on_bluetooth(window.device) => {
                    crate::bridge::app::needs_network()
                }
                Error::Unsupported if app => tr!(
                    "Mirror",
                    "Set up Wireless debugging in NectarLink on the phone to open its apps here."
                ),
                Error::Unsupported => {
                    tr!("Mirror", "Update NectarLink on the phone to see its screen.")
                }
                Error::Offline => tr!("Mirror", "The phone isn't connected."),
                Error::NotPaired => describe(&Error::NotPaired),
                e if !app => screen_problem(&e, &phone_name(window.device)),
                // It has as many app windows open as it can run, or its helper couldn't open the app.
                e if crate::phone_sound::could_not_ask(&e) => didnt_open(desktop),
                e => describe(&e),
            };
            set_phase(window, Phase::Ended(Some(reason)));
            state(|s| s.window_ended(&window.device));
            return;
        }
        // An app window has no prompt to wait for on the phone: its first frame comes within
        // seconds, or the phone couldn't start it (its stream then ends with no picture).
        if app {
            tokio::time::sleep(APP_START_TIMEOUT).await;
            let stuck = is_latest_attempt(window, attempt)
                && state(|s| s.windows.get(&window).is_some_and(|w| w.phase == Phase::Asking));
            if stuck {
                tracing::warn!(session = window.session, "an app window never started on the phone");
                node.mirror_stop_run(window.device, window.session, run).await;
                set_phase(window, Phase::Ended(Some(didnt_open(desktop))));
                state(|s| s.window_ended(&window.device));
            }
            return;
        }
        // Its user is asked, and the phone takes the request away after two
        // minutes: nobody can say yes any more, so the window offers to try again.
        tokio::time::sleep(ANSWER_TIMEOUT).await;
        let unanswered = is_latest_attempt(window, attempt)
            && state(|s| s.windows.get(&window).is_some_and(waits_for_a_yes));
        if unanswered {
            let why = tr!(
                "Mirror",
                "No answer from %1. Click Try again, then tap Allow in the notification on the phone.",
                phone_name(window.device)
            );
            set_phase(window, Phase::Ended(Some(why)));
            state(|s| s.window_ended(&window.device));
            crate::webcam::on_mirror_stream_ended(window.device);
        }
    });
}

/// Why the phone called `name` didn't start sharing its screen, in a window or as
/// webcam. One whose notifications are off can't ask unless NectarLink is open there.
pub(crate) fn screen_problem(e: &Error, name: &str) -> String {
    if !crate::phone_sound::could_not_ask(e) {
        return describe(e);
    }
    tracing::warn!(error = %e, "the phone couldn't ask to share its screen");
    couldnt_ask(name)
}

/// Why a phone ended its desktop's window, by the code it gave: which part
/// didn't work, and that the phone is as it was.
fn desktop_ended(code: &str) -> String {
    match code {
        nectarlink_core::MIRROR_DESKTOP_NO_WINDOWS => tr!(
            "Mirror",
            "This phone doesn't open apps as windows on a desktop here. Nothing on the phone was changed."
        ),
        nectarlink_core::MIRROR_DESKTOP_NO_HOME => {
            tr!("Mirror", "The phone showed no desktop in this window. Nothing on the phone was changed.")
        }
        nectarlink_core::MIRROR_DESKTOP_NO_DISPLAY => {
            tr!("Mirror", "The phone didn't allow a desktop in a window. Nothing on the phone was changed.")
        }
        nectarlink_core::MIRROR_DESKTOP_LOCKED => {
            tr!("Mirror", "The phone is locked. Unlock it, then open its desktop again.")
        }
        nectarlink_core::MIRROR_DESKTOP_CLOSED => desktop_closed(),
        _ => didnt_open(true),
    }
}

/// The phone's desktop is gone, and doesn't come back as it was.
fn desktop_closed() -> String {
    tr!("Mirror", "The phone's desktop was closed, and the apps on it with it.")
}

/// Why a window that lost its connection to the phone called `name` stays without a
/// picture; with a `desktop` in it, what became of that too.
fn connection_gone(desktop: bool, name: &str) -> String {
    let lost = tr!("Mirror", "The connection to %1 was lost.", name);
    if desktop { format!("{lost} {}", desktop_closed()) } else { lost }
}

/// The phone didn't open the app a window was for, or its `desktop`.
fn didnt_open(desktop: bool) -> String {
    if desktop {
        return tr!(
            "Mirror",
            "The desktop didn't open on the phone. Try again, or check Wireless debugging in NectarLink there."
        );
    }
    tr!(
        "Mirror",
        "The app didn't open on the phone. Try again, or check Wireless debugging in NectarLink there."
    )
}

/// The phone called `name` has no way to ask its user now.
fn couldnt_ask(name: &str) -> String {
    tr!(
        "Mirror",
        "%1 couldn't ask to share its screen. Allow NectarLink's notifications on the phone, or open NectarLink there, then try again.",
        name
    )
}

/// Whether a screen's window still waits for the phone's user: not one that only
/// starts over, which asks anew.
fn waits_for_a_yes(shown: &Shown) -> bool {
    shown.phase == Phase::Asking && !shown.restarting
}

#[cfg(test)]
mod screen_off_tests;

#[cfg(test)]
mod quality_tests;

/// How long the phone's user has to share the screen: a little longer than the
/// phone shows the request.
const ANSWER_TIMEOUT: Duration = Duration::from_secs(130);

/// How long an app window may take to show its first frame.
const APP_START_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(15);

/// Stops a mirroring (its window closed).
pub fn stop(window: Window) {
    if window.session == MIRROR_SCREEN {
        crate::hdc::window_closed(window.device);
        pc::closed(&window.device);
    }
    set_in_front(window, false);
    stop_recording(window);
    clear_window_buffers(&window);
    state(|s| {
        s.windows.remove(&window);
        s.returning.remove(&window);
        s.lost.remove(&window);
        s.notices.remove(&window);
        s.window_ended(&window.device);
    });
    ffi::video_clear(&window.key());
    core_host::host().hub.changed(Changes::MIRROR);
    let Some(node) = core_host::node() else { return };
    let run = run_of(&window);
    core_host::spawn(async move {
        node.mirror_stop_run(window.device, window.session, run).await;
        // After the stop, so a screen window's sound is gone before the app
        // windows ask for it again.
        follow_app_windows(window.device);
    });
}

/// A phone's reason for ending a window, as one plain line: `am start`'s own
/// words, which can run over several lines and must never read as markup.
fn end_reason(reason: &str) -> String {
    let line: String = reason
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .filter(|c| !c.is_control() && *c != '<' && *c != '>')
        .collect();
    match line.char_indices().nth(END_REASON_CHARS) {
        Some((cut, _)) => format!("{}…", line[..cut].trim_end()),
        None => line,
    }
}

/// Why an iPhone's screen isn't here (any more), and what brings it back.
fn iphone_asleep_reason(name: &str) -> String {
    tr!("Mirror", "NectarLink isn't open on %1. Open it there and share the screen again.", name)
}

/// A phone's name as the app shows it.
fn phone_name(device: DeviceId) -> String {
    // Not there in tests.
    let host = core_host::try_host();
    host.and_then(|host| host.hub.read(|s| s.name_of(&device))).unwrap_or_else(|| device.short())
}

/// The longest reason shown, in characters.
const END_REASON_CHARS: usize = 160;

/// Whether this PC can turn `device`'s screen off while mirroring it: the
/// toolbar's button shows then.
fn can_screen_off(device: &DeviceId) -> bool {
    core_host::host().hub.read(|s| {
        s.matrices.get(device).and_then(|m| m.state("mirroring.app_windows"))
            == Some(nectarlink_core::FeatureState::Available)
    })
}

/// Whether `device` lights its screen, turned off for mirroring, when it's
/// picked up (#1424). Phones from before it don't.
fn phone_lights_when_picked_up(device: &DeviceId) -> bool {
    core_host::node().is_some_and(|node| node.peer_offers(*device, nectarlink_core::MIRROR_SCREEN_PICKUP))
}

/// What a window says when the phone's screen starts off because Keep phone
/// screen off is on for it: why, and how to get the phone back, which a
/// phone that lights when it's `picked_up` makes easy.
fn kept_off_notice(picked_up: bool) -> String {
    if picked_up {
        tr!("Mirror", "Phone screen off. Touch the phone to light it.")
    } else {
        tr!("Mirror", "Phone screen off. The toolbar turns it back on.")
    }
}

/// What a window says when the phone lit its own screen (#1424), by the
/// notice's `code`; None for other notices.
fn screen_lit_notice(code: &str) -> Option<String> {
    Some(match code {
        nectarlink_core::MIRROR_NOTICE_SCREEN_LIT_HERE => tr!("Mirror", "Phone screen on: it was picked up."),
        nectarlink_core::MIRROR_NOTICE_SCREEN_LIT_ALERT => {
            tr!("Mirror", "Phone screen on for a call or an alarm.")
        }
        _ => return None,
    })
}

/// What a window says when the connection took its mirroring along, by the notice's
/// `code`; None for other notices.
fn lost_reason(code: &str, name: &str) -> Option<String> {
    match code {
        nectarlink_core::MIRROR_CONNECTION_LOST => {
            Some(tr!("Mirror", "The connection to %1 was lost.", name))
        }
        nectarlink_core::MIRROR_PHONE_ASLEEP => Some(iphone_asleep_reason(name)),
        _ => None,
    }
}

/// Why an app window doesn't open when nobody on the phone said yes or no to
/// it, by the notice's `code`; None for other notices.
fn unasked_reason(code: &str, device: DeviceId) -> Option<String> {
    Some(match code {
        nectarlink_core::MIRROR_NOTICE_ASKS_FIRST => tr!(
            "Mirror",
            "The phone asks first. Tap Allow in its notification there, then open the app again."
        ),
        nectarlink_core::MIRROR_NOTICE_CANT_ASK => couldnt_ask(&phone_name(device)),
        _ => return None,
    })
}

pub fn on_event(event: &NodeEvent) {
    if pc::on_event(event) {
        return;
    }
    keyboard_again(event);
    // What a phone takes can change with nothing else about it, such as this PC's
    // mouse as a mouse (#1856): its windows go by it.
    if let NodeEvent::Capabilities(matrix) = event
        && state(|s| s.windows.keys().any(|w| w.device == matrix.device))
    {
        core_host::host().hub.changed(Changes::MIRROR);
    }
    match event {
        NodeEvent::MirrorNotice { device, session, code } => {
            // The phone moved away (#862); its stop, with no reason, follows.
            if code == nectarlink_core::proximity::NOTICE_PHONE_AWAY {
                let window = Window { device: *device, session: *session };
                let reason = tr!("Mirror", "Mirroring stopped because %1 moved away.", phone_name(*device));
                state(|s| s.end_reasons.insert(window, reason));
            } else if let Some(reason) = lost_reason(code, &phone_name(*device)) {
                let window = Window { device: *device, session: *session };
                // What the phone said before that stands.
                state(|s| {
                    if let Entry::Vacant(none) = s.end_reasons.entry(window) {
                        none.insert(reason);
                        s.lost.insert(window);
                    }
                });
            } else if code == nectarlink_core::MIRROR_NOTICE_INPUT_BLOCKED {
                let window = Window { device: *device, session: *session };
                set_notice_for(
                    window,
                    tr!(
                        "Mirror",
                        "The phone ignores taps from this PC. In its Developer options, turn on USB debugging (Security settings)."
                    ),
                    Duration::from_secs(12),
                );
            } else if code == nectarlink_core::MIRROR_NOTICE_SEND_NEEDS_ASSIST {
                // "Enter sends messages" is on here, and the phone can only press Enter.
                set_notice_for(
                    Window { device: *device, session: *session },
                    tr!(
                        "Mirror",
                        "Enter can't press Send while Assist is off. On your phone, open NectarLink › Settings › Power and permissions and tap Allow under Assist."
                    ),
                    Duration::from_secs(12),
                );
            } else if code == nectarlink_core::MIRROR_NOTICE_ENTER_BY_SEND {
                state(|s| s.enter_by_send = Some(Window { device: *device, session: *session }));
                core_host::host().hub.changed(Changes::MIRROR);
            } else if code == nectarlink_core::MIRROR_NOTICE_ASKS_FIRST && *session == MIRROR_SCREEN {
                // Typing without mirroring it: the phone doesn't take it from this PC yet.
                let was_typing = state(|s| s.keyboard_device.take_if(|typing| *typing == *device).is_some());
                if was_typing {
                    core_host::host().hub.changed(Changes::MIRROR);
                    crate::bridge::app::show_message(describe(&Error::AsksFirst));
                }
            } else if code == nectarlink_core::MIRROR_NOTICE_DECLINED {
                let window = Window { device: *device, session: *session };
                if is_returning(&window) {
                    // Nobody was asked: the phone can't go on by itself.
                    back::give_up(window);
                } else if state(|s| s.windows.get(&window).is_some_and(waits_for_a_yes)) {
                    set_phase(window, Phase::Ended(Some(describe(&Error::Declined))));
                    state(|s| s.window_ended(device));
                    crate::webcam::on_mirror_stream_ended(*device);
                }
            } else if let Some(reason) = unasked_reason(code, *device) {
                // Its stop, with the phone's own words, follows.
                let window = Window { device: *device, session: *session };
                state(|s| s.end_reasons.insert(window, reason));
            } else if let Some(text) = screen_lit_notice(code) {
                // The phone lit its own screen (#1424): on for the rest of this
                // mirroring, in every window of it. Keep phone screen off stays
                // as it's set; the next mirroring starts from it again.
                let (was_off, open, stay_awake) = state(|s| {
                    let open: Vec<Window> = s
                        .windows
                        .iter()
                        .filter(|(w, shown)| {
                            w.device == *device && matches!(shown.phase, Phase::Asking | Phase::Showing)
                        })
                        .map(|(w, _)| *w)
                        .collect();
                    (s.lit_on_phone(device), open, s.stay_awake.contains(device))
                });
                if was_off {
                    for window in open {
                        set_notice_for(window, text.clone(), SCREEN_OFF_NOTICE_DURATION);
                    }
                    // A new app window's `mirror.power` asking for it off may
                    // have crossed this notice on the way, and turned the
                    // screen off again after the phone lit it: the phone hears
                    // what this PC holds now after it, and lights it again.
                    // Already on, it changes nothing there.
                    if let Some(node) = core_host::node() {
                        let device = *device;
                        core_host::spawn(async move {
                            if let Err(e) = node.mirror_power(device, stay_awake, false).await {
                                tracing::debug!(error = %e, "mirror.power didn't reach the phone");
                            }
                        });
                    }
                }
                core_host::host().hub.changed(Changes::MIRROR);
            }
        }
        NodeEvent::MirrorEnded { device, session, reason } => {
            let window = Window { device: *device, session: *session };
            let reason = if is_desktop(&window) {
                tracing::info!(reason = end_reason(reason), "the phone's desktop ended");
                desktop_ended(reason)
            } else {
                tr!("Mirror", "The phone couldn't start the app: %1", end_reason(reason))
            };
            // What a notice said just before that stands.
            state(|s| {
                s.end_reasons.entry(window).or_insert(reason);
            });
        }
        NodeEvent::Mirroring { device, session, on: true } => {
            let window = Window { device: *device, session: *session };
            state(|s| {
                s.end_reasons.remove(&window);
                s.lost.remove(&window);
            });
            set_phase(window, Phase::Showing);
            // Why the phone's screen is dark, and how to get it back: once a
            // mirroring, when it started off from Settings (#1424).
            // A share with no window here (the phone's sound alone, the webcam's) says nothing.
            if state(|s| s.windows.contains_key(&window) && s.take_kept_off_notice(device))
                && can_screen_off(device)
            {
                let text = kept_off_notice(phone_lights_when_picked_up(device));
                set_notice_for(window, text, SCREEN_OFF_NOTICE_DURATION);
            }
            if *session != MIRROR_SCREEN {
                follow_app_windows(*device);
                // The phone-wide settings. Stay awake only where it does
                // something: an older phone would keep its screen lit for it,
                // which app windows from Android 14 don't need, unless the
                // phone's screen is mirrored too. Screen off always.
                let screen = Window { device: *device, session: MIRROR_SCREEN };
                let (stay_awake, screen_off, mirroring_screen) = state(|s| {
                    let (stay_awake, screen_off) = power(s, device);
                    (stay_awake, screen_off, s.windows.contains_key(&screen))
                });
                let stay_awake = stay_awake && (mirroring_screen || can_stay_awake(&window));
                if (stay_awake || screen_off)
                    && let Some(node) = core_host::node()
                {
                    let device = *device;
                    core_host::spawn(async move {
                        if let Err(e) = node.mirror_power(device, stay_awake, screen_off).await {
                            tracing::debug!(error = %e, "mirror.power didn't reach the phone");
                        }
                    });
                }
            }
        }
        // Closed here: nothing to say. Stopped on the phone: say so.
        NodeEvent::Mirroring { device, session, on: false } => {
            let window = Window { device: *device, session: *session };
            if !is_restarting(&window) {
                stop_recording(window);
            }
            clear_window_buffers(&window);
            if *session == MIRROR_SCREEN {
                let cleared_kb = state(|s| {
                    if s.keyboard_device == Some(*device) {
                        s.keyboard_device = None;
                        true
                    } else {
                        false
                    }
                });
                if cleared_kb {
                    core_host::host().hub.changed(Changes::MIRROR);
                }
            }
            let lost = state(|s| s.lost.remove(&window));
            // With numbers it starts over once the phone says that the old one is closed.
            if is_restarting(&window) && numbers(device) {
                return;
            }
            if finish_restart(window) {
                return;
            }
            // The phone's no to a window that came back by itself.
            if is_returning(&window) {
                state(|s| s.end_reasons.remove(&window));
                back::give_up(window);
                return;
            }
            let showing = matches!(phase(&window), Some(Phase::Showing));
            let unproven = *session == MIRROR_SCREEN && set_unproven(*device, false);
            // Nobody stopped it: it goes on in this window once the phone is back (#1877).
            if lost && showing && back::waits(window) {
                state(|s| s.end_reasons.remove(&window));
                return;
            }
            if lost && showing && is_desktop(&window) {
                let reason = connection_gone(true, &phone_name(*device));
                state(|s| s.end_reasons.insert(window, reason));
            }
            if retry_at_balanced(unproven, showing) {
                tracing::warn!("the phone couldn't mirror at this quality; asking for Balanced");
                let (stay_awake, screen_off) = state(|s| power(s, device));
                set_phase(window, Phase::Asking);
                set_notice(
                    window,
                    tr!("Mirror", "This phone can't mirror at that quality, so it's using Balanced"),
                );
                let relayed = on_relay(device);
                request(window, MirrorStart { stay_awake, screen_off, ..with_frame_rate(OPTIONS, relayed) });
                return;
            }
            let refused = never_shared(&window, phase(&window).as_ref());
            let reason = state(|s| s.end_reasons.remove(&window))
                .or_else(|| refused.then(|| describe(&Error::Declined)))
                .or_else(|| {
                    let app_windows = core_host::host()
                        .hub
                        .read(|s| s.matrices.get(device).and_then(|m| m.state("mirroring.app_windows")));
                    ended_with_elevated(*session, showing, app_windows).then(|| {
                        tr!(
                            "Mirror",
                            "Set up Wireless debugging in NectarLink on the phone to open its apps here."
                        )
                    })
                });
            if state(|s| s.ends(&window, reason.is_some())) {
                set_phase(window, Phase::Ended(reason));
            }
            state(|s| s.window_ended(device));
            // The phone's sound plays here alone with session 0 too: its own
            // ending must not ask for it again.
            if *session != MIRROR_SCREEN {
                follow_app_windows(*device);
            }
        }
        // A phone that went away takes its app list with it.
        NodeEvent::LinkChanged { device, link: nectarlink_core::LinkState::Offline { .. } } => {
            let cleared_kb = state(|s| {
                s.apps.remove(device);
                s.all_apps.remove(device);
                // Kept icons still show; nothing is asked for until its next list.
                if let Some(icons) = s.app_icons.get_mut(device) {
                    icons.reset_offline();
                }
                // Its windows may come back by themselves, with the screen as it was. Those
                // that don't take it with them as they end.
                s.window_ended(device);
                if s.keyboard_device == Some(*device) {
                    s.keyboard_device = None;
                    true
                } else {
                    false
                }
            });
            if cleared_kb {
                core_host::host().hub.changed(Changes::MIRROR);
            }
        }
        NodeEvent::DeviceRemoved(id) => {
            crate::hdc::forget(*id);
            crate::device_gone::forget(*id);
            let cleared_kb = state(|s| {
                s.apps.remove(id);
                s.all_apps.remove(id);
                // Its files go with the rest (`device_gone`, `forget_apps`).
                s.forget_hd_icons(id);
                s.end_screen_off(id);
                if s.keyboard_device == Some(*id) {
                    s.keyboard_device = None;
                    true
                } else {
                    false
                }
            });
            if cleared_kb {
                core_host::host().hub.changed(Changes::MIRROR);
            }
        }
        _ => {}
    }
}

/// The size of `window`'s picture as the phone last sent it, in pixels.
pub(crate) fn stream_size(window: &Window) -> Option<(u32, u32)> {
    LAST_CONFIG.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|m| m.get(window).copied())
}

/// Adaptive quality (#464, #523): the phone is asked for a smaller picture
/// while this PC drops most of what arrives, and the full one again once it
/// has kept up for a while. Each change restarts the stream (a second or two),
/// so it moves slowly.
mod adaptive;

#[cfg(test)]
mod tests;
