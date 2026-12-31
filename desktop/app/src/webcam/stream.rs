// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

/// What the phone was asked for and must be told to stop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum RemoteStop {
    Camera(DeviceId),
    /// The screen share the webcam asked for itself (no mirror window).
    Screen(DeviceId),
}

impl RemoteStop {
    pub(super) async fn send(self, node: &nectarlink_core::Node) {
        self.send_for(node, self.run(node)).await;
    }

    /// The number of the screen share that's on now. What's asked for next as session 0, a mirror
    /// window's screen say, isn't what this stops.
    fn run(self, node: &nectarlink_core::Node) -> Option<u64> {
        match self {
            RemoteStop::Camera(_) => None,
            RemoteStop::Screen(device) => node.mirror_run(device, MIRROR_SCREEN),
        }
    }

    async fn send_for(self, node: &nectarlink_core::Node, run: Option<u64>) {
        match self {
            RemoteStop::Camera(device) => node.webcam_stop(device).await,
            RemoteStop::Screen(device) => node.mirror_stop_run(device, MIRROR_SCREEN, run).await,
        }
    }
}

/// Ends the session in `s` (back to idle) and returns what still has to be
/// stopped: the phone's side and a local source's worker.
pub(super) fn take_active(s: &mut State) -> (Option<RemoteStop>, Option<Arc<StopSignal>>) {
    let remote = match s.phase {
        Phase::Asking { source: Source::Camera, device: Some(device) }
        | Phase::Streaming { source: Source::Camera, device: Some(device), .. } => {
            Some(RemoteStop::Camera(device))
        }
        Phase::Asking { source: Source::PhoneScreen, device: Some(device) }
        | Phase::Streaming { source: Source::PhoneScreen, device: Some(device), .. }
            if s.owns_mirror =>
        {
            Some(RemoteStop::Screen(device))
        }
        _ => None,
    };
    s.phase = Phase::Idle;
    s.owns_mirror = false;
    sync_mirror_tap(s);
    (remote, take_local(s))
}

/// The local source's worker, to be stopped. It ends a moment later, and what the webcam does by
/// then isn't its to change ([`local_over`]).
fn take_local(s: &mut State) -> Option<Arc<StopSignal>> {
    s.local_gen = 0;
    s.local_stop.take()
}

/// The local source's worker with the number `gen_id` ended with `result`. Whether the webcam
/// was still its own, and is off now.
pub(super) fn local_over(s: &mut State, gen_id: u64, stopped: bool, result: Result<(), String>) -> bool {
    if s.local_gen != gen_id {
        return false;
    }
    s.local_stop = None;
    s.phase = match result {
        Err(reason) if !stopped => Phase::Ended { reason },
        _ => Phase::Idle,
    };
    sync_mirror_tap(s);
    true
}

/// Tells the phone to stop, on its own (nothing waits for it).
pub(super) fn spawn_remote_stop(remote: Option<RemoteStop>) {
    if let (Some(remote), Some(node)) = (remote, core_host::node()) {
        let run = remote.run(&node);
        core_host::spawn(async move { remote.send_for(&node, run).await });
    }
}

/// Starts the webcam using the currently selected source (for phone sources,
/// targeting `device` or [`selected_phone`]). Started for a named phone (its
/// Home card, the camera window, the command palette or the local API) while
/// a PC source is chosen, it uses that phone's camera.
pub fn start(device: Option<DeviceId>) {
    #[cfg(windows)]
    auto_start::started_by_hand();
    start_source(device, false);
}

/// [`start`], for the user or, with `by_itself`, for an app that opened the virtual camera.
pub(super) fn start_source(device: Option<DeviceId>, by_itself: bool) {
    let source = match effective_source() {
        chosen if device.is_some() && !chosen.uses_phone() => Source::Camera,
        chosen => chosen,
    };
    let target = if source.uses_phone() { device.or_else(selected_phone) } else { None };
    // Already running from there: the camera asks again with the current
    // options, as it always did; the phone's screen keeps going.
    let running = target.is_some()
        && state(|s| {
            matches!(
                s.phase,
                Phase::Asking { source: src, device: d } | Phase::Streaming { source: src, device: d, .. }
                    if src == source && d == target
            )
        });
    if running {
        if source == Source::Camera {
            start_phone_camera(target, None, by_itself);
        }
        return;
    }
    let (remote, local) = state(take_active);
    if let Some(sig) = local {
        sig.stop();
    }
    match source {
        // The phone hears the old stop before the new start.
        Source::Camera => start_phone_camera(target, remote, by_itself),
        Source::PhoneScreen => start_phone_screen(target, remote),
        Source::VideoFile => {
            spawn_remote_stop(remote);
            // Never chosen off Windows: `Source::resolve` falls back to the camera.
            #[cfg(windows)]
            start_video_file();
        }
        Source::PcWindow => {
            spawn_remote_stop(remote);
            start_pc_window();
        }
    }
}

/// Counts asks for a phone's camera or screen, so a timeout only ends the ask it was set for.
static ASKS: AtomicU64 = AtomicU64::new(0);
/// A phone shows the request for two minutes. One before 0.1.7 doesn't say when it's over.
const ASK_TIMEOUT: Duration = Duration::from_secs(130);

fn start_phone_camera(device: Option<DeviceId>, before: Option<RemoteStop>, by_itself: bool) {
    let Some(device) = device else {
        spawn_remote_stop(before);
        return;
    };
    set_selected_phone(device);
    let already_on = state(|s| {
        let on = matches!(s.phase, Phase::Streaming { source: Source::Camera, device: Some(d), .. } if d == device);
        s.phase = Phase::Asking { source: Source::Camera, device: Some(device) };
        s.asked_by_itself = by_itself;
        s.owns_mirror = false;
        sync_mirror_tap(s);
        on
    });
    let ask = ASKS.fetch_add(1, Ordering::Relaxed) + 1;
    // Apps see that it's starting. A stream that only changes size keeps its picture.
    if !already_on {
        refresh_idle_frame();
    }
    core_host::host().hub.changed(Changes::WEBCAM);

    let Some(node) = core_host::node() else { return };
    let options = current_webcam_start();
    core_host::spawn(async move {
        if let Some(stop) = before {
            stop.send(&node).await;
        }
        if let Err(e) = node.webcam_start(device, options).await {
            let reason = match e {
                Error::Denied => tr!("Webcam", "Webcam is turned off for this phone."),
                Error::Unsupported if crate::bridge::app::on_bluetooth(device) => {
                    crate::bridge::app::needs_network()
                }
                Error::Unsupported => tr!("Webcam", "Update NectarLink on the phone to use it as a webcam."),
                Error::Offline | Error::NotPaired => tr!("Webcam", "The phone isn't connected."),
                e => describe(&e),
            };
            state(|s| {
                if matches!(s.phase, Phase::Asking { source: Source::Camera, device: Some(d) } if d == device)
                {
                    s.phase = Phase::Ended { reason };
                    sync_mirror_tap(s);
                }
            });
            refresh_idle_frame();
            core_host::host().hub.changed(Changes::WEBCAM);
            return;
        }
        // Already streaming, it only changes camera or size and there's nothing to answer.
        if already_on {
            return;
        }
        give_up_unanswered(ask, Source::Camera, device).await;
    });
}

/// Ends the ask for `device`'s `source` once nobody can answer it any more, if it
/// still waits. A screen that a mirror window asks for by now is that window's.
async fn give_up_unanswered(ask: u64, source: Source, device: DeviceId) {
    tokio::time::sleep(ASK_TIMEOUT).await;
    let gave_up = state(|s| {
        let waiting = ASKS.load(Ordering::Relaxed) == ask && asks_for(s, source, device);
        if waiting {
            s.phase = Phase::Ended { reason: describe(&Error::Timeout) };
            s.owns_mirror = false;
            sync_mirror_tap(s);
        }
        waiting
    });
    if gave_up {
        refresh_idle_frame();
        core_host::host().hub.changed(Changes::WEBCAM);
    }
}

/// Whether the webcam in `s` waits for `device`'s camera, or for a share of its screen of its own.
pub(super) fn asks_for(s: &State, source: Source, device: DeviceId) -> bool {
    s.phase == (Phase::Asking { source, device: Some(device) })
        && (source != Source::PhoneScreen || s.owns_mirror)
}

fn start_phone_screen(device: Option<DeviceId>, before: Option<RemoteStop>) {
    let Some(device) = device else {
        spawn_remote_stop(before);
        return;
    };
    set_selected_phone(device);
    if !phone_screen_supported_for(Some(device)) {
        spawn_remote_stop(before);
        state(|s| {
            s.phase =
                Phase::Ended { reason: tr!("Webcam", "Turn on Screen mirroring and Webcam for this phone.") };
            sync_mirror_tap(s);
        });
        refresh_idle_frame();
        core_host::host().hub.changed(Changes::WEBCAM);
        return;
    }

    // Reuse an already-open mirror window for this phone's screen instead of
    // starting a second stream or prompting the phone again.
    if crate::mirror::is_showing_screen(device) {
        spawn_remote_stop(before);
        state(|s| {
            s.phase = Phase::Asking { source: Source::PhoneScreen, device: Some(device) };
            s.owns_mirror = false;
            sync_mirror_tap(s);
        });
        if let Some((w, h, bgrx)) = crate::mirror::latest_screen_frame(device) {
            feed_mirror_frame(device, w, h, 30, 0, &bgrx);
        } else {
            core_host::host().hub.changed(Changes::WEBCAM);
        }
        return;
    }

    state(|s| {
        s.phase = Phase::Asking { source: Source::PhoneScreen, device: Some(device) };
        s.owns_mirror = true;
        sync_mirror_tap(s);
    });
    let ask = ASKS.fetch_add(1, Ordering::Relaxed) + 1;
    core_host::host().hub.changed(Changes::WEBCAM);

    let Some(node) = core_host::node() else { return };
    // Numbered before anything waits, so a stop clicked meanwhile is for this one. What was on
    // before keeps its own number.
    let before = before.map(|stop| (stop, stop.run(&node)));
    let mut options = current_phone_screen_start();
    options.run = node.mirror_new_run(device, MIRROR_SCREEN);
    // The phone's sound on its own shares the same session: it ends first (#893).
    let sound_stop = crate::phone_sound::stop_before_screen(device);
    core_host::spawn(async move {
        if let Some((stop, run)) = before {
            stop.send_for(&node, run).await;
        }
        if let Some(stop) = sound_stop {
            stop.await;
        }
        // Stopped while that took a moment: the phone needn't ask for a webcam that's off.
        if ASKS.load(Ordering::Relaxed) != ask || !state(|s| asks_for(s, Source::PhoneScreen, device)) {
            return;
        }
        if let Err(e) = node.mirror_start(device, options).await {
            let reason = match e {
                Error::Denied => tr!("Webcam", "Screen mirroring is turned off for this phone."),
                Error::PhoneAway => tr!(
                    "Webcam",
                    "%1 is away from this PC. Bring it closer to use its screen.",
                    phone_name_for(Some(device))
                ),
                Error::Unsupported if crate::bridge::app::on_bluetooth(device) => {
                    crate::bridge::app::needs_network()
                }
                Error::Unsupported => {
                    tr!("Webcam", "This phone can't share its screen. Update NectarLink on the phone.")
                }
                Error::Offline | Error::NotPaired => tr!("Webcam", "The phone isn't connected."),
                e => crate::mirror::screen_problem(&e, &phone_name_for(Some(device))),
            };
            state(|s| {
                if matches!(
                    s.phase,
                    Phase::Asking { source: Source::PhoneScreen, device: Some(d) } if d == device
                ) {
                    s.phase = Phase::Ended { reason };
                    s.owns_mirror = false;
                    sync_mirror_tap(s);
                }
            });
            refresh_idle_frame();
            core_host::host().hub.changed(Changes::WEBCAM);
            return;
        }
        give_up_unanswered(ask, Source::PhoneScreen, device).await;
    });
}

/// Where a local source's worker hands each frame: `(width, height, fps, time_us, bgrx)`.
type FrameSink = Box<dyn FnMut(u32, u32, u32, u64, &[u8])>;

fn start_local_worker<F>(source: Source, label: String, worker: F)
where
    F: FnOnce(Arc<StopSignal>, FrameSink) -> Result<(), String> + Send + 'static,
{
    let stop = StopSignal::new();
    let gen_id = NEXT_LOCAL_GEN.fetch_add(1, Ordering::Relaxed);
    state(|s| {
        s.phase = Phase::Asking { source, device: None };
        s.owns_mirror = false;
        s.local_stop = Some(stop.clone());
        s.local_gen = gen_id;
        sync_mirror_tap(s);
    });
    core_host::host().hub.changed(Changes::WEBCAM);

    let spawned = std::thread::Builder::new().name("webcam-source".into()).spawn(move || {
        let mut last_size = (0u32, 0u32, 0u32);
        let label_for_cb = label.clone();
        let cb: FrameSink = Box::new(move |w: u32, h: u32, fps: u32, time_us: u64, bgrx: &[u8]| {
            if (w, h, fps) != last_size {
                last_size = (w, h, fps);
                let updated = state(|s| {
                    if s.local_gen == gen_id {
                        s.phase = Phase::Streaming { source, device: None, width: w, height: h, fps };
                        true
                    } else {
                        false
                    }
                });
                if updated {
                    core_host::host().hub.changed(Changes::WEBCAM);
                }
            }
            publish_bgrx_frame(&label_for_cb, w, h, time_us, bgrx);
        });
        let result = worker(stop.clone(), cb);
        let changed = state(|s| local_over(s, gen_id, stop.is_stopped(), result));
        // Its last picture can have come after it was stopped.
        refresh_idle_frame();
        if changed {
            core_host::host().hub.changed(Changes::WEBCAM);
        }
    });

    if let Err(e) = spawned {
        tracing::error!(error = %e, "couldn't start webcam source thread");
        state(|s| {
            if s.local_gen == gen_id {
                s.local_stop = None;
                s.phase = Phase::Ended { reason: tr!("Webcam", "Couldn't start that webcam source.") };
                sync_mirror_tap(s);
            }
        });
        refresh_idle_frame();
        core_host::host().hub.changed(Changes::WEBCAM);
    }
}

#[cfg(windows)]
fn start_video_file() {
    let Some(path_str) = video_file() else {
        state(|s| {
            s.phase =
                Phase::Ended { reason: tr!("Webcam", "Choose a video file before starting the webcam.") };
        });
        refresh_idle_frame();
        core_host::host().hub.changed(Changes::WEBCAM);
        return;
    };
    let path = PathBuf::from(&path_str);
    let label = video_file_name();
    start_local_worker(Source::VideoFile, label, move |stop, mut on_frame| {
        webcam_sources::run_video_file(&path, &stop, current_target_dims, |w, h, fps, ts, bgrx| {
            on_frame(w, h, fps, ts, bgrx);
        })
    });
}

fn start_pc_window() {
    let id = pc_window_id();
    if id.is_empty() {
        state(|s| {
            s.phase = Phase::Ended { reason: tr!("Webcam", "Choose a window before starting the webcam.") };
        });
        refresh_idle_frame();
        core_host::host().hub.changed(Changes::WEBCAM);
        return;
    }
    let label = pc_window_title();
    start_local_worker(Source::PcWindow, label, move |stop, mut on_frame| {
        webcam_sources::run_pc_window(&id, &stop, current_target_dims, |w, h, fps, ts, bgrx| {
            on_frame(w, h, fps, ts, bgrx);
        })
    });
}

/// Stops the active or pending webcam stream.
pub fn stop() {
    #[cfg(windows)]
    auto_start::by_hand();
    stop_source();
}

/// [`stop`], for the user or because no app has the virtual camera open.
pub(super) fn stop_source() {
    let (remote, local) = state(take_active);
    if let Some(sig) = local {
        sig.stop();
    }
    spawn_remote_stop(remote);
    refresh_idle_frame();
    core_host::host().hub.changed(Changes::WEBCAM);
}

/// Whether another phone than `device` is the webcam now, or its user was asked for it.
/// It stays that until the user picks another one here. A phone that was only asked because
/// an app opened the camera gives way: nobody picked it, and it may lie in another room.
pub(super) fn another_phone_is_on(s: &State, device: DeviceId) -> bool {
    match s.phase {
        Phase::Asking { source: Source::Camera, device: Some(d) } => d != device && !s.asked_by_itself,
        Phase::Asking { device: Some(d), .. } | Phase::Streaming { device: Some(d), .. } => d != device,
        _ => false,
    }
}

/// Goes from the phone that's the webcam now to `device`'s camera: the user said so.
pub fn switch_to(device: DeviceId) {
    #[cfg(windows)]
    auto_start::by_hand();
    let (remote, local) = state(take_active);
    if let Some(sig) = local {
        sig.stop();
    }
    start_phone_camera(Some(device), remote, false);
}

/// `device`'s camera stream started: a local source's worker or the webcam's
/// own share of the phone's screen ends, so only one feeds the camera, and so does
/// the request on another phone that gives way. Any other phone's never comes to this
/// ([`another_phone_is_on`]).
pub(super) fn yield_to_camera(
    s: &mut State,
    device: DeviceId,
) -> (Option<RemoteStop>, Option<Arc<StopSignal>>) {
    let other = match s.phase {
        Phase::Asking { source: Source::Camera, device: Some(d) } if d != device => {
            Some(RemoteStop::Camera(d))
        }
        Phase::Asking { source: Source::PhoneScreen, device: Some(d) }
        | Phase::Streaming { source: Source::PhoneScreen, device: Some(d), .. }
            if s.owns_mirror =>
        {
            Some(RemoteStop::Screen(d))
        }
        _ => None,
    };
    s.owns_mirror = false;
    (other, take_local(s))
}

/// Stops what [`yield_to_camera`] ended on a phone.
pub(super) fn spawn_yielded(before: Option<RemoteStop>) {
    // Somebody started this phone's camera in place of the one an app asked for: it's
    // theirs, and doesn't stop with that app.
    #[cfg(windows)]
    if matches!(before, Some(RemoteStop::Camera(_))) {
        auto_start::by_hand();
    }
    spawn_remote_stop(before);
}

/// `device`'s video from `source` can't be decoded here: the session ends with
/// `reason`. What the phone has to be told to stop, also when it only just
/// started and `s` doesn't say so yet.
pub(super) fn end_undecodable(
    s: &mut State,
    device: DeviceId,
    source: Source,
    reason: String,
) -> Option<RemoteStop> {
    let ours = matches!(
        s.phase,
        Phase::Asking { source: cur, device: Some(d) } | Phase::Streaming { source: cur, device: Some(d), .. }
            if cur == source && d == device
    );
    // A share of the screen a mirror window took over is that window's.
    if ours && (source == Source::Camera || s.owns_mirror) {
        let (remote, _) = take_active(s);
        s.phase = Phase::Ended { reason };
        return remote;
    }
    (source == Source::Camera).then_some(RemoteStop::Camera(device))
}

/// Whether the phone's camera ends by `event` only because its connection went. The end of its
/// stream and that of the connection come in either order.
#[cfg_attr(not(windows), allow(dead_code))]
pub(super) fn goes_with_the_connection(phase: &Phase, event: &NodeEvent) -> bool {
    let (Phase::Asking { source: Source::Camera, device: Some(ours) }
    | Phase::Streaming { source: Source::Camera, device: Some(ours), .. }) = phase
    else {
        return false;
    };
    matches!(event, NodeEvent::LinkChanged { device, link: nectarlink_core::LinkState::Offline { .. } }
        | NodeEvent::Webcam { device, on: false, lost: true } if device == ours)
}

pub fn on_event(event: &NodeEvent) {
    // Before the webcam is off, so it isn't taken for one that was stopped.
    #[cfg(windows)]
    if goes_with_the_connection(&phase(), event) {
        auto_start::lost();
    }
    match event {
        NodeEvent::Webcam { device, on: true, .. } => {
            let yielded = state(|s| {
                // Its sink stops it.
                if another_phone_is_on(s, *device) {
                    return None;
                }
                s.preferred_phone = Some(*device);
                let yielded = yield_to_camera(s, *device);
                if !matches!(
                    s.phase,
                    Phase::Streaming { source: Source::Camera, device: Some(d), .. } if d == *device
                ) {
                    s.phase = Phase::Streaming {
                        source: Source::Camera,
                        device: Some(*device),
                        width: 1280,
                        height: 720,
                        fps: 30,
                    };
                }
                sync_mirror_tap(s);
                Some(yielded)
            });
            let Some((before, local_stop)) = yielded else { return };
            if let Some(sig) = local_stop {
                sig.stop();
            }
            spawn_yielded(before);
            core_host::host().hub.changed(Changes::WEBCAM);
        }
        NodeEvent::Webcam { device, on: false, .. } => {
            let changed = state(|s| {
                if matches!(
                    s.phase,
                    Phase::Asking { source: Source::Camera, device: Some(d) }
                        | Phase::Streaming { source: Source::Camera, device: Some(d), .. }
                        if d == *device
                ) {
                    s.phase = Phase::Idle;
                    sync_mirror_tap(s);
                    true
                } else {
                    false
                }
            });
            if changed {
                refresh_idle_frame();
                core_host::host().hub.changed(Changes::WEBCAM);
            }
        }
        // The phone stopped sharing its screen, or never started (its user
        // said no). A share the webcam asked for ends with it; one it took
        // from a mirror window ends once that window has (not while the
        // window is asking again, as after a restart).
        NodeEvent::Mirroring { device, session, on: false } if *session == MIRROR_SCREEN => {
            let window_open = crate::mirror::is_showing_screen(*device);
            let changed = state(|s| {
                let ends = matches!(
                    s.phase,
                    Phase::Asking { source: Source::PhoneScreen, device: Some(d) }
                        | Phase::Streaming { source: Source::PhoneScreen, device: Some(d), .. }
                        if d == *device
                ) && (s.owns_mirror || !window_open);
                if ends {
                    s.phase = Phase::Idle;
                    s.owns_mirror = false;
                    sync_mirror_tap(s);
                }
                ends
            });
            if changed {
                refresh_idle_frame();
                core_host::host().hub.changed(Changes::WEBCAM);
            }
        }
        // The phone's user said no while something else is on as session 0.
        NodeEvent::MirrorNotice { device, session, code }
            if *session == MIRROR_SCREEN && code == nectarlink_core::MIRROR_NOTICE_DECLINED =>
        {
            let changed = state(|s| {
                let asking = matches!(
                    s.phase,
                    Phase::Asking { source: Source::PhoneScreen, device: Some(d) } if d == *device
                ) && s.owns_mirror;
                if asking {
                    s.phase = Phase::Idle;
                    s.owns_mirror = false;
                    sync_mirror_tap(s);
                }
                asking
            });
            if changed {
                refresh_idle_frame();
                core_host::host().hub.changed(Changes::WEBCAM);
            }
        }
        NodeEvent::MirrorEnded { device, session, reason } if *session == MIRROR_SCREEN => {
            let changed = state(|s| {
                if matches!(
                    s.phase,
                    Phase::Asking { source: Source::PhoneScreen, device: Some(d) }
                        | Phase::Streaming { source: Source::PhoneScreen, device: Some(d), .. }
                        if d == *device
                ) {
                    s.phase = match reason.trim() {
                        "" => Phase::Idle,
                        r => Phase::Ended { reason: r.to_owned() },
                    };
                    s.owns_mirror = false;
                    sync_mirror_tap(s);
                    true
                } else {
                    false
                }
            });
            if changed {
                refresh_idle_frame();
                core_host::host().hub.changed(Changes::WEBCAM);
            }
        }
        NodeEvent::LinkChanged { device, link: nectarlink_core::LinkState::Offline { .. } }
        | NodeEvent::DeviceRemoved(device) => {
            let window_open =
                matches!(event, NodeEvent::LinkChanged { .. }) && crate::mirror::is_showing_screen(*device);
            let changed = state(|s| {
                if ends_with_link(s, *device, window_open) {
                    s.phase = Phase::Idle;
                    s.owns_mirror = false;
                    sync_mirror_tap(s);
                    true
                } else {
                    false
                }
            });
            // A removed phone also changes the idle picture's name.
            if changed || matches!(event, NodeEvent::DeviceRemoved(_)) {
                refresh_idle_frame();
                core_host::host().hub.changed(Changes::WEBCAM);
            }
        }
        NodeEvent::DeviceAdded(_) | NodeEvent::PeerInfoChanged { .. } => {
            refresh_idle_frame();
            core_host::host().hub.changed(Changes::WEBCAM);
        }
        _ => {}
    }
}

/// Whether the webcam ends as the connection to `device` goes. Not one that takes the pictures of
/// a mirror window: with `window_open` that may come back by itself, and ends the webcam if it doesn't
/// ([`on_mirror_stream_ended`]).
pub(super) fn ends_with_link(s: &State, device: DeviceId, window_open: bool) -> bool {
    match s.phase {
        Phase::Asking { source, device: Some(d) } | Phase::Streaming { source, device: Some(d), .. } => {
            let from_window = source == Source::PhoneScreen && !s.owns_mirror;
            d == device && !(from_window && window_open)
        }
        _ => false,
    }
}

/// Fast check called by `mirror::decode` to know whether decoded frames of
/// `device`'s screen should also be fed into the virtual camera.
pub fn wants_mirror_frames(device: DeviceId) -> bool {
    if !MIRROR_TAP_ACTIVE.load(Ordering::Acquire) {
        return false;
    }
    state(|s| {
        !s.owns_mirror
            && matches!(
                s.phase,
                Phase::Asking { source: Source::PhoneScreen, device: Some(d) }
                    | Phase::Streaming { source: Source::PhoneScreen, device: Some(d), .. }
                    if d == device
            )
    })
}

/// Receives a decoded BGRX frame from an already-open phone screen mirror
/// window and publishes it to the virtual camera and webcam preview.
pub fn feed_mirror_frame(device: DeviceId, width: u32, height: u32, fps: u32, time_us: u64, bgrx: &[u8]) {
    let changed = state(|s| {
        let active_for_device = matches!(
            s.phase,
            Phase::Asking { source: Source::PhoneScreen, device: Some(d) }
                | Phase::Streaming { source: Source::PhoneScreen, device: Some(d), .. }
                if d == device
        );
        if !active_for_device {
            return None;
        }
        let next = Phase::Streaming { source: Source::PhoneScreen, device: Some(device), width, height, fps };
        let phase_changed = s.phase != next;
        s.phase = next;
        Some(phase_changed)
    });
    let Some(phase_changed) = changed else { return };
    if phase_changed {
        core_host::host().hub.changed(Changes::WEBCAM);
    }
    let phone_name = phone_name_for(Some(device));
    publish_bgrx_frame(&phone_name, width, height, time_us, bgrx);
}

/// Called by `mirror::start` when a mirror window opens for `device`'s
/// screen. True when the webcam was sharing that screen itself: it lets go
/// (the window stops that share and asks again) and takes the window's
/// pictures from then on.
pub fn release_screen(device: DeviceId) -> bool {
    let released = state(|s| {
        let owned = s.owns_mirror
            && matches!(
                s.phase,
                Phase::Asking { source: Source::PhoneScreen, device: Some(d) }
                    | Phase::Streaming { source: Source::PhoneScreen, device: Some(d), .. }
                    if d == device
            );
        if owned {
            s.owns_mirror = false;
            s.phase = Phase::Asking { source: Source::PhoneScreen, device: Some(device) };
            sync_mirror_tap(s);
        }
        owned
    });
    if released {
        core_host::host().hub.changed(Changes::WEBCAM);
    }
    released
}

/// Called when a phone's screen mirror window stream ends; ends a webcam
/// session that was tapping that mirror window, unless the window is asking
/// for the screen again (a restart).
pub fn on_mirror_stream_ended(device: DeviceId) {
    if crate::mirror::is_showing_screen(device) {
        return;
    }
    let changed = state(|s| {
        if !s.owns_mirror
            && matches!(
                s.phase,
                Phase::Asking { source: Source::PhoneScreen, device: Some(d) }
                    | Phase::Streaming { source: Source::PhoneScreen, device: Some(d), .. }
                    if d == device
            )
        {
            s.phase = Phase::Idle;
            sync_mirror_tap(s);
            true
        } else {
            false
        }
    });
    if changed {
        refresh_idle_frame();
        core_host::host().hub.changed(Changes::WEBCAM);
    }
}

/// Returns a [`MirrorSink`] when webcam started a background phone-screen
/// stream (`Source::PhoneScreen` with no open mirror window).
pub fn mirror_sink(device: &DeviceId) -> Option<Arc<dyn MirrorSink>> {
    let wants = state(|s| {
        s.owns_mirror
            && matches!(
                s.phase,
                Phase::Asking { source: Source::PhoneScreen, device: Some(d) }
                    | Phase::Streaming { source: Source::PhoneScreen, device: Some(d), .. }
                    if d == *device
            )
    });
    wants.then(|| Arc::new(PhoneScreenSink::new(*device)) as Arc<dyn MirrorSink>)
}

/// Returns a [`WebcamSink`] for an incoming `"webcam"` stream from `device`,
/// unless another phone is the webcam: the user is asked then.
pub fn sink(device: &DeviceId) -> Option<Arc<dyn WebcamSink>> {
    if state(|s| another_phone_is_on(s, *device)) {
        tracing::info!(phone = %device.short(), "another phone is the webcam; asking before it changes");
        second_phone::offer(second_phone::Use::Webcam, *device);
        return None;
    }
    Some(Arc::new(Sink::new(*device)))
}
