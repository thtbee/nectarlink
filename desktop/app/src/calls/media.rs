// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

/// What PC media does during phone calls (#1090): a [`CallMedia`], by its
/// place in `CallMedia::ALL`.
static CALL_MEDIA: AtomicU8 = AtomicU8::new(CallMedia::Pause as u8);
/// PC media is left alone while a call rings that the phone keeps quiet.
pub(super) static CALL_MEDIA_SKIP_QUIET: AtomicBool = AtomicBool::new(true);

/// The settings changed: they count from the next call. One going on keeps
/// what was done for it, and gets it undone when it ends.
pub fn set_call_media(media: &str, skip_quiet: bool) {
    CALL_MEDIA.store(CallMedia::parse(media) as u8, Ordering::Relaxed);
    CALL_MEDIA_SKIP_QUIET.store(skip_quiet, Ordering::Relaxed);
}

pub(super) fn call_media() -> CallMedia {
    CallMedia::ALL.get(usize::from(CALL_MEDIA.load(Ordering::Relaxed))).copied().unwrap_or(CallMedia::Pause)
}

/// Phones that currently have a ringing or active call, for media
/// auto-pause/resume, and whether PC media was seen to for that call.
static ONGOING_CALLS: Mutex<Option<OngoingCalls>> = Mutex::new(None);

fn ongoing_calls<T>(f: impl FnOnce(&mut OngoingCalls) -> T) -> T {
    f(ONGOING_CALLS.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default())
}

/// The phones with a call ringing or going on, and whether PC media was seen
/// to for each one's call.
#[derive(Default)]
pub(crate) struct OngoingCalls(HashMap<DeviceId, bool>);

impl OngoingCalls {
    /// `device`'s call rings or goes on: what to do with PC media now, if
    /// anything (see [`media_for_call`]).
    pub(crate) fn ongoing(
        &mut self,
        device: DeviceId,
        media: CallMedia,
        skip_quiet: bool,
        quiet_ringing: bool,
    ) -> Option<CallMedia> {
        let handled = self.0.entry(device).or_insert(false);
        let (now, handled_after) = media_for_call(*handled, media, skip_quiet, quiet_ringing);
        *handled = handled_after;
        now
    }

    /// `device`'s call ended, or the phone went: whether that was the last
    /// call, so what the calls did to PC media is undone.
    pub(crate) fn ended(&mut self, device: DeviceId) -> bool {
        self.0.remove(&device).is_some() && self.0.is_empty()
    }
}

pub(super) fn note_call_ongoing(device: DeviceId, call: &CallState) {
    let media = crate::media_interruptions::effective(call_media(), !cfg!(target_os = "macos"));
    let skip_quiet = CALL_MEDIA_SKIP_QUIET.load(Ordering::Relaxed);
    let quiet_ringing = media != CallMedia::Nothing
        && skip_quiet
        && call.state == "ringing"
        && call.incoming
        && phone_keeps_quiet(device, call);
    ongoing_calls(|c| {
        let now = c.ongoing(device, media, skip_quiet, quiet_ringing);
        crate::media_interruptions::call_ongoing(now);
    });
}

/// What a call's update does to this PC's media (#1090): what to do now, if
/// anything, and whether the call counts as seen to from then on. A call is
/// seen to once: a later update (answered, muted) mustn't pause music the
/// user started again during the call. A call the phone keeps quiet
/// (`quiet_ringing`) leaves the media alone while it rings, unless asked
/// otherwise, and is seen to once it's answered.
pub(crate) fn media_for_call(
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

pub(super) fn rings_quietly(quiet: Option<bool>, phone_dnd: bool, ringer: Option<&str>) -> bool {
    quiet_for_dnd(true, phone_dnd, quiet)
        || matches!(ringer, Some(ringer_modes::VIBRATE | ringer_modes::SILENT))
}

/// The call's sound moved to this PC (Windows and macOS), or its Bluetooth
/// audio did (Linux): the call has to be heard, so a volume lowered for it
/// comes back, and the media pauses instead of playing over the call.
pub fn call_sound_here() {
    crate::media_interruptions::call_sound_here();
}

pub(super) fn note_call_ended(device: DeviceId) {
    let all_done = ongoing_calls(|c| {
        let all_done = c.ended(device);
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

pub(super) fn refresh_hfp_cache_async(device: Option<DeviceId>) {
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
