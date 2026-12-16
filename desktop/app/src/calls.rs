// SPDX-License-Identifier: GPL-3.0-or-later
//! Calls on a phone (docs/protocol/calls.md): a ringing Windows
//! notification to answer, decline or silence the call (its audio stays on
//! the phone), the call in progress (for Home's call card and a quiet
//! notification to mute or end it), and a notification for calls nobody
//! answered.

use crate::i18n::tr;
use crate::local_contacts;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicU8, Ordering},
    },
    time::{Duration, Instant},
};

use nectarlink_core::{
    CallCommand, CallLogEntry, CallSims, CallState, Contact, DeviceId, Error, FeatureState, LinkState,
    NodeEvent, ringer_modes,
};
use serde_json::{Value, json};

use crate::{
    bridge::app::{describe, show_message},
    core_host,
    messages::{Status, digits},
    platform::{
        bt_hfp,
        toast::{self, CALL_ANSWER, CALL_DECLINE, CALL_END, Toast},
    },
    settings::CallMedia,
    state::Changes,
};

/// What PC media does during phone calls (#1090): a [`CallMedia`], by its
/// place in `CallMedia::ALL`.
static CALL_MEDIA: AtomicU8 = AtomicU8::new(CallMedia::Pause as u8);
/// PC media is left alone while a call rings that the phone keeps quiet.
static CALL_MEDIA_SKIP_QUIET: AtomicBool = AtomicBool::new(true);

/// The settings changed: they count from the next call. One going on keeps
/// what was done for it, and gets it undone when it ends.
pub fn set_call_media(media: &str, skip_quiet: bool) {
    CALL_MEDIA.store(CallMedia::parse(media) as u8, Ordering::Relaxed);
    CALL_MEDIA_SKIP_QUIET.store(skip_quiet, Ordering::Relaxed);
}

fn call_media() -> CallMedia {
    CallMedia::ALL.get(usize::from(CALL_MEDIA.load(Ordering::Relaxed))).copied().unwrap_or(CallMedia::Pause)
}

/// Phones that currently have a ringing or active call, for media
/// auto-pause/resume, and whether PC media was seen to for that call.
static ONGOING_CALLS: Mutex<Option<HashMap<DeviceId, bool>>> = Mutex::new(None);

fn ongoing_calls<T>(f: impl FnOnce(&mut HashMap<DeviceId, bool>) -> T) -> T {
    f(ONGOING_CALLS.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default())
}

fn note_call_ongoing(device: DeviceId, call: &CallState) {
    let media = crate::media_interruptions::effective(call_media(), !cfg!(target_os = "macos"));
    let skip_quiet = CALL_MEDIA_SKIP_QUIET.load(Ordering::Relaxed);
    let quiet_ringing = media != CallMedia::Nothing
        && skip_quiet
        && call.state == "ringing"
        && call.incoming
        && phone_keeps_quiet(device, call);
    ongoing_calls(|c| {
        let handled = c.entry(device).or_insert(false);
        let (now, handled_after) = media_for_call(*handled, media, skip_quiet, quiet_ringing);
        *handled = handled_after;
        crate::media_interruptions::call_ongoing(now);
    });
}

/// What a call's update does to this PC's media (#1090): what to do now, if
/// anything, and whether the call counts as seen to from then on. A call is
/// seen to once: a later update (answered, muted) mustn't pause music the
/// user started again during the call. A call the phone keeps quiet
/// (`quiet_ringing`) leaves the media alone while it rings, unless asked
/// otherwise, and is seen to once it's answered.
fn media_for_call(
    handled: bool,
    media: CallMedia,
    skip_quiet: bool,
    quiet_ringing: bool,
) -> (Option<CallMedia>, bool) {
    if handled || media == CallMedia::Nothing {
        return (None, true);
    }
    if skip_quiet && quiet_ringing {
        return (None, false);
    }
    (Some(media), true)
}

/// Whether the phone keeps this ringing call quiet: its Do Not Disturb holds
/// it back (the phone says so per call; one that doesn't is taken as quiet
/// while it's on Do Not Disturb, #1058), or its ringer is on vibrate or
/// silent, when this PC knows it.
fn phone_keeps_quiet(device: DeviceId, call: &CallState) -> bool {
    let (dnd, ringer) =
        core_host::host().hub.read(|s| s.toggles.get(&device).map(|t| (t.dnd, t.ringer.clone())).unzip());
    rings_quietly(call.quiet, dnd.unwrap_or(false), ringer.as_deref())
}

fn rings_quietly(quiet: Option<bool>, phone_dnd: bool, ringer: Option<&str>) -> bool {
    quiet_for_dnd(true, phone_dnd, quiet)
        || matches!(ringer, Some(ringer_modes::VIBRATE | ringer_modes::SILENT))
}

/// The call's sound moved to this PC (Windows and macOS), or its Bluetooth
/// audio did (Linux): the call has to be heard, so a volume lowered for it
/// comes back, and the media pauses instead of playing over the call.
pub fn call_sound_here() {
    crate::media_interruptions::call_sound_here();
}

fn note_call_ended(device: DeviceId) {
    let all_done = ongoing_calls(|c| {
        let all_done = c.remove(&device).is_some() && c.is_empty();
        if all_done {
            crate::media_interruptions::calls_ended();
        }
        all_done
    });
    if all_done {
        let _ = std::thread::Builder::new().name("hfp-disconnect".into()).spawn(|| {
            bt_hfp::disconnect_audio();
            refresh_hfp_cache(None);
            page_changed();
        });
    }
}

/// Call log entries read at a time, and contacts per page.
const LOG_PAGE: u32 = 50;
const CONTACTS_PAGE: u32 = 200;
/// Up to 5,000 contacts: plenty of people have more than a few hundred.
const MAX_CONTACT_PAGES: u32 = 25;

/// The toast "device" for calls; their key is `<device ID> <call ID>`.
pub const TOAST_GROUP: &str = "calls";
const ACTION_SILENCE: &str = "silence";
const ACTION_MUTE: &str = "mute";
const ACTION_UNMUTE: &str = "unmute";
const ACTION_SPEAKER: &str = "speaker";
const ACTION_EARPIECE: &str = "earpiece";
/// The in-call notification's key prefix (`active <device> <call>`).
const ACTIVE: &str = "active ";

/// The ringing call shown per phone, to show it again (silenced) or take it
/// away when it stops ringing.
static RINGING: Mutex<Option<HashMap<DeviceId, CallState>>> = Mutex::new(None);

fn ringing<T>(f: impl FnOnce(&mut HashMap<DeviceId, CallState>) -> T) -> T {
    f(RINGING.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default())
}

/// The call in progress per phone (answered, or held).
static IN_PROGRESS: Mutex<Option<HashMap<DeviceId, CallState>>> = Mutex::new(None);

fn in_progress<T>(f: impl FnOnce(&mut HashMap<DeviceId, CallState>) -> T) -> T {
    f(IN_PROGRESS.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default())
}

/// The call per phone whose in-call notification was shown.
static NOTIFIED: Mutex<Option<HashMap<DeviceId, String>>> = Mutex::new(None);

fn notified<T>(f: impl FnOnce(&mut HashMap<DeviceId, String>) -> T) -> T {
    f(NOTIFIED.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default())
}

/// A phone's call in progress, if any.
pub fn active(device: DeviceId) -> Option<CallState> {
    in_progress(|c| c.get(&device).cloned())
}

/// Every ringing or active call, as `(device, call, is_ringing)`.
pub fn all() -> Vec<(DeviceId, CallState, bool)> {
    let mut out: Vec<_> = ringing(|r| r.iter().map(|(d, c)| (*d, c.clone(), true)).collect());
    out.extend(in_progress(|c| c.iter().map(|(d, call)| (*d, call.clone(), false)).collect::<Vec<_>>()));
    out
}

/// Returns `(device, call, is_ringing)` for `preferred` if it has a ringing or active call,
/// or falls back to any paired device with a ringing or active call.
pub fn active_or_ringing(preferred: Option<DeviceId>) -> Option<(DeviceId, CallState, bool)> {
    if let Some((dev, call)) = ringing(|r| {
        preferred
            .and_then(|d| r.get(&d).cloned().map(|c| (d, c)))
            .or_else(|| r.iter().next().map(|(d, c)| (*d, c.clone())))
    }) {
        return Some((dev, call, true));
    }
    in_progress(|c| {
        preferred
            .and_then(|d| c.get(&d).cloned().map(|call| (d, call, false)))
            .or_else(|| c.iter().next().map(|(d, call)| (*d, call.clone(), false)))
    })
}

/// Whether the PC can answer and end this call: always for a call in an
/// app (#434), which the phone reports only when it can press the app's
/// buttons; for a phone call, when the phone lets the PC control its calls.
pub fn can_control_call(device: DeviceId, call: &CallState) -> bool {
    call.app.is_some() || can_control(device)
}

/// Whether the PC can answer and end a phone's calls.
pub fn can_control(device: DeviceId) -> bool {
    core_host::host().hub.read(|s| {
        s.matrices.get(&device).and_then(|m| m.state("calls.control")) == Some(FeatureState::Available)
    })
}

/// Whether the PC can ask a phone to dial a number.
pub fn can_dial(device: DeviceId) -> bool {
    core_host::host().hub.read(|s| {
        s.matrices.get(&device).and_then(|m| m.state("calls.dial")) == Some(FeatureState::Available)
    })
}

/// Packages whose notifications are about a phone call: the phone's dialer,
/// its in-call screen and the telephony services (missed, ringing and ongoing
/// calls).
const DIALER_APPS: &[&str] = &["com.android.server.telecom", "com.android.phone"];

/// Whether `app` (a package) is the phone's dialer or its in-call screen,
/// whichever vendor's.
pub fn is_dialer_app(app: &str) -> bool {
    DIALER_APPS.contains(&app) || app.contains("dialer") || app.contains("incallui")
}

/// Whether `device`'s call log can be shown here.
pub fn log_available(device: DeviceId) -> bool {
    core_host::host()
        .hub
        .read(|s| s.matrices.get(&device).and_then(|m| m.state("calls.log")) == Some(FeatureState::Available))
}

/// Opens the Calls page on `device` for a call's notification (a call that
/// is ringing, in progress or missed is at the top of its log). False when
/// the phone's call log can't be shown here.
pub fn open_from_notification(device: DeviceId) -> bool {
    if !log_available(device) {
        return false;
    }
    open_device(device);
    crate::bridge::app::show_calls(device);
    true
}

fn key(device: DeviceId, call: &str) -> String {
    format!("{device} {call}")
}

pub fn on_event(event: &NodeEvent) {
    let page_device = page_state(|s| s.device);
    match event {
        NodeEvent::Call { device, call } => {
            if call.state != "ended" {
                // A real call comes first: a sound test going on ends.
                crate::call_audio_test::stop();
            }
            changed(*device, call);
            if Some(*device) == page_device && call.state == "ended" {
                core_host::spawn(async move {
                    tokio::time::sleep(std::time::Duration::from_millis(600)).await;
                    load_call_log(None);
                });
            }
        }
        NodeEvent::CallLogChanged { device } if Some(*device) == page_device => {
            load_call_log(None);
        }
        NodeEvent::ContactsChanged { device } if Some(*device) == page_device => {
            load_contacts();
            // The call log's names come from the phone's contacts too.
            load_call_log(None);
        }
        NodeEvent::LinkChanged { device, link: LinkState::Online { .. } } if Some(*device) == page_device => {
            if page_state(|s| !matches!(s.log_status, Status::Ready | Status::Loading)) {
                load_call_log(None);
            }
            if page_state(|s| !matches!(s.contacts_status, Status::Ready | Status::Loading)) {
                load_contacts();
            }
        }
        // A phone that's gone can't be answered (or hung up) from here.
        NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } } => {
            stop_ringing(*device);
            finish(*device);
            note_call_ended(*device);
            if Some(*device) == page_device {
                page_state(|s| {
                    if s.log.is_empty() {
                        s.log_status = Status::Offline;
                    } else if s.log_status == Status::Loading {
                        s.log_status = Status::Ready;
                    }
                    if s.contacts.is_empty() {
                        s.contacts_status = Status::Offline;
                    } else if s.contacts_status == Status::Loading {
                        s.contacts_status = Status::Ready;
                    }
                });
                core_host::host().hub.changed(Changes::CALLS);
            }
        }
        NodeEvent::DeviceRemoved(device) => {
            stop_ringing(*device);
            finish(*device);
            note_call_ended(*device);
            forget_page_data(*device);
        }
        // A call can arrive before what the phone can do with it: once the
        // PC may end it, its notification shows.
        NodeEvent::Capabilities(matrix) => {
            if matrix.state("calls.control") == Some(FeatureState::Available)
                && let Some(call) = active(matrix.device)
                && notified(|n| n.get(&matrix.device) != Some(&call.id))
            {
                show_in_progress(matrix.device, &call);
            }
            if Some(matrix.device) == page_device {
                if matrix.state("calls.log") == Some(FeatureState::Available)
                    && page_state(|s| !matches!(s.log_status, Status::Ready | Status::Loading))
                {
                    load_call_log(None);
                }
                if matrix.state("contacts.read") == Some(FeatureState::Available)
                    && page_state(|s| !matches!(s.contacts_status, Status::Ready | Status::Loading))
                {
                    load_contacts();
                }
            }
        }
        _ => {}
    }
}

fn changed(device: DeviceId, call: &CallState) {
    match call.state.as_str() {
        "ringing" | "active" => note_call_ongoing(device, call),
        "ended" => note_call_ended(device),
        _ => {}
    }
    if call.state == "active" {
        let mut call = call.clone();
        let kept = in_progress(|c| c.get(&device).filter(|p| p.id == call.id).map(|p| p.since));
        call.since = local_since(kept, call.since, now_ms());
        let call = &call;
        match in_progress(|c| c.insert(device, call.clone())) {
            Some(previous) if previous.id == call.id => {}
            previous => {
                if let Some(previous) = previous {
                    toast::remove(TOAST_GROUP, &format!("{ACTIVE}{}", key(device, &previous.id)));
                }
                if can_control_call(device, call) {
                    show_in_progress(device, call);
                }
            }
        }
        // Answered or dialed here: talk here too, where the phone allows it.
        let answered_here = {
            let mut answered = ANSWERED_HERE.lock().unwrap_or_else(|e| e.into_inner());
            answered.take_if(|(d, id)| *d == device && *id == call.id).is_some()
        };
        // A new outgoing call soon after this PC dialed (its ID isn't known before).
        let dialed_here = kept.is_none()
            && !call.incoming
            && DIALED_HERE
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .take_if(|(d, at)| *d == device && at.elapsed() < DIALED_HERE_FOR)
                .is_some();
        if answered_here || dialed_here {
            crate::call_audio::start(device);
        }
        core_host::host().hub.changed(Changes::CALLS);
    } else if call.state == "ended" || in_progress(|c| c.get(&device).is_some_and(|c| c.id == call.id)) {
        finish(device);
    }
    match call.state.as_str() {
        "ringing" if call.incoming => {
            // Silenced here or on the phone stays silenced while it rings.
            let previous = ringing(|r| r.get(&device).cloned());
            let shown = CallState { silenced: ring_silenced(previous.as_ref(), call), ..call.clone() };
            if let Some(previous) = ringing(|r| r.insert(device, shown.clone()))
                && previous.id != call.id
            {
                toast::remove(TOAST_GROUP, &key(device, &previous.id));
            }
            // Quiet on the phone, quiet here: Home still shows it ringing.
            if !dnd_keeps_quiet(device, call) {
                show_ringing(device, &shown, shown.silenced);
            }
            core_host::host().hub.changed(Changes::CALLS);
        }
        "ended" if call.missed => {
            stop_ringing(device);
            if !dnd_keeps_quiet(device, call) {
                show_missed(device, call);
            }
            crate::badges::missed_call(device);
        }
        // Answered (here or on the phone) or over.
        _ => stop_ringing(device),
    }
}

/// Whether a call's pop-up stays off this PC because the phone's Do Not
/// Disturb keeps it quiet there and the user asked this PC to follow it
/// (#1058). The phone says so for each call, as Android decides it (a starred
/// contact or a repeat caller may ring through); a phone that doesn't say
/// (0.1.6) keeps every call quiet while it's on Do Not Disturb.
fn dnd_keeps_quiet(device: DeviceId, call: &CallState) -> bool {
    crate::notifications::follows_phone_dnd() && {
        let phone_dnd = core_host::host().hub.read(|s| s.toggles.get(&device).is_some_and(|t| t.dnd));
        quiet_for_dnd(true, phone_dnd, call.quiet)
    }
}

fn quiet_for_dnd(follow_dnd: bool, phone_dnd: bool, quiet: Option<bool>) -> bool {
    follow_dnd && quiet.unwrap_or(phone_dnd)
}

/// How far apart the phone's clock and this PC's may be for a call that has
/// just been answered to still count as just answered.
const JUST_ANSWERED_MS: i64 = 30_000;

/// When a call was answered, on this PC's clock. The phone says when by its
/// own clock, which can be seconds off this PC's, so the call's clock would
/// stand at 0:00 and then lag (or jump ahead). A call answered just now starts
/// now; one already going when this PC heard of it keeps the phone's time; the
/// same call again keeps what was chosen (`kept`).
fn local_since(kept: Option<Option<i64>>, phone: Option<i64>, now: i64) -> Option<i64> {
    match (kept, phone) {
        (Some(kept), _) => kept,
        (None, Some(since)) if (now - since).abs() < JUST_ANSWERED_MS => Some(now),
        (None, phone) => phone,
    }
}

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

/// The call in progress is over (or out of reach).
fn finish(device: DeviceId) {
    crate::call_audio::end(device);
    notified(|n| n.remove(&device));
    if let Some(call) = in_progress(|c| c.remove(&device)) {
        toast::remove(TOAST_GROUP, &format!("{ACTIVE}{}", key(device, &call.id)));
        core_host::host().hub.changed(Changes::CALLS);
    }
}

/// Whether a ringing call `now` rings silenced: the phone says its ringer
/// stopped (its volume key, or a PC's Silence), or this PC silenced the same
/// call before (the phone may report it again as it learns more).
fn ring_silenced(previous: Option<&CallState>, now: &CallState) -> bool {
    now.silenced || previous.is_some_and(|p| p.id == now.id && p.silenced)
}

/// Silences `device`'s ringing call `id` (or the one ringing, with `None`):
/// this PC's ring stops at once and the call stays, and the phone is asked
/// to stop its ringer too where this PC controls its calls. What Silence
/// does on the call's pop-up and on Nectar Island. The phone then tells
/// every PC, so the others stop ringing as well.
pub fn silence(device: DeviceId, id: Option<&str>) {
    let Some(call) = ringing(|r| {
        r.get_mut(&device).filter(|c| id.is_none_or(|id| c.id == id)).map(|c| {
            c.silenced = true;
            c.clone()
        })
    }) else {
        return;
    };
    if !dnd_keeps_quiet(device, &call) {
        show_ringing(device, &call, true);
    }
    core_host::host().hub.changed(Changes::CALLS);
    // An app plays its own ringtone, which the phone can't silence.
    if !can_control_call(device, &call) || call.app.is_some() {
        return;
    }
    let Some(node) = core_host::node() else { return };
    core_host::spawn(async move {
        match node.call_command(device, call.id, CallCommand::Silence).await {
            // Answered or over meanwhile: nothing left to silence.
            Ok(()) | Err(Error::NotFound) => {}
            Err(e) => {
                tracing::info!(device = %device.short(), error = %e, "the phone didn't silence its ringer")
            }
        }
    });
}

fn stop_ringing(device: DeviceId) {
    if let Some(call) = ringing(|r| r.remove(&device)) {
        toast::remove(TOAST_GROUP, &key(device, &call.id));
        core_host::host().hub.changed(Changes::CALLS);
    }
}

/// A call in an app rather than a phone call, by the ID the phone gives it (#434).
pub fn is_app_call(id: &str) -> bool {
    id.starts_with("app:")
}

/// Who's calling: the name the phone knows, else the one in this computer's contacts.
pub fn caller_name(call: &CallState) -> Option<String> {
    call.name.clone().filter(|n| !n.trim().is_empty()).or_else(|| {
        call.number.as_deref().filter(|n| !n.trim().is_empty()).and_then(local_contacts::find).map(|f| f.name)
    })
}

/// Who's calling, as well as the phone and this computer know.
fn caller(call: &CallState) -> String {
    caller_name(call)
        .or_else(|| call.number.clone().filter(|n| !n.trim().is_empty()))
        .unwrap_or_else(|| tr!("Calls", "Unknown caller"))
}

fn phone_name(device: DeviceId) -> String {
    core_host::host().hub.read(|s| s.name_of(&device)).unwrap_or_else(|| tr!("App", "your phone"))
}

/// Whether Nectar Island shows the call where it can be seen, so its
/// notification is left out: one surface per call. Only on a Mac, where the
/// Island's card or pill has Answer and Hang up and the notification's
/// buttons would only repeat them; elsewhere both show, as they always have.
fn island_shows_call() -> bool {
    #[cfg(target_os = "macos")]
    {
        use crate::{menu_bar_island, settings};
        let style =
            menu_bar_island::Style::from_settings(settings::nectar_island(), settings::menu_bar_status());
        menu_bar_island::island_shows_call(
            style,
            settings::nectar_island_calls(),
            crate::platform::tray::item_in_sight(),
        )
    }
    #[cfg(not(target_os = "macos"))]
    {
        false
    }
}

fn show_ringing(device: DeviceId, call: &CallState, silenced: bool) {
    if island_shows_call() {
        return;
    }
    let mut actions = Vec::new();
    if can_control_call(device, call) {
        actions.push((CALL_ANSWER.to_owned(), tr!("Calls", "Answer")));
        actions.push((CALL_DECLINE.to_owned(), tr!("Calls", "Decline")));
        // An app plays its own ringtone: there's nothing for the phone to silence.
        if !silenced && call.app.is_none() {
            actions.push((ACTION_SILENCE.to_owned(), tr!("Calls", "Silence")));
        }
    }
    // The number under the name, when there's a name; or the app a call is in.
    let body = match (&call.app, caller_name(call), &call.number) {
        (Some(app), _, _) => tr!("Calls", "%1 call on %2", app, phone_name(device)),
        (None, Some(_), Some(number)) => tr!("Calls", "%1 · on %2", number, phone_name(device)),
        _ => tr!("Calls", "Calling %1", phone_name(device)),
    };
    toast::show(Toast {
        device: TOAST_GROUP.into(),
        key: key(device, &call.id),
        title: caller(call),
        body,
        attribution: "NectarLink".into(),
        icon: caller_photo(device, call),
        image: None,
        actions,
        reply: None,
        // With Phone as speaker on, this PC's sound goes to the phone, so a
        // ring here would only play again on a phone that's ringing already.
        silent: silenced || crate::pc_audio_stream::is_enabled(),
        progress: None,
        call: true,
        persistent: false,
    });
}

/// A quiet notification for the call in progress: mute, speaker, end
/// (for a phone whose calls the PC controls).
fn show_in_progress(device: DeviceId, call: &CallState) {
    notified(|n| n.insert(device, call.id.clone()));
    if island_shows_call() {
        return;
    }
    let mut actions = Vec::new();
    if let Some(controls) = &call.controls {
        actions.push(if controls.muted {
            (ACTION_UNMUTE.to_owned(), tr!("Calls", "Unmute"))
        } else {
            (ACTION_MUTE.to_owned(), tr!("Calls", "Mute"))
        });
        actions.push(if controls.speaker {
            (ACTION_EARPIECE.to_owned(), tr!("Calls", "Earpiece"))
        } else {
            (ACTION_SPEAKER.to_owned(), tr!("Calls", "Speaker"))
        });
    }
    actions.push((CALL_END.to_owned(), tr!("Calls", "End")));
    toast::show(Toast {
        device: TOAST_GROUP.into(),
        key: format!("{ACTIVE}{}", key(device, &call.id)),
        title: tr!("Calls", "On a call with %1", caller(call)),
        body: match &call.app {
            Some(app) => tr!("Calls", "%1 call on %2", app, phone_name(device)),
            None => tr!("Calls", "On %1", phone_name(device)),
        },
        attribution: "NectarLink".into(),
        icon: caller_photo(device, call),
        image: None,
        actions,
        reply: None,
        silent: true,
        progress: None,
        call: false,
        persistent: false,
    });
}

/// Asks a phone to do something with its call; problems are shown.
/// The call answered from this PC, until the phone says it's active: its
/// sound then moves here on its own (`call_audio`).
static ANSWERED_HERE: Mutex<Option<(DeviceId, String)>> = Mutex::new(None);

/// When this PC last asked a phone to dial: the next outgoing call there
/// within [`DIALED_HERE_FOR`] has its sound moved here on its own.
static DIALED_HERE: Mutex<Option<(DeviceId, std::time::Instant)>> = Mutex::new(None);

/// How long a dial from here waits for its call (the phone may open its
/// dialer for a tap first).
const DIALED_HERE_FOR: std::time::Duration = std::time::Duration::from_secs(60);

fn note_answered_here(device: DeviceId, call: &str, command: CallCommand) {
    // An app call's sound can't move to the PC (#434): it stays on the phone.
    if command == CallCommand::Answer && !is_app_call(call) {
        *ANSWERED_HERE.lock().unwrap_or_else(|e| e.into_inner()) = Some((device, call.to_owned()));
    }
}

pub fn command(device: DeviceId, call: String, command: CallCommand) {
    note_answered_here(device, &call, command);
    let Some(node) = core_host::node() else { return };
    core_host::spawn(async move {
        if let Err(e) = node.call_command(device, call, command).await {
            show_command_error(command, e);
        }
    });
}

fn show_command_error(command: CallCommand, error: Error) {
    match error {
        // Hanging up a call that just ended did what was asked.
        Error::NotFound if command == CallCommand::Decline => {}
        Error::NotFound => show_message(tr!("Calls", "That call is over.")),
        Error::Declined if command == CallCommand::Decline => {
            show_message(tr!("Calls", "The phone couldn't hang up. End the call on the phone."));
        }
        e => show_message(describe(&e)),
    }
}

fn show_missed(device: DeviceId, call: &CallState) {
    toast::show(Toast {
        device: TOAST_GROUP.into(),
        key: format!("missed {}", key(device, &call.id)),
        title: tr!("Calls", "Missed call from %1", caller(call)),
        body: tr!("Calls", "On %1", phone_name(device)),
        attribution: "NectarLink".into(),
        icon: caller_photo(device, call),
        image: None,
        actions: Vec::new(),
        reply: None,
        silent: false,
        progress: None,
        call: false,
        persistent: false,
    });
}

/// The caller's photo for a call's notification. The phone sends it while
/// the call rings (and with an outgoing call); the answered or missed call
/// reuses the one kept then. Without the phone's, this computer's contact's.
pub fn caller_photo(device: DeviceId, call: &CallState) -> Option<PathBuf> {
    caller_photo_in(&crate::notifications::images_dir(), device, call)
        .or_else(|| call.number.as_deref().and_then(local_contacts::find).and_then(|f| f.photo))
}

fn caller_photo_in(dir: &Path, device: DeviceId, call: &CallState) -> Option<PathBuf> {
    // Telecom can switch the active caller without ending this call ID.
    let caller = format!("{} {}", key(device, &call.id), call.number.as_deref().unwrap_or_default());
    let path = dir.join(format!("call-{:016x}.jpg", crate::photos::fingerprint(&caller)));
    let Some(photo) = call.photo.as_deref() else {
        return path.exists().then_some(path);
    };
    match std::fs::create_dir_all(dir).and_then(|()| std::fs::write(&path, photo)) {
        Ok(()) => Some(path),
        Err(e) => {
            tracing::warn!(error = %e, "can't keep a caller's photo");
            None
        }
    }
}

/// The user pressed a button on a call notification.
pub fn on_toast(key: &str, action: &str) {
    if key.starts_with("missed ") {
        return;
    }
    let (key, in_call) = match key.strip_prefix(ACTIVE) {
        Some(key) => (key, true),
        None => (key, false),
    };
    let Some((device, call)) = key.split_once(' ') else { return };
    let Ok(device) = device.parse::<DeviceId>() else { return };
    let command = match action {
        CALL_ANSWER => CallCommand::Answer,
        CALL_DECLINE | CALL_END => CallCommand::Decline,
        ACTION_SILENCE => CallCommand::Silence,
        ACTION_MUTE => CallCommand::Mute(true),
        ACTION_UNMUTE => CallCommand::Mute(false),
        ACTION_SPEAKER => CallCommand::Speaker(true),
        ACTION_EARPIECE => CallCommand::Speaker(false),
        _ => return,
    };
    if command == CallCommand::Silence && !in_call {
        silence(device, Some(call));
        return;
    }
    if !in_call || command == CallCommand::Decline {
        self::command(device, call.to_owned(), command);
        return;
    }
    note_answered_here(device, call, command);
    // A button took the notification away: it comes back (quietly) once
    // the phone has done it, with the new state, unless the call ended.
    let Some(node) = core_host::node() else { return };
    let call = call.to_owned();
    core_host::spawn(async move {
        match node.call_command(device, call.clone(), command).await {
            Ok(()) => {
                // The phone's new state comes as its own event, right after.
                tokio::time::sleep(Duration::from_millis(400)).await;
                if let Some(active) = active(device).filter(|c| c.id == call) {
                    show_in_progress(device, &active);
                }
            }
            Err(e) => show_command_error(command, e),
        }
    });
}

// ---- Calls page: call log, contacts and dialing ----

#[derive(Debug, Default)]
struct PageState {
    device: Option<DeviceId>,
    log_status: Status,
    log: Vec<CallLogEntry>,
    more_log: bool,
    loading_older: bool,
    contacts_status: Status,
    contacts: Vec<Contact>,
    dialing: bool,
    /// The phone's SIMs, to pick which one calls (#112).
    sims: CallSims,
    /// Caller photos saved, by call log entry ID.
    log_photos: HashMap<String, PathBuf>,
    /// Contact photos saved, by contact ID.
    contact_photos: HashMap<String, PathBuf>,
    /// Bumped when the phone changes, so late answers are dropped.
    generation: u64,
}

static PAGE: Mutex<Option<PageState>> = Mutex::new(None);

fn page_state<T>(f: impl FnOnce(&mut PageState) -> T) -> T {
    f(PAGE.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default())
}

fn page_changed() {
    core_host::host().hub.changed(Changes::CALLS);
}

/// Clears an unpaired phone's call log and contacts. The saved photos don't say
/// which phone they came from, so all of them go and another open phone fetches
/// its own again.
fn forget_page_data(device: DeviceId) {
    if let Ok(entries) = std::fs::read_dir(crate::notifications::images_dir()) {
        for entry in entries.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.starts_with("call-") || name.starts_with("contact-") {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }
    let open = page_state(|s| s.device);
    if open == Some(device) {
        page_state(|s| *s = PageState { generation: s.generation.wrapping_add(1), ..PageState::default() });
        page_changed();
    } else if open.is_some() {
        reload();
    }
}

/// Drops in-memory call logs and contacts while the window is closed to the
/// tray; active calls (`IN_PROGRESS`) are kept for notifications.
pub fn release_idle_resources() {
    let mut released = false;
    page_state(|s| {
        if !s.dialing && (s.device.is_some() || !s.log.is_empty() || !s.contacts.is_empty()) {
            let generation = s.generation.wrapping_add(1);
            *s = PageState { generation, ..PageState::default() };
            released = true;
        }
    });
    if released {
        page_changed();
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct View {
    pub device: Option<DeviceId>,
    pub log_status: Status,
    pub call_log: Value,
    pub more_log: bool,
    pub loading_older: bool,
    pub contacts_status: Status,
    pub contacts: Value,
    pub dialing: bool,
    /// `[{ id, label }]` when the phone has more than one SIM to call with.
    pub sims: Value,
    /// The SIM calls go out on (an id from `sims`), or `""`.
    pub sim: String,
}

pub fn view() -> View {
    page_state(|s| {
        // The phone's contacts and this computer's as one list.
        let merged = local_contacts::merge(&s.contacts, &s.contact_photos, &local_contacts::entries());
        // Match call log numbers to contacts for photos and fallback names.
        let mut by_digits: HashMap<String, (&str, Option<&PathBuf>)> = HashMap::new();
        for m in &merged {
            for n in &m.contact.numbers {
                let d = digits(&n.number);
                if !d.is_empty() {
                    by_digits.entry(d).or_insert((m.contact.name.as_str(), m.photo.as_ref()));
                }
            }
        }
        View {
            device: s.device,
            log_status: s.log_status,
            call_log: Value::Array(
                s.log
                    .iter()
                    .map(|e| {
                        let matched = digits(&e.number);
                        let from_contact =
                            (!matched.is_empty()).then(|| by_digits.get(&matched).copied()).flatten();
                        let photo = s
                            .log_photos
                            .get(&e.id)
                            .or_else(|| from_contact.and_then(|(_, p)| p))
                            .map(|p| crate::icons::file_url(p))
                            .unwrap_or_default();
                        let name = e
                            .name
                            .as_deref()
                            .filter(|n| !n.trim().is_empty())
                            .or_else(|| from_contact.map(|(n, _)| n).filter(|n| !n.trim().is_empty()))
                            .unwrap_or_default();
                        log_entry_json(e, name, photo)
                    })
                    .collect(),
            ),
            more_log: s.more_log,
            loading_older: s.loading_older,
            // This computer's contacts are there whether the phone is or not.
            contacts_status: if merged.is_empty() { s.contacts_status } else { Status::Ready },
            contacts: Value::Array(
                merged.iter().map(|m| contact_json(&m.contact, m.photo.as_ref(), m.source)).collect(),
            ),
            dialing: s.dialing,
            sims: if s.sims.sims.len() > 1 {
                Value::Array(
                    s.sims.sims.iter().map(|sim| json!({ "id": sim.id, "label": sim.label })).collect(),
                )
            } else {
                Value::Array(Vec::new())
            },
            sim: s.device.and_then(|d| sim_from(&s.sims, chosen_sim(d).as_deref())).unwrap_or_default(),
        }
    })
}

// ---- SIM choice (#112) ----

/// The SIM picked for each phone, kept in `call-sims.json`.
static CHOSEN_SIMS: Mutex<Option<HashMap<DeviceId, String>>> = Mutex::new(None);

fn sims_file() -> PathBuf {
    core_host::host().data_dir.join("call-sims.json")
}

fn load_chosen(path: &Path) -> HashMap<DeviceId, String> {
    std::fs::read(path)
        .ok()
        .and_then(|b| serde_json::from_slice::<HashMap<String, String>>(&b).ok())
        .map(|m| m.into_iter().filter_map(|(k, v)| Some((k.parse().ok()?, v))).collect())
        .unwrap_or_default()
}

fn save_chosen(path: &Path, chosen: &HashMap<DeviceId, String>) -> std::io::Result<()> {
    let plain: HashMap<String, &String> = chosen.iter().map(|(k, v)| (k.to_string(), v)).collect();
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_vec(&plain).map_err(std::io::Error::other)?)?;
    std::fs::rename(&tmp, path)
}

fn chosen_sim(device: DeviceId) -> Option<String> {
    let mut guard = CHOSEN_SIMS.lock().unwrap_or_else(|e| e.into_inner());
    guard.get_or_insert_with(|| load_chosen(&sims_file())).get(&device).cloned()
}

/// The SIM to call on with `sims`: the one picked if it's still there, else
/// the phone's own default, else the first when there's a choice to make.
/// `None` when the phone has one SIM or doesn't list them.
fn sim_from(sims: &CallSims, chosen: Option<&str>) -> Option<String> {
    if sims.sims.len() < 2 {
        return None;
    }
    chosen
        .filter(|c| sims.sims.iter().any(|s| s.id == *c))
        .or(sims.default.as_deref())
        .or(sims.sims.first().map(|s| s.id.as_str()))
        .map(str::to_owned)
}

/// Calls from this PC to `device` go out on `sim` from now on.
pub fn choose_sim(device: DeviceId, sim: String) {
    {
        let mut guard = CHOSEN_SIMS.lock().unwrap_or_else(|e| e.into_inner());
        let chosen = guard.get_or_insert_with(|| load_chosen(&sims_file()));
        chosen.insert(device, sim);
        if let Err(e) = save_chosen(&sims_file(), chosen) {
            tracing::warn!(error = %e, "can't save the SIM choice");
        }
    }
    page_changed();
}

fn load_sims() {
    let Some((device, generation)) = page_state(|s| s.device.map(|d| (d, s.generation))) else { return };
    let Some(node) = core_host::node() else { return };
    core_host::spawn(async move {
        let sims = match node.call_sims(device).await {
            Ok(sims) => sims,
            Err(e) => {
                tracing::debug!(error = %e, "can't list the phone's SIMs");
                return;
            }
        };
        page_state(|s| {
            if s.generation == generation {
                s.sims = sims;
            }
        });
        page_changed();
    });
}

fn log_entry_json(e: &CallLogEntry, name: &str, photo: String) -> Value {
    json!({
        "id": e.id,
        "number": e.number,
        "name": name,
        "photo": photo,
        "direction": e.direction,
        "date": e.date,
        "duration": e.duration,
    })
}

fn contact_json(c: &Contact, photo: Option<&PathBuf>, source: &str) -> Value {
    let numbers: Vec<Value> = c
        .numbers
        .iter()
        .map(|n| {
            json!({
                "number": n.number,
                "label": n.label.clone().unwrap_or_default(),
            })
        })
        .collect();
    json!({
        "id": c.id,
        "name": c.name,
        "numbers": numbers,
        "starred": c.starred,
        "photo": photo.map(|p| crate::icons::file_url(p)).unwrap_or_default(),
        // "phone", "computer" (only in this PC's address book) or "both".
        "source": source,
    })
}

/// Shows `device`'s call log and contacts (again: reloads).
pub fn open_device(device: DeviceId) {
    let same = page_state(|s| {
        let same = s.device == Some(device);
        if !same {
            *s = PageState { device: Some(device), generation: s.generation + 1, ..PageState::default() };
        }
        same
    });
    refresh_hfp_cache_async(Some(device));
    if !same {
        page_changed();
    }
    load_call_log(None);
    load_contacts();
    load_sims();
}

/// Loads `device`'s contacts in the background if not already loaded for it
/// (used by Messages' recipient autocomplete).
pub fn ensure_contacts(device: DeviceId) {
    let should_load = page_state(|s| {
        if s.device != Some(device) {
            *s = PageState { device: Some(device), generation: s.generation + 1, ..PageState::default() };
            true
        } else {
            s.contacts.is_empty() && s.contacts_status != Status::Loading
        }
    });
    local_contacts::refresh_if_stale();
    if should_load {
        load_contacts();
    }
}

pub fn reload() {
    let dev = page_state(|s| s.device);
    refresh_hfp_cache_async(dev);
    load_call_log(None);
    load_contacts();
    load_sims();
}

pub fn load_older() {
    let before = page_state(|s| {
        if s.loading_older || !s.more_log {
            return None;
        }
        s.loading_older = true;
        s.log.last().map(|e| e.date)
    });
    if before.is_some() {
        page_changed();
        load_call_log(before);
    }
}

fn load_call_log(before: Option<i64>) {
    let Some((device, generation)) = page_state(|s| {
        if before.is_none() && s.log.is_empty() {
            s.log_status = Status::Loading;
        }
        s.device.map(|d| (d, s.generation))
    }) else {
        return;
    };
    page_changed();
    let Some(node) = core_host::node() else { return };
    core_host::spawn(async move {
        let result = node.call_log(device, before, LOG_PAGE).await;
        let photos = match &result {
            Ok(entries) => save_log_photos(device, entries),
            Err(_) => HashMap::new(),
        };
        page_state(|s| {
            // Only the older page's own load ends it: a refresh can finish first.
            if before.is_some() {
                s.loading_older = false;
            }
            if s.generation != generation {
                return;
            }
            match result {
                Ok(page) => {
                    let full = page.len() as u32 >= LOG_PAGE;
                    if before.is_none() {
                        let oldest = page.last().map(|e| e.date).unwrap_or(i64::MAX);
                        let older: Vec<CallLogEntry> = s.log.drain(..).filter(|e| e.date < oldest).collect();
                        let had_older = !older.is_empty();
                        s.log = page;
                        s.log.extend(older);
                        s.more_log = full || (had_older && s.more_log);
                    } else {
                        s.log.extend(page);
                        s.more_log = full;
                    }
                    s.log_photos.extend(photos);
                    s.log_status = Status::Ready;
                    crate::bridge::app::update_home_calls(device, &s.log);
                }
                Err(e) => {
                    tracing::debug!(error = %e, "can't read call log");
                    s.log_status = if s.log.is_empty() { Status::of(&e) } else { Status::Ready };
                }
            }
        });
        page_changed();
    });
}

fn load_contacts() {
    let Some((device, generation)) = page_state(|s| {
        if s.contacts.is_empty() {
            s.contacts_status = Status::Loading;
        }
        s.device.map(|d| (d, s.generation))
    }) else {
        return;
    };
    page_changed();
    let Some(node) = core_host::node() else { return };
    core_host::spawn(async move {
        let mut all = Vec::new();
        let mut err = None;
        for page in 0..MAX_CONTACT_PAGES {
            let offset = page * CONTACTS_PAGE;
            match node.contacts(device, None, offset, CONTACTS_PAGE).await {
                Ok(items) => {
                    let full = items.len() as u32 >= CONTACTS_PAGE;
                    all.extend(items);
                    if !full {
                        break;
                    }
                }
                Err(e) => {
                    // Past the first page, the ones that came are shown.
                    if page == 0 {
                        err = Some(e);
                    } else {
                        tracing::debug!(error = %e, page, "can't list the rest of the contacts");
                    }
                    break;
                }
            }
        }
        let photos = if err.is_none() { save_contact_photos(device, &all) } else { HashMap::new() };
        page_state(|s| {
            if s.generation != generation {
                return;
            }
            match err {
                None => {
                    s.contacts = all;
                    s.contact_photos.extend(photos);
                    s.contacts_status = Status::Ready;
                }
                Some(e) => {
                    tracing::debug!(error = %e, "can't list contacts");
                    s.contacts_status = if s.contacts.is_empty() { Status::of(&e) } else { Status::Ready };
                }
            }
        });
        page_changed();
    });
}

fn save_log_photos(device: DeviceId, entries: &[CallLogEntry]) -> HashMap<String, PathBuf> {
    let dir = crate::notifications::images_dir();
    if std::fs::create_dir_all(&dir).is_err() {
        return HashMap::new();
    }
    entries
        .iter()
        .filter_map(|e| {
            let photo = e.photo.as_ref()?;
            let path = dir.join(format!(
                "call-log-{:016x}.jpg",
                crate::photos::fingerprint(&format!("{device} {}", e.id))
                    ^ crate::photos::fingerprint_bytes(photo)
            ));
            if !path.exists() {
                std::fs::write(&path, photo).ok()?;
            }
            Some((e.id.clone(), path))
        })
        .collect()
}

fn save_contact_photos(device: DeviceId, contacts: &[Contact]) -> HashMap<String, PathBuf> {
    let dir = crate::notifications::images_dir();
    if std::fs::create_dir_all(&dir).is_err() {
        return HashMap::new();
    }
    contacts
        .iter()
        .filter_map(|c| {
            let photo = c.photo.as_ref()?;
            let path = dir.join(format!(
                "contact-{:016x}.jpg",
                crate::photos::fingerprint(&format!("{device} {}", c.id))
                    ^ crate::photos::fingerprint_bytes(photo)
            ));
            if !path.exists() {
                std::fs::write(&path, photo).ok()?;
            }
            Some((c.id.clone(), path))
        })
        .collect()
}

/// Why a call couldn't be placed, for the user.
pub fn dial_problem(error: &Error) -> String {
    match error {
        Error::Denied => tr!("Calls", "Calls are turned off for this phone."),
        Error::Unsupported => tr!(
            "Calls",
            "The phone doesn't place calls for this PC. Allow it in the NectarLink app on the phone."
        ),
        Error::Offline | Error::NotPaired | Error::Timeout => tr!("Calls", "The phone isn't connected."),
        _ => tr!("Calls", "The phone couldn't place that call."),
    }
}

#[derive(Default)]
struct DialStarts(Mutex<Vec<(DeviceId, String, Instant)>>);

impl DialStarts {
    fn claim(&self, device: DeviceId, number: &str, now: Instant) -> bool {
        let mut starts = self.0.lock().unwrap_or_else(|e| e.into_inner());
        starts.retain(|(_, _, at)| now.saturating_duration_since(*at) < Duration::from_secs(2));
        if starts.iter().any(|(d, n, _)| *d == device && n == number) {
            return false;
        }
        starts.push((device, number.to_owned(), now));
        true
    }
}

/// Asks `device` to dial `number`.
pub fn dial(device: DeviceId, number: String) {
    static STARTS: DialStarts = DialStarts(Mutex::new(Vec::new()));
    let number = number.trim().to_owned();
    let Some(node) = core_host::node() else { return };
    if number.is_empty() || !STARTS.claim(device, &number, Instant::now()) {
        return;
    }
    // The SIM picked on the Calls page, also for a call started elsewhere
    // (Messages, the command palette).
    let sim = page_state(|s| {
        s.dialing = true;
        if s.device == Some(device) {
            sim_from(&s.sims, chosen_sim(device).as_deref())
        } else {
            // A calling app (`app:...`) only for calls from the Calls page,
            // where it shows: a number from elsewhere may not be on it.
            chosen_sim(device).filter(|sim| !sim.starts_with("app:"))
        }
    });
    page_changed();
    core_host::spawn(async move {
        // Before asking: the phone may report the call before it answers this.
        *DIALED_HERE.lock().unwrap_or_else(|e| e.into_inner()) = Some((device, std::time::Instant::now()));
        let result = node.call_dial(device, number, sim).await;
        page_state(|s| s.dialing = false);
        page_changed();
        if let Err(e) = result {
            DIALED_HERE.lock().unwrap_or_else(|e| e.into_inner()).take_if(|(d, _)| *d == device);
            show_message(dial_problem(&e));
        }
    });
}

/// Returns cached `(name, number)` pairs for `device` synchronously (0 ms) for
/// the Command Palette, and kicks off background loading of contacts/call log
/// if not yet cached.
pub fn palette_contacts(device: DeviceId) -> Vec<(String, String)> {
    let (out, need_contacts, need_log) = page_state(|s| {
        if s.device != Some(device) {
            *s = PageState { device: Some(device), generation: s.generation + 1, ..PageState::default() };
            return (Vec::new(), true, true);
        }
        let mut seen = std::collections::HashSet::new();
        let mut list = Vec::new();
        for c in &s.contacts {
            let name = c.name.trim();
            if name.is_empty() {
                continue;
            }
            for num in &c.numbers {
                let raw = num.number.trim();
                if raw.is_empty() {
                    continue;
                }
                let key = {
                    let d = digits(raw);
                    if d.is_empty() { raw.to_ascii_lowercase() } else { d }
                };
                if seen.insert(key) {
                    list.push((name.to_owned(), raw.to_owned()));
                }
            }
        }
        for e in &s.log {
            let raw = e.number.trim();
            if raw.is_empty() {
                continue;
            }
            let key = {
                let d = digits(raw);
                if d.is_empty() { raw.to_ascii_lowercase() } else { d }
            };
            if seen.insert(key) {
                let name = e.name.as_deref().map(str::trim).filter(|n| !n.is_empty()).unwrap_or(raw);
                list.push((name.to_owned(), raw.to_owned()));
            }
        }
        let need_contacts = s.contacts.is_empty() && s.contacts_status != Status::Loading;
        let need_log = s.log.is_empty() && s.log_status != Status::Loading;
        (list, need_contacts, need_log)
    });
    if need_contacts {
        load_contacts();
    }
    if need_log {
        load_call_log(None);
    }
    out
}

/// Places a call from the Command Palette on `device`.
pub fn dial_from_palette(device: DeviceId, number: &str) {
    dial(device, number.to_owned());
}

static HFP_CACHE: Mutex<Option<(Option<DeviceId>, bt_hfp::HfpStatus)>> = Mutex::new(None);

fn refresh_hfp_cache(device: Option<DeviceId>) -> bt_hfp::HfpStatus {
    let target = device.or_else(|| page_state(|s| s.device));
    let name = target.map(phone_name);
    let status = bt_hfp::probe_status(name.as_deref());
    if let Ok(mut guard) = HFP_CACHE.lock() {
        *guard = Some((target, status.clone()));
    }
    status
}

fn refresh_hfp_cache_async(device: Option<DeviceId>) {
    let target = device.or_else(|| page_state(|s| s.device));
    let _ = std::thread::Builder::new().name("hfp-probe".into()).spawn(move || {
        refresh_hfp_cache(target);
        page_changed();
    });
}

/// Returns the current Bluetooth HFP / PC audio status for `device`.
pub fn hfp_status(device: Option<DeviceId>) -> bt_hfp::HfpStatus {
    let target = device.or_else(|| page_state(|s| s.device));
    if let Ok(mut guard) = HFP_CACHE.lock() {
        if let Some((cached_dev, status)) = guard.as_ref()
            && *cached_dev == target
        {
            return status.clone();
        }
        let placeholder = bt_hfp::HfpStatus::default();
        *guard = Some((target, placeholder.clone()));
        drop(guard);
        refresh_hfp_cache_async(target);
        return placeholder;
    }
    bt_hfp::HfpStatus::default()
}

/// Opens a Bluetooth connection to route call audio through this PC.
pub fn connect_pc_audio(device: Option<DeviceId>) {
    let target = device.or_else(|| page_state(|s| s.device));
    let name = target.map(phone_name);
    let _ =
        std::thread::Builder::new().name("hfp-connect".into()).spawn(move || {
            match bt_hfp::connect_audio(name.as_deref()) {
                Ok(status) => {
                    if status.connected {
                        call_sound_here();
                    }
                    if let Ok(mut guard) = HFP_CACHE.lock() {
                        *guard = Some((target, status));
                    }
                    page_changed();
                }
                Err(err) => {
                    refresh_hfp_cache(target);
                    page_changed();
                    show_message(err);
                }
            }
        });
}

/// Opens Windows Bluetooth & devices settings (`ms-settings:bluetooth`).
pub fn open_bluetooth_settings() {
    bt_hfp::open_bluetooth_settings();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn concurrent_dials_share_one_start_per_phone_and_number() {
        let starts = DialStarts::default();
        let phone = DeviceId([1; 32]);
        let now = Instant::now();
        std::thread::scope(|scope| {
            let first = scope.spawn(|| starts.claim(phone, "123", now));
            let second = scope.spawn(|| starts.claim(phone, "123", now));
            assert_ne!(first.join().unwrap(), second.join().unwrap());
        });
        assert!(starts.claim(phone, "124", now));
        assert!(starts.claim(DeviceId([2; 32]), "123", now));
        assert!(!starts.claim(phone, "123", now + Duration::from_millis(1999)));
        assert!(starts.claim(phone, "123", now + Duration::from_secs(2)));
    }

    #[test]
    fn a_calls_clock_starts_on_this_pcs_time() {
        let now = 1_000_000;
        // Just answered, by a phone whose clock runs 4 s ahead: it starts now.
        assert_eq!(local_since(None, Some(now + 4_000), now), Some(now));
        // Already going when this PC heard of it: the phone's time.
        assert_eq!(local_since(None, Some(now - 600_000), now), Some(now - 600_000));
        // The same call again keeps what was chosen, even when the phone says otherwise.
        assert_eq!(local_since(Some(Some(now - 5_000)), Some(now + 4_000), now), Some(now - 5_000));
        assert_eq!(local_since(None, None, now), None);
    }

    fn call(name: Option<&str>, number: Option<&str>) -> CallState {
        CallState {
            id: "1".into(),
            state: "ringing".into(),
            incoming: true,
            number: number.map(Into::into),
            name: name.map(Into::into),
            photo: None,
            missed: false,
            since: None,
            controls: None,
            app: None,
            quiet: None,
            silenced: false,
        }
    }

    #[test]
    fn a_ring_silenced_on_the_phone_or_here_stays_silenced_until_another_call() {
        let rang = call(Some("Sam"), Some("+1555"));
        assert!(!ring_silenced(None, &rang));
        assert!(!ring_silenced(Some(&rang), &rang));
        // The phone says its ringer stopped (its volume key, or a PC's Silence).
        let silenced = CallState { silenced: true, ..rang.clone() };
        assert!(ring_silenced(Some(&rang), &silenced));
        // Silenced here, then the phone reports the call again (now with a name).
        let named = CallState { name: Some("Sam Doe".into()), ..rang.clone() };
        assert!(ring_silenced(Some(&silenced), &named));
        // Another call rings out loud.
        let next = CallState { id: "2".into(), ..rang };
        assert!(!ring_silenced(Some(&silenced), &next));
    }

    #[test]
    fn dialers_and_in_call_screens_are_call_notifications_but_message_apps_are_not() {
        for app in [
            "com.google.android.dialer",
            "com.android.dialer",
            "com.samsung.android.dialer",
            "com.android.server.telecom",
            "com.android.phone",
            "com.samsung.android.incallui",
        ] {
            assert!(is_dialer_app(app), "{app}");
        }
        for app in ["com.google.android.apps.messaging", "com.whatsapp", "com.android.systemui", ""] {
            assert!(!is_dialer_app(app), "{app}");
        }
    }

    #[test]
    fn an_answered_or_missed_call_keeps_the_photo_it_rang_with() {
        let dir = tempfile::tempdir().unwrap();
        let device = DeviceId([7; 32]);
        let mut ringing = call(Some("Sam"), Some("+1555"));
        assert_eq!(caller_photo_in(dir.path(), device, &ringing), None, "no photo, none kept");

        ringing.photo = Some(vec![0xff, 0xd8, 0xff]);
        let kept = caller_photo_in(dir.path(), device, &ringing).unwrap();
        assert_eq!(std::fs::read(&kept).unwrap(), [0xff, 0xd8, 0xff]);

        // The phone stops sending the photo once the call is answered or over.
        let answered = CallState { state: "active".into(), photo: None, ..ringing.clone() };
        assert_eq!(caller_photo_in(dir.path(), device, &answered), Some(kept.clone()));
        let switched = CallState { number: Some("+1666".into()), ..answered };
        assert_eq!(caller_photo_in(dir.path(), device, &switched), None);
        let missed = CallState { state: "ended".into(), missed: true, photo: None, ..ringing.clone() };
        assert_eq!(caller_photo_in(dir.path(), device, &missed), Some(kept));

        let another = CallState { id: "2".into(), photo: None, ..ringing };
        assert_eq!(caller_photo_in(dir.path(), device, &another), None, "another call's photo isn't reused");
    }

    #[test]
    fn calls_follow_the_phones_do_not_disturb_only_when_asked() {
        for phone_dnd in [false, true] {
            for quiet in [None, Some(false), Some(true)] {
                assert!(!quiet_for_dnd(false, phone_dnd, quiet), "setting off: always pops up");
            }
        }
        // The phone says what its Do Not Disturb does with this call.
        assert!(quiet_for_dnd(true, true, Some(true)));
        assert!(!quiet_for_dnd(true, true, Some(false)), "a caller DND lets through still rings");
        assert!(quiet_for_dnd(true, false, Some(true)), "the phone's word wins over a late toggle");
        assert!(!quiet_for_dnd(true, false, Some(false)));
        // A phone that doesn't say (0.1.6): quiet whenever it's on DND.
        assert!(quiet_for_dnd(true, true, None));
        assert!(!quiet_for_dnd(true, false, None));
    }

    #[test]
    fn a_call_rings_quietly_when_dnd_or_the_ringer_keeps_it_quiet() {
        // Do Not Disturb, as the phone says for this call or, from 0.1.6, its toggle.
        assert!(rings_quietly(Some(true), false, Some("ring")));
        assert!(!rings_quietly(Some(false), true, Some("ring")), "a caller DND lets through");
        assert!(rings_quietly(None, true, None));
        assert!(!rings_quietly(None, false, None), "nothing known: it rings");
        // The ringer on vibrate or silent: no ringtone, whatever DND does.
        assert!(rings_quietly(Some(false), false, Some("vibrate")));
        assert!(rings_quietly(None, false, Some("silent")));
        assert!(!rings_quietly(Some(false), false, Some("ring")));
        assert!(!rings_quietly(None, false, Some("bogus")));
    }

    #[test]
    fn media_is_seen_to_once_per_call() {
        use CallMedia::{Lower, Nothing, Pause};
        // A call that rings out loud pauses or lowers at once, as chosen.
        assert_eq!(media_for_call(false, Pause, true, false), (Some(Pause), true));
        assert_eq!(media_for_call(false, Lower, true, false), (Some(Lower), true));
        // Then later updates (answered, muted) leave it: music played again stays on.
        assert_eq!(media_for_call(true, Pause, true, false), (None, true));
        assert_eq!(media_for_call(true, Lower, false, true), (None, true));
        // Nothing does nothing, and the call is seen to.
        assert_eq!(media_for_call(false, Nothing, true, false), (None, true));
        assert_eq!(media_for_call(false, Nothing, false, true), (None, true));
    }

    #[test]
    fn a_call_the_phone_keeps_quiet_leaves_media_until_its_answered() {
        use CallMedia::{Lower, Pause};
        // Ringing quietly: nothing yet, and not seen to.
        let (now, handled) = media_for_call(false, Pause, true, true);
        assert_eq!(now, None);
        assert!(!handled);
        // Answered: it isn't ringing anymore, so the media pauses now.
        assert_eq!(media_for_call(handled, Pause, true, false), (Some(Pause), true));
        assert_eq!(media_for_call(false, Lower, true, true), (None, false));
        // Asked to act on quiet calls too: at once.
        assert_eq!(media_for_call(false, Pause, false, true), (Some(Pause), true));
        assert_eq!(media_for_call(false, Lower, false, true), (Some(Lower), true));
    }

    #[test]
    fn the_call_media_setting_reads_back() {
        for media in CallMedia::ALL {
            set_call_media(media.key(), false);
            assert_eq!(call_media(), *media);
            assert!(!CALL_MEDIA_SKIP_QUIET.load(Ordering::Relaxed));
        }
        set_call_media("bogus", true);
        assert_eq!(call_media(), CallMedia::Pause);
        assert!(CALL_MEDIA_SKIP_QUIET.load(Ordering::Relaxed));
    }

    #[test]
    fn callers_are_named_as_well_as_known() {
        assert_eq!(caller(&call(Some("Sam"), Some("+1555"))), "Sam");
        assert_eq!(caller(&call(Some(" "), Some("+1555"))), "+1555");
        assert_eq!(caller(&call(None, None)), "Unknown caller");
    }

    #[test]
    fn call_log_and_contacts_view_matches_numbers_and_formats_json() {
        use nectarlink_core::ContactNumber;

        page_state(|s| {
            *s = PageState {
                log_status: Status::Ready,
                contacts_status: Status::Ready,
                log: vec![
                    CallLogEntry {
                        id: "10".into(),
                        number: "+1 (555) 010-1001".into(),
                        name: None,
                        photo: None,
                        direction: "missed".into(),
                        date: 1700000000000,
                        duration: 0,
                    },
                    CallLogEntry {
                        id: "9".into(),
                        number: "+15550109999".into(),
                        name: Some("Explicit Name".into()),
                        photo: None,
                        direction: "outgoing".into(),
                        date: 1699990000000,
                        duration: 95,
                    },
                ],
                contacts: vec![Contact {
                    id: "c1".into(),
                    name: "Alice Rivera".into(),
                    numbers: vec![ContactNumber {
                        number: "555-010-1001".into(),
                        label: Some("Mobile".into()),
                    }],
                    starred: true,
                    photo: None,
                }],
                ..PageState::default()
            };
        });

        let v = view();
        assert_eq!(v.log_status, Status::Ready);
        assert_eq!(v.contacts_status, Status::Ready);
        let log = v.call_log.as_array().unwrap();
        assert_eq!(log.len(), 2);
        // Matched to Alice Rivera by trailing digits!
        assert_eq!(log[0]["name"], "Alice Rivera");
        assert_eq!(log[0]["direction"], "missed");
        assert_eq!(log[1]["name"], "Explicit Name");
        assert_eq!(log[1]["duration"], 95);

        let contacts = v.contacts.as_array().unwrap();
        assert_eq!(contacts.len(), 1);
        assert_eq!(contacts[0]["name"], "Alice Rivera");
        assert_eq!(contacts[0]["starred"], true);
        assert_eq!(contacts[0]["numbers"][0]["label"], "Mobile");

        assert_eq!(dial_problem(&Error::Denied), "Calls are turned off for this phone.");
        assert_eq!(dial_problem(&Error::Offline), "The phone isn't connected.");
    }

    #[test]
    fn the_sim_is_the_picked_one_then_the_phones_default_then_the_first() {
        use nectarlink_core::CallSim;
        let sim = |id: &str| CallSim { id: id.into(), label: format!("SIM {id}") };
        let two = CallSims { sims: vec![sim("1"), sim("2")], default: None };
        assert_eq!(sim_from(&two, None).as_deref(), Some("1"));
        assert_eq!(sim_from(&two, Some("2")).as_deref(), Some("2"));
        // A SIM taken out since: the next best.
        assert_eq!(sim_from(&two, Some("9")).as_deref(), Some("1"));
        let with_default = CallSims { default: Some("2".into()), ..two.clone() };
        assert_eq!(sim_from(&with_default, None).as_deref(), Some("2"));
        assert_eq!(sim_from(&with_default, Some("1")).as_deref(), Some("1"));
        // One SIM, or none listed: nothing to pick, the phone decides.
        assert_eq!(sim_from(&CallSims { sims: vec![sim("1")], default: None }, Some("1")), None);
        assert_eq!(sim_from(&CallSims::default(), None), None);
    }

    #[test]
    fn sim_choices_round_trip_through_their_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("call-sims.json");
        let phone = DeviceId([3; 32]);
        save_chosen(&path, &HashMap::from([(phone, "2".to_owned())])).unwrap();
        assert_eq!(load_chosen(&path).get(&phone).map(String::as_str), Some("2"));
        assert!(load_chosen(&dir.path().join("missing.json")).is_empty());
    }
}
