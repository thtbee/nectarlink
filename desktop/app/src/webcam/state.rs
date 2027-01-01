// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

#[derive(Debug, Default)]
pub(super) struct State {
    pub(super) phase: Phase,
    /// With [`Phase::Asking`]: an app opened the virtual camera, and nobody picked this phone.
    pub(super) asked_by_itself: bool,
    pub(super) source: Source,
    pub(super) preferred_phone: Option<DeviceId>,
    /// Selected local video file path for `Source::VideoFile`.
    pub(super) video_file: Option<String>,
    /// Selected desktop window `(id, title)` for `Source::PcWindow`.
    pub(super) pc_window: Option<(String, String)>,
    /// Cached list of desktop windows for the Settings picker.
    pub(super) pc_windows: Vec<WindowEntry>,
    /// Whether `Source::PhoneScreen` started the phone's mirror stream itself
    /// (so stopping webcam sends `mirror.stop`) vs tapping an already-open mirror window.
    pub(super) owns_mirror: bool,
    /// Stop handle for a running local source worker (video file / PC window).
    pub(super) local_stop: Option<Arc<StopSignal>>,
    /// Generation counter for local source workers so an old worker cannot clear a newer session.
    /// 0 once the worker was told to stop.
    pub(super) local_gen: u64,
    pub(super) addon_registered: bool,
    pub(super) addon_busy: bool,
    pub(super) vcam_handle: Option<VirtualCameraHandle>,
    pub(super) mapping: Option<Arc<SharedFrameMapping>>,
    /// Whether `mapping` is the camera's own (else this session's fallback).
    pub(super) mapping_global: bool,
    /// When joining the camera's mapping was last tried.
    pub(super) global_tried: Option<std::time::Instant>,
}

/// Swaps the running virtual camera. On Windows each camera has its own
/// channel, so a mapping joined for the previous one is let go.
pub(super) fn replace_camera(s: &mut State, handle: Option<VirtualCameraHandle>) {
    s.vcam_handle = handle;
    #[cfg(windows)]
    if s.mapping_global {
        s.mapping = None;
        s.mapping_global = false;
        s.global_tried = None;
    }
}

/// The channel of the running Windows virtual camera, if any.
#[cfg(windows)]
pub(super) fn camera_channel() -> Option<CameraChannel> {
    state(|s| s.vcam_handle.as_ref().and_then(|handle| handle.channel().cloned()))
}

static STATE: Mutex<Option<State>> = Mutex::new(None);
/// The app quits: a camera that's still starting isn't kept.
#[cfg(any(windows, test))]
static ENDED: AtomicBool = AtomicBool::new(false);
static MIRROR: AtomicBool = AtomicBool::new(false);
/// Torch on when the webcam starts with the back camera (#353).
static TORCH: AtomicBool = AtomicBool::new(false);
/// Start the phone's camera when an app opens the virtual camera (#1665).
static AUTO_START: AtomicBool = AtomicBool::new(false);
static CAMERA_FRONT: AtomicBool = AtomicBool::new(false);
static HEIGHT: AtomicU32 = AtomicU32::new(720);
/// Whether the phone's camera in use can stream 4K, as its last stream said
/// (offered until a phone says it can't).
pub(super) static UHD: AtomicBool = AtomicBool::new(true);
pub(super) static PREVIEW_ACTIVE: AtomicBool = AtomicBool::new(false);
/// Fast gate checked on the mirror decoder's 60 fps hot path: true only while
/// `Source::PhoneScreen` is tapping frames from an open mirror window.
pub(super) static MIRROR_TAP_ACTIVE: AtomicBool = AtomicBool::new(false);
pub(super) static NEXT_LOCAL_GEN: AtomicU64 = AtomicU64::new(1);

pub(super) fn state<T>(f: impl FnOnce(&mut State) -> T) -> T {
    f(STATE.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default())
}

/// Whether the webcam takes an open mirror window's pictures of the phone's screen.
pub(super) fn taps_mirror(s: &State) -> bool {
    matches!(
        s.phase,
        Phase::Asking { source: Source::PhoneScreen, device: Some(_) }
            | Phase::Streaming { source: Source::PhoneScreen, device: Some(_), .. }
    ) && !s.owns_mirror
}

pub(super) fn sync_mirror_tap(s: &State) {
    MIRROR_TAP_ACTIVE.store(taps_mirror(s), Ordering::Release);
}

pub(crate) fn normalize_height(h: u32) -> u32 {
    match h {
        2160 => 2160,
        1080 => 1080,
        _ => 720,
    }
}

/// 720, 1080 or 2160 for a picture of `width` × `height`, either way up (an
/// upright phone streams 1080 × 1920 for 1080p).
pub(super) fn resolution_of(width: u32, height: u32) -> u32 {
    match width.min(height) {
        2000.. => 2160,
        1000.. => 1080,
        _ => 720,
    }
}

/// What the phone is streaming now, chosen here or on the phone (or 1080p
/// when it can't do 4K): the resolution buttons follow it, and the next
/// stream starts with it. Doesn't ask the phone again.
pub(super) fn follow_stream(width: u32, height: u32) {
    let h = resolution_of(width, height);
    let prev = HEIGHT.swap(h, Ordering::Relaxed);
    #[cfg(not(test))]
    if prev != h {
        save_settings(|s| s.webcam_height = h);
    }
    #[cfg(test)]
    let _ = prev;
}

/// Maps a resolution label (`"720"`, `"1080"`, `"2160"`, `"4k"`, `"4K"`) to
/// `(width, height)` in pixels.
pub fn dimensions(res: &str) -> (u16, u16) {
    match res.trim() {
        "2160" | "4k" | "4K" => (3840, 2160),
        "1080" => (1920, 1080),
        _ => (1280, 720),
    }
}

pub(super) fn current_target_dims() -> (u32, u32) {
    let (w, h) = dimensions(resolution());
    (u32::from(w), u32::from(h))
}

/// Returns the currently selected vertical resolution as `"720"`, `"1080"`, or `"2160"`.
pub fn resolution() -> &'static str {
    match height() {
        2160 => "2160",
        1080 => "1080",
        _ => "720",
    }
}

/// Sets the webcam resolution from a string token (`"720"`, `"1080"`, or `"2160"`).
/// Unrecognized values are ignored.
#[cfg(test)]
pub fn set_resolution(res: &str) {
    let h = match res.trim() {
        "2160" => 2160,
        "1080" => 1080,
        "720" => 720,
        _ => return,
    };
    set_height(h);
}

/// Initializes webcam preferences and (if registered) the virtual camera session.
pub fn init(settings: &Settings) {
    MIRROR.store(settings.webcam_mirror, Ordering::Relaxed);
    TORCH.store(settings.webcam_torch, Ordering::Relaxed);
    AUTO_START.store(settings.webcam_auto_start, Ordering::Relaxed);
    CAMERA_FRONT.store(settings.webcam_camera.trim().eq_ignore_ascii_case("front"), Ordering::Relaxed);
    let h = normalize_height(settings.webcam_height);
    HEIGHT.store(h, Ordering::Relaxed);
    let preferred = settings.webcam_phone.as_deref().and_then(|s| s.parse().ok());
    let saved_source = Source::parse(&settings.webcam_source);
    let saved_file = settings.webcam_file.clone().filter(|p| !p.trim().is_empty());
    #[cfg(target_os = "macos")]
    {
        vcam::set_status_hook(|| core_host::host().hub.changed(Changes::WEBCAM));
        vcam::update_in_background();
    }
    let registered = vcam::is_registered();
    // Windows' camera service starts for it, which can take long, and the app's
    // window would wait for it (#1923): the camera is there a moment later.
    #[cfg(windows)]
    let vcam_handle = None;
    #[cfg(not(windows))]
    let vcam_handle = if registered {
        match VirtualCameraHandle::start() {
            Ok(handle) => Some(handle),
            Err(e) => {
                tracing::warn!(error = %e, "can't start virtual camera session");
                None
            }
        }
    } else {
        None
    };
    state(|s| {
        s.source = saved_source;
        s.preferred_phone = preferred;
        s.video_file = saved_file;
        s.addon_registered = registered;
        replace_camera(s, vcam_handle);
        sync_mirror_tap(s);
    });
    if registered {
        refresh_idle_frame();
    }
    #[cfg(windows)]
    if registered {
        nectarlink_core::threads::spawn("webcam-start", start_camera);
    }
}

/// Starts the virtual camera as the app starts.
#[cfg(windows)]
fn start_camera() {
    let handle = match VirtualCameraHandle::start() {
        Ok(handle) => handle,
        Err(e) => {
            tracing::warn!(error = %e, "can't start virtual camera session");
            return;
        }
    };
    // One that came too late stops here, outside the lock: that takes a moment too.
    let late = state(|s| {
        if takes_started_camera(s) {
            replace_camera(s, Some(handle));
            None
        } else {
            Some(handle)
        }
    });
    if late.is_some() {
        return;
    }
    refresh_idle_frame();
    auto_start::sync();
    core_host::host().hub.changed(Changes::WEBCAM);
}

/// Whether the camera started with the app is still wanted: not once the add-on
/// is being set up or removed, which starts its own, or the app quits.
#[cfg(any(windows, test))]
pub(super) fn takes_started_camera(s: &State) -> bool {
    s.addon_registered && !s.addon_busy && s.vcam_handle.is_none() && !ENDED.load(Ordering::Acquire)
}

/// Stops any local webcam worker and the virtual camera session on app exit.
pub fn shutdown() {
    #[cfg(any(windows, test))]
    ENDED.store(true, Ordering::Release);
    #[cfg(windows)]
    auto_start::stop_watching();
    let stop = state(|s| {
        s.phase = Phase::Idle;
        s.owns_mirror = false;
        sync_mirror_tap(s);
        let stop = s.local_stop.take();
        if let Some(mapping) = &s.mapping {
            mapping.set_starting(false);
            mapping.set_idle("");
        }
        s.mapping = None;
        s.vcam_handle = None;
        stop
    });
    if let Some(sig) = stop {
        sig.stop();
    }
}

fn save_settings(update: impl FnOnce(&mut Settings)) {
    if let Err(e) = Settings::update(&core_host::host().data_dir, update) {
        tracing::warn!(error = %e, "can't save webcam settings");
    }
}

/// The phone the webcam uses: the chosen one while it's connected, else as
/// [`crate::state::phone_to_use`] says.
pub fn selected_phone() -> Option<DeviceId> {
    let preferred = state(|s| s.preferred_phone);
    core_host::host().hub.read(|app| {
        // Not an iPhone that can't yet, while another phone can.
        let can = |d: &crate::state::DeviceView| {
            !app.rules_out(&d.id, "camera.webcam") || !app.rules_out(&d.id, "camera.webcam_screen")
        };
        crate::state::phone_to_use_for(&app.devices, preferred, can)
            .or_else(|| crate::state::phone_to_use(&app.devices, preferred))
            .map(|d| d.id)
    })
}

/// Goes on with the chosen phone `old`, paired again as `new`.
pub fn move_device(old: DeviceId, new: DeviceId) {
    state(|s| {
        if s.preferred_phone == Some(old) {
            s.preferred_phone = Some(new);
        }
    });
}

pub fn set_selected_phone(device: DeviceId) {
    state(|s| s.preferred_phone = Some(device));
    save_settings(|s| s.webcam_phone = Some(device.to_string()));
    refresh_idle_frame();
    core_host::host().hub.changed(Changes::WEBCAM);
}

/// Whether `device` (and this PC) support using the phone's screen as a webcam
/// (`camera.webcam_screen` available in the capability matrix).
pub fn phone_screen_supported_for(device: Option<DeviceId>) -> bool {
    let Some(id) = device else {
        return false;
    };
    core_host::host().hub.read(|app| {
        app.matrices.get(&id).and_then(|m| m.state("camera.webcam_screen")) == Some(FeatureState::Available)
    })
}

pub fn phone_screen_supported() -> bool {
    phone_screen_supported_for(selected_phone())
}

pub fn video_file_supported() -> bool {
    webcam_sources::video_file_supported()
}

pub fn pc_window_supported() -> bool {
    webcam_sources::pc_window_supported()
}

pub fn source_support() -> SourceSupport {
    SourceSupport {
        phone_screen: phone_screen_supported(),
        video_file: video_file_supported(),
        pc_window: pc_window_supported(),
    }
}

/// The saved source preference (before capability gating).
pub fn source() -> Source {
    state(|s| s.source)
}

/// The effective source after gating by what the PC and selected phone support.
pub fn effective_source() -> Source {
    Source::resolve(source(), source_support())
}

/// The source currently streaming/asking, or [`effective_source`] while idle.
pub fn active_source() -> Source {
    match phase() {
        Phase::Asking { source, .. } | Phase::Streaming { source, .. } => source,
        Phase::Idle | Phase::Ended { .. } => effective_source(),
    }
}

/// Changes the selected webcam source. Stops any active stream so two sources
/// never fight over the virtual camera.
pub fn set_source(name: &str) {
    let requested = Source::parse(name);
    #[cfg(not(test))]
    let next = Source::resolve(requested, source_support());
    #[cfg(test)]
    let next = requested;
    let was_running = state(|s| {
        let prev = s.source;
        s.source = next;
        prev != next && matches!(s.phase, Phase::Asking { .. } | Phase::Streaming { .. })
    });
    #[cfg(not(test))]
    {
        if was_running {
            stop();
        }
        if next == Source::PcWindow {
            refresh_pc_windows();
        }
        save_settings(|s| s.webcam_source = next.as_str().to_owned());
        refresh_idle_frame();
        core_host::host().hub.changed(Changes::WEBCAM);
    }
    #[cfg(test)]
    let _ = was_running;
}

pub fn video_file() -> Option<String> {
    state(|s| s.video_file.clone())
}

pub fn video_file_name() -> String {
    let Some(path) = video_file() else {
        return String::new();
    };
    PathBuf::from(&path).file_name().and_then(|n| n.to_str()).map(str::to_owned).unwrap_or(path)
}

pub fn set_video_file(path: Option<String>) {
    let cleaned = path.map(|p| p.trim().to_owned()).filter(|p| !p.is_empty());
    let restart = state(|s| {
        s.video_file = cleaned.clone();
        matches!(
            s.phase,
            Phase::Asking { source: Source::VideoFile, .. }
                | Phase::Streaming { source: Source::VideoFile, .. }
        )
    });
    #[cfg(not(test))]
    {
        save_settings(|s| s.webcam_file = cleaned);
        if restart {
            stop();
            if video_file().is_some() {
                start(None);
            }
        } else {
            refresh_idle_frame();
            core_host::host().hub.changed(Changes::WEBCAM);
        }
    }
    #[cfg(test)]
    let _ = restart;
}

pub fn pc_window_id() -> String {
    state(|s| s.pc_window.as_ref().map(|(id, _)| id.clone()).unwrap_or_default())
}

pub fn pc_window_title() -> String {
    state(|s| s.pc_window.as_ref().map(|(_, title)| title.clone()).unwrap_or_default())
}

pub fn pc_windows_json() -> String {
    let list = state(|s| s.pc_windows.clone());
    serde_json::to_string(&list).unwrap_or_else(|_| "[]".into())
}

/// Puts a fresh window list in place. The chosen window keeps its place and
/// takes its current title while it's open; none is chosen for the user, so
/// no window streams that they didn't pick. Says whether what Settings shows
/// changed.
pub(super) fn take_window_list(s: &mut State, list: Vec<WindowEntry>) -> bool {
    let mut changed = s.pc_windows != list;
    if let Some((ref cur_id, ref cur_title)) = s.pc_window
        && let Some(found) = list.iter().find(|w| &w.id == cur_id)
        && &found.title != cur_title
    {
        s.pc_window = Some((found.id.clone(), found.title.clone()));
        changed = true;
    }
    s.pc_windows = list;
    changed
}

/// Lists the open windows again. Settings asks each time its Window row
/// shows and every few seconds while it stays up (#1351), so this only
/// tells it when something changed.
pub fn refresh_pc_windows() {
    let list = webcam_sources::list_pc_windows();
    let changed = state(|s| take_window_list(s, list));
    #[cfg(not(test))]
    {
        if changed {
            core_host::host().hub.changed(Changes::WEBCAM);
        }
    }
    #[cfg(test)]
    let _ = changed;
}

pub fn set_pc_window(id: &str, title: &str) {
    let id = id.trim().to_owned();
    if id.is_empty() {
        return;
    }
    let resolved_title = if title.trim().is_empty() {
        state(|s| s.pc_windows.iter().find(|w| w.id == id).map(|w| w.title.clone()).unwrap_or_default())
    } else {
        title.trim().to_owned()
    };
    let restart = state(|s| {
        let changed = s.pc_window.as_ref().map(|(i, _)| i.as_str()) != Some(id.as_str());
        s.pc_window = Some((id, resolved_title));
        changed
            && matches!(
                s.phase,
                Phase::Asking { source: Source::PcWindow, .. }
                    | Phase::Streaming { source: Source::PcWindow, .. }
            )
    });
    #[cfg(not(test))]
    {
        if restart {
            stop();
            start(None);
        } else {
            refresh_idle_frame();
            core_host::host().hub.changed(Changes::WEBCAM);
        }
    }
    #[cfg(test)]
    let _ = restart;
}

/// Whether clicking Start webcam can start right now for the active source.
pub fn can_start() -> bool {
    match effective_source() {
        Source::Camera | Source::PhoneScreen => selected_phone().is_some(),
        Source::VideoFile => video_file().is_some(),
        Source::PcWindow => !pc_window_id().is_empty(),
    }
}

pub fn height() -> u32 {
    HEIGHT.load(Ordering::Relaxed)
}

/// Whether to offer 4K: the phone's camera in use can stream it, as far as
/// the PC knows.
pub fn uhd() -> bool {
    UHD.load(Ordering::Relaxed)
}

pub fn set_height(h: u32) {
    let h = normalize_height(h);
    let prev = HEIGHT.swap(h, Ordering::Relaxed);
    #[cfg(not(test))]
    {
        save_settings(|s| s.webcam_height = h);
        core_host::host().hub.changed(Changes::WEBCAM);
        if prev != h {
            reconfigure_active_stream();
        }
    }
    #[cfg(test)]
    let _ = prev;
}

pub fn camera() -> &'static str {
    if CAMERA_FRONT.load(Ordering::Relaxed) { "front" } else { "back" }
}

pub fn set_camera(cam: &str) {
    let front = cam.trim().eq_ignore_ascii_case("front");
    let prev = CAMERA_FRONT.swap(front, Ordering::Relaxed);
    #[cfg(not(test))]
    {
        save_settings(|s| s.webcam_camera = camera().to_owned());
        core_host::host().hub.changed(Changes::WEBCAM);
        if prev != front {
            reconfigure_active_stream();
        }
    }
    #[cfg(test)]
    let _ = prev;
}

pub fn mirror() -> bool {
    MIRROR.load(Ordering::Relaxed)
}

pub fn set_mirror(on: bool) {
    MIRROR.store(on, Ordering::Relaxed);
    #[cfg(not(test))]
    {
        save_settings(|s| s.webcam_mirror = on);
        core_host::host().hub.changed(Changes::WEBCAM);
    }
}

pub fn torch() -> bool {
    TORCH.load(Ordering::Relaxed)
}

pub fn set_torch(on: bool) {
    TORCH.store(on, Ordering::Relaxed);
    #[cfg(not(test))]
    {
        save_settings(|s| s.webcam_torch = on);
        core_host::host().hub.changed(Changes::WEBCAM);
    }
}

/// Whether this PC can tell that an app opened the virtual camera: on Windows.
pub fn auto_start_supported() -> bool {
    cfg!(windows)
}

/// Whether the phone's camera starts when an app opens the virtual camera.
pub fn auto_start() -> bool {
    AUTO_START.load(Ordering::Relaxed)
}

pub fn set_auto_start(on: bool) {
    AUTO_START.store(on, Ordering::Relaxed);
    #[cfg(not(test))]
    {
        save_settings(|s| s.webcam_auto_start = on);
        #[cfg(windows)]
        auto_start::sync();
        core_host::host().hub.changed(Changes::WEBCAM);
    }
}

/// A webcam session just started on `device`: the torch goes on with the
/// back camera, if the user asked for that. Not on a stream that only
/// changed size, so a torch turned off by hand stays off.
pub(super) fn torch_on_start(device: DeviceId) {
    if !torch() || camera() != "back" {
        return;
    }
    let Some(node) = core_host::node() else { return };
    core_host::spawn(async move {
        let on = nectarlink_core::PhoneToggleValue::Bool(true);
        if let Err(error) = node.set_phone_toggle(device, "flashlight".into(), on).await {
            tracing::info!(%error, "couldn't turn the webcam's torch on");
        }
    });
}
