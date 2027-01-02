// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

/// The ringing call shown per phone, to show it again (silenced) or take it
/// away when it stops ringing.
static RINGING: Mutex<Option<HashMap<DeviceId, CallState>>> = Mutex::new(None);

pub(super) fn ringing<T>(f: impl FnOnce(&mut HashMap<DeviceId, CallState>) -> T) -> T {
    f(RINGING.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default())
}

/// The call in progress per phone (answered, or held).
pub(super) static IN_PROGRESS: Mutex<Option<HashMap<DeviceId, CallState>>> = Mutex::new(None);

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

/// Whether an iPhone's call that is shown came over Bluetooth.
fn has_call_over_bluetooth(device: DeviceId) -> bool {
    use nectarlink_core::iphone_bridge::{CALL_PREFIX, HANDS_FREE_PREFIX};
    let is = |c: &CallState| c.id.starts_with(CALL_PREFIX) || c.id.starts_with(HANDS_FREE_PREFIX);
    ringing(|r| r.get(&device).is_some_and(is)) || in_progress(|c| c.get(&device).is_some_and(is))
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
        s.matrices.get(&device).and_then(|m| m.state("calls.control")).is_some_and(|state| works(&state))
    })
}

/// Whether the PC can ask a phone to dial a number.
pub fn can_dial(device: DeviceId) -> bool {
    core_host::host().hub.read(|s| {
        s.matrices.get(&device).and_then(|m| m.state("calls.dial")).is_some_and(|state| works(&state))
    })
}

/// Whether a feature can be used, with whatever limits.
fn works(state: &FeatureState) -> bool {
    matches!(state, FeatureState::Available | FeatureState::Partial { .. })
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

/// Whether `n` is the phone's own app showing a call that rings or goes on: it
/// runs a clock, or Android 16 shows it as a live update. A missed call, a
/// voicemail or a download of one is neither.
pub fn is_phone_call_notification(n: &nectarlink_core::Notification) -> bool {
    is_dialer_app(&n.app)
        && n.live.as_ref().is_some_and(|live| {
            live.progress.is_none() && live.max.is_none() && !live.indeterminate && !live.countdown
        })
}

/// Whether NectarLink shows `device`'s phone call itself, with its buttons: the
/// phone app's notification of the same call ([`is_phone_call_notification`])
/// needs no pop-up then (#1857).
pub fn shows_phone_call(device: DeviceId) -> bool {
    let shown = notified(|n| n.get(&device).cloned());
    shown_here(
        ringing(|r| r.get(&device).cloned()).as_ref(),
        in_progress(|c| c.get(&device).cloned()).as_ref(),
        shown.as_deref(),
    )
}

/// `shown`: the call in progress that got its notification. One this PC can't
/// control gets none, and then the phone app's is the only one.
pub(super) fn shown_here(
    ringing: Option<&CallState>,
    in_progress: Option<&CallState>,
    shown: Option<&str>,
) -> bool {
    // A call in another app says nothing about the phone app's.
    ringing.is_some_and(|c| c.app.is_none())
        || in_progress.is_some_and(|c| c.app.is_none() && shown == Some(c.id.as_str()))
}

/// Whether `device`'s call log can be shown here.
pub fn log_available(device: DeviceId) -> bool {
    // An iPhone's, over Bluetooth, has its limits.
    core_host::host().hub.read(|s| {
        s.matrices.get(&device).and_then(|m| m.state("calls.log")).is_some_and(|state| works(&state))
    })
}

/// Whether `device`'s contacts can be shown here.
pub fn contacts_available(device: DeviceId) -> bool {
    core_host::host().hub.read(|s| {
        s.matrices.get(&device).and_then(|m| m.state("contacts.read")) == Some(FeatureState::Available)
    })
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

pub(super) fn key(device: DeviceId, call: &str) -> String {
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
            // The phone doesn't say which calls came while it was away; on another path for
            // the same connection nothing was missed.
            if core_host::link_is_news(device)
                || page_state(|s| !matches!(s.log_status, Status::Ready | Status::Loading))
            {
                load_call_log(None);
            }
            if page_state(|s| !matches!(s.contacts_status, Status::Ready | Status::Loading)) {
                load_contacts();
            }
        }
        // A phone that's gone can't be answered (or hung up) from here. An iPhone
        // still can: its calls come over Bluetooth, whatever its app does.
        NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } } => {
            if !has_call_over_bluetooth(*device) {
                stop_ringing(*device);
                // A picked voice chat can't go on without the phone either.
                crate::call_audio::gone(*device);
                finish(*device);
                note_call_ended(*device, None);
            }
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
            crate::call_audio::gone(*device);
            finish(*device);
            note_call_ended(*device, None);
            forget_page_data(*device);
        }
        // A call can arrive before what the phone can do with it: once the
        // PC may end it, its notification shows.
        NodeEvent::Capabilities(matrix) => {
            if matrix.state("calls.control").is_some_and(|state| works(&state))
                && let Some(call) = active(matrix.device)
                && notified(|n| n.get(&matrix.device) != Some(&call.id))
            {
                show_in_progress(matrix.device, &call);
            }
            if Some(matrix.device) == page_device {
                if matrix.state("calls.log").is_some_and(|state| works(&state))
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

pub(super) fn changed(device: DeviceId, call: &CallState) {
    match call.state.as_str() {
        "ringing" | "active" => note_call_ongoing(device, call),
        "ended" => crate::call_audio::call_over(device, &call.id),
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
    } else if in_progress(|c| is_call(c, device, &call.id)) {
        // Over, or ringing again. Another call of the phone's, in an app or its own, goes on.
        crate::call_audio::call_over(device, &call.id);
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
            stop_ringing_call(device, &call.id);
            if !dnd_keeps_quiet(device, call) {
                show_missed(device, call);
            }
            crate::badges::missed_call(device);
        }
        // Answered (here or on the phone) or over.
        _ => stop_ringing_call(device, &call.id),
    }
    if call.state == "ended" {
        note_call_ended(device, Some(&call.id));
    }
}

/// Whether the call noted for `device` is `id`.
pub(super) fn is_call(noted: &HashMap<DeviceId, CallState>, device: DeviceId, id: &str) -> bool {
    noted.get(&device).is_some_and(|c| c.id == id)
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

pub(super) fn quiet_for_dnd(follow_dnd: bool, phone_dnd: bool, quiet: Option<bool>) -> bool {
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
pub(super) fn local_since(kept: Option<Option<i64>>, phone: Option<i64>, now: i64) -> Option<i64> {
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
pub(super) fn finish(device: DeviceId) {
    notified(|n| n.remove(&device));
    if let Some(call) = in_progress(|c| c.remove(&device)) {
        toast::remove(TOAST_GROUP, &format!("{ACTIVE}{}", key(device, &call.id)));
        core_host::host().hub.changed(Changes::CALLS);
    }
}

/// Whether a ringing call `now` rings silenced: the phone says its ringer
/// stopped (its volume key, or a PC's Silence), or this PC silenced the same
/// call before (the phone may report it again as it learns more).
pub(super) fn ring_silenced(previous: Option<&CallState>, now: &CallState) -> bool {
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

/// Takes away the ringing call `id`: another one that rings goes on ringing.
fn stop_ringing_call(device: DeviceId, id: &str) {
    if ringing(|r| is_call(r, device, id)) {
        stop_ringing(device);
    }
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
pub(super) fn caller(call: &CallState) -> String {
    caller_name(call)
        .or_else(|| call.number.clone().filter(|n| !n.trim().is_empty()))
        .unwrap_or_else(|| tr!("Calls", "Unknown caller"))
}

pub(super) fn phone_name(device: DeviceId) -> String {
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
    crate::notifications::phone_call_shown(device);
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
    crate::notifications::phone_call_shown(device);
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

/// The call answered from this PC, until the phone says it's active: its
/// sound then moves here on its own (`call_audio`).
static ANSWERED_HERE: Mutex<Option<(DeviceId, String)>> = Mutex::new(None);

/// When this PC last asked a phone to dial: the next outgoing call there
/// within [`DIALED_HERE_FOR`] has its sound moved here on its own.
pub(super) static DIALED_HERE: Mutex<Option<(DeviceId, std::time::Instant)>> = Mutex::new(None);

/// How long a dial from here waits for its call (the phone may open its
/// dialer for a tap first).
const DIALED_HERE_FOR: std::time::Duration = std::time::Duration::from_secs(60);

fn note_answered_here(device: DeviceId, call: &str, command: CallCommand) {
    // An app call's sound doesn't move here on its own: the user asks for it.
    if command == CallCommand::Answer && !is_app_call(call) {
        *ANSWERED_HERE.lock().unwrap_or_else(|e| e.into_inner()) = Some((device, call.to_owned()));
    }
}

/// The phone clearly didn't answer the call. After a timeout or a lost
/// connection it may have.
pub(super) fn answer_refused(error: &Error) -> bool {
    matches!(error, Error::Denied | Error::Unsupported | Error::Declined | Error::NotFound)
}

/// The phone refused to answer `call` from here: answered on the phone after
/// all, its sound stays there.
fn forget_answered_here(device: DeviceId, call: &str, command: CallCommand, error: &Error) {
    if command == CallCommand::Answer && answer_refused(error) {
        ANSWERED_HERE.lock().unwrap_or_else(|e| e.into_inner()).take_if(|(d, id)| *d == device && id == call);
    }
}

/// Asks a phone to do something with its call; problems are shown.
pub fn command(device: DeviceId, call: String, command: CallCommand) {
    note_answered_here(device, &call, command);
    let Some(node) = core_host::node() else { return };
    core_host::spawn(async move {
        if let Err(e) = node.call_command(device, call.clone(), command).await {
            forget_answered_here(device, &call, command, &e);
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

pub(super) fn caller_photo_in(dir: &Path, device: DeviceId, call: &CallState) -> Option<PathBuf> {
    // Telecom can switch the active caller without ending this call ID.
    let caller = format!("{} {}", key(device, &call.id), call.number.as_deref().unwrap_or_default());
    let path = dir.join(format!("call-{:016x}.jpg", crate::photos::fingerprint(&caller)));
    let Some(photo) = call.photo.as_deref().filter(|p| crate::icons::is_picture(p)) else {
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
            Err(e) => {
                forget_answered_here(device, &call, command, &e);
                show_command_error(command, e);
            }
        }
    });
}
