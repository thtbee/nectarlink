// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Another PC's screen in a window here (docs/protocol/mirror.md §9). The
//! picture comes, decodes and shows as a phone's does; what differs is here:
//! the other PC's user may take a while to answer, which of its screens is
//! shown, its sound (off until asked for), and what it says about its lock
//! screen. Changing the screen, the sound or the quality asks again over the
//! picture that shows: stopping first would end a yes given for this once.

use nectarlink_core::{MirrorDisplay, PcViewAnswer};

use super::*;

/// How long the window waits for a first picture. The other PC says itself
/// when nobody answers; this is for one that never says anything. Long, as
/// Linux asks which screen to share after its user said yes.
const PICTURE_WITHIN: Duration = Duration::from_secs(150);
/// The same for a change of screen, sound or quality, with a picture showing.
const CHANGE_WITHIN: Duration = Duration::from_secs(10);
/// When to ask for the list of screens once a picture shows: Linux knows it
/// only a moment after sharing starts.
const LIST_AFTER: [Duration; 3] = [Duration::ZERO, Duration::from_millis(1500), Duration::from_secs(4)];

/// Why no picture shows, where it isn't only a reason in words.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Why {
    #[default]
    Other,
    /// Its user said no, or nobody answered.
    Refused,
    /// It views this PC's screen, and only one of the two can.
    ViewsThisPc,
}

impl Why {
    fn name(self) -> &'static str {
        match self {
            Why::Other => "",
            Why::Refused => "refused",
            Why::ViewsThisPc => "views_this_pc",
        }
    }
}

/// What keeps its desktop out of sight.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Away {
    Locked,
    /// Windows asks its user for permission (UAC), or shows Ctrl+Alt+Del.
    SecureScreen,
}

impl Away {
    fn name(self) -> &'static str {
        match self {
            Away::Locked => "locked",
            Away::SecureScreen => "secure",
        }
    }
}

#[derive(Debug, Clone, Default)]
struct View {
    why: Why,
    away: Option<Away>,
    sound: bool,
    /// The screen picked here; `None` for its main one.
    display: Option<u32>,
    displays: Vec<MirrorDisplay>,
    /// Asked again with a picture showing, and no picture of it yet.
    changing: bool,
}

static VIEWS: Mutex<Option<HashMap<DeviceId, View>>> = Mutex::new(None);

fn views<T>(f: impl FnOnce(&mut HashMap<DeviceId, View>) -> T) -> T {
    f(VIEWS.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default())
}

/// Changes the view of `device`'s screen, if there is one.
fn change(device: &DeviceId, f: impl FnOnce(&mut View)) {
    views(|v| v.get_mut(device).map(f));
    core_host::host().hub.changed(Changes::MIRROR);
}

/// Whether `window` shows another PC's screen, not a phone's.
pub(super) fn shows(window: &Window) -> bool {
    window.session == MIRROR_SCREEN && views(|v| v.contains_key(&window.device))
}

/// Whether `window` keeps another PC's last picture while the next stream,
/// of what was just picked, is on its way.
pub(super) fn is_changing(window: &Window) -> bool {
    window.session == MIRROR_SCREEN && views(|v| v.get(&window.device).is_some_and(|view| view.changing))
}

/// What `window` needs to know of another PC, for QML: null for a phone's.
pub fn pc_json(window: &Window) -> serde_json::Value {
    if window.session != MIRROR_SCREEN {
        return serde_json::Value::Null;
    }
    views(|v| v.get(&window.device).map_or(serde_json::Value::Null, View::json))
}

impl View {
    /// The screen that shows: the one picked, or the main one.
    fn shown(&self) -> Option<u32> {
        self.display
            .or_else(|| self.displays.iter().find(|d| d.primary).or(self.displays.first()).map(|d| d.id))
    }

    fn json(&self) -> serde_json::Value {
        let shown = self.shown();
        // One screen: nothing to pick.
        let several = self.displays.len() > 1;
        let screens: Vec<serde_json::Value> = self
            .displays
            .iter()
            .filter(|_| several)
            .map(|d| serde_json::json!({ "id": d.id, "shown": Some(d.id) == shown }))
            .collect();
        serde_json::json!({
            "why": self.why.name(),
            "away": self.away.map_or("", Away::name),
            "sound": self.sound,
            "screens": screens,
        })
    }
}

/// Asks another PC for its screen, in a window that opens at once; one
/// that's open already comes to the front.
pub(super) fn start(device: DeviceId) {
    let window = Window::screen(device);
    if matches!(phase(&window), Some(Phase::Asking | Phase::Showing)) {
        state(|s| s.focus_requested = Some(window));
        core_host::host().hub.changed(Changes::MIRROR);
        return;
    }
    views(|v| v.insert(device, View::default()));
    ffi::video_clear(&window.key());
    state(|s| {
        s.end_reasons.remove(&window);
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
    });
    ask(device, PICTURE_WITHIN);
}

/// Asks again with what's picked now, over the picture that shows.
pub(super) fn again(device: DeviceId) {
    let window = Window::screen(device);
    if phase(&window) != Some(Phase::Showing) {
        return;
    }
    // Goes on in another file with the new stream.
    with_recording(&window, |r| r.new_stream());
    change(&device, |view| view.changing = true);
    ask(device, CHANGE_WITHIN);
}

fn ask(device: DeviceId, within: Duration) {
    let window = Window::screen(device);
    let Some((sound, display)) = views(|v| v.get(&device).map(|view| (view.sound, view.display))) else {
        return;
    };
    let relayed = on_relay(&device);
    let quality = crate::settings::mirror_quality().for_device(&device);
    let options = with_frame_rate(screen_options(quality, relayed), relayed);
    let options = MirrorStart { audio: sound, display, ..options };
    let attempt = next_attempt(window);
    core_host::host().hub.changed(Changes::MIRROR);
    let Some(node) = core_host::node() else { return };
    core_host::spawn(async move {
        match node.pc_view_start(device, options).await {
            Ok(PcViewAnswer::Starting | PcViewAnswer::Asking) => {
                // Locked, or asking for permission, it sends no picture until its user is
                // back: the time counts from then. A change waits no longer than a first
                // picture may take, as its view can also have ended there meanwhile.
                let last = (within == CHANGE_WITHIN).then(|| Instant::now() + PICTURE_WITHIN);
                let mut until = Instant::now() + within;
                while Instant::now() < until {
                    tokio::time::sleep(Duration::from_secs(1)).await;
                    if !is_latest_attempt(window, attempt) || !waits(&device) {
                        return;
                    }
                    if is_away(&device) {
                        until = Instant::now() + within;
                        until = last.map_or(until, |last| until.min(last));
                    }
                }
                tracing::warn!(peer = %device.short(), "the other PC's picture never came");
                node.mirror_stop(device, MIRROR_SCREEN).await;
                end(device, Why::Other, Some(couldnt_show(device)));
            }
            Ok(PcViewAnswer::ViewsThisPc) => end(device, Why::ViewsThisPc, None),
            Err(e) => {
                let reason = match e {
                    Error::Unsupported => {
                        tr!("Mirror", "Update NectarLink on %1 to see its screen.", name(device))
                    }
                    Error::Offline | Error::NotPaired => {
                        tr!("Mirror", "The connection to %1 was lost.", name(device))
                    }
                    e => describe(&e),
                };
                end(device, Why::Other, Some(reason));
            }
        }
    });
}

/// Whether `device`'s window still waits for a picture: its first, or one of
/// what was picked last.
fn waits(device: &DeviceId) -> bool {
    match phase(&Window::screen(*device)) {
        Some(Phase::Asking) => true,
        Some(Phase::Showing) => is_changing(&Window::screen(*device)),
        _ => false,
    }
}

/// Whether `device` said that its desktop is out of sight.
fn is_away(device: &DeviceId) -> bool {
    views(|v| v.get(device).is_some_and(|view| view.away.is_some()))
}

/// Whether the sound of `device`, another PC, was asked for here.
pub(super) fn plays_sound(device: &DeviceId) -> bool {
    views(|v| v.get(device).is_some_and(|view| view.sound))
}

fn name(device: DeviceId) -> String {
    phone_name(device)
}

fn couldnt_show(device: DeviceId) -> String {
    tr!("Mirror", "%1 couldn't show its screen.", name(device))
}

/// The window says why there's no picture (any more). One that ended already
/// keeps its first reason.
fn end(device: DeviceId, why: Why, reason: Option<String>) {
    let window = Window::screen(device);
    if !matches!(phase(&window), Some(Phase::Asking | Phase::Showing)) {
        return;
    }
    change(&device, |view| {
        view.why = why;
        view.changing = false;
        view.away = None;
    });
    set_phase(window, Phase::Ended(reason));
}

/// The window closed.
pub(super) fn closed(device: &DeviceId) {
    views(|v| v.remove(device));
}

/// Shows another of its screens, by the ID in [`pc_json`].
pub fn pick_screen(window: Window, id: u32) {
    let picked = views(|v| {
        let view = v.get_mut(&window.device)?;
        if view.shown() == Some(id) || !view.displays.iter().any(|d| d.id == id) {
            return None;
        }
        view.display = Some(id);
        Some(())
    });
    if picked.is_some() {
        again(window.device);
    }
}

/// Plays the other PC's sound here, or leaves it there.
pub fn toggle_pc_sound(window: Window) {
    let changed = views(|v| v.get_mut(&window.device).map(|view| view.sound = !view.sound));
    if changed.is_some() {
        again(window.device);
    }
}

/// Which screens it has, once it shares one: those it may show this PC.
fn list_screens(device: DeviceId) {
    let Some(node) = core_host::node() else { return };
    core_host::spawn(async move {
        for wait in LIST_AFTER {
            tokio::time::sleep(wait).await;
            if !shows(&Window::screen(device)) {
                return;
            }
            match node.mirror_displays(device).await {
                Ok(displays) if !displays.is_empty() => {
                    return change(&device, |view| view.displays = displays);
                }
                Ok(_) => {}
                Err(e) => tracing::debug!(error = %e, "can't list the other PC's screens yet"),
            }
        }
    });
}

/// Takes what an event says about another PC's screen; whether it was one,
/// so the phones' handling leaves it alone.
pub(super) fn on_event(event: &NodeEvent) -> bool {
    match event {
        NodeEvent::MirrorNotice { device, session, code }
            if shows(&Window { device: *device, session: *session }) =>
        {
            notice(*device, code);
            true
        }
        NodeEvent::Mirroring { device, session, on }
            if shows(&Window { device: *device, session: *session }) =>
        {
            if *on {
                began(*device)
            } else {
                stopped(*device)
            }
            true
        }
        // Still waiting for an answer: no stream says that it's gone.
        NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } }
            if shows(&Window::screen(*device)) =>
        {
            // Or for what was picked last: that doesn't come any more either.
            if waits(device) {
                end(
                    *device,
                    Why::Other,
                    Some(tr!("Mirror", "The connection to %1 was lost.", name(*device))),
                );
            }
            false
        }
        NodeEvent::DeviceRemoved(device) => {
            closed(device);
            false
        }
        _ => false,
    }
}

fn notice(device: DeviceId, code: &str) {
    let reason = match code {
        nectarlink_core::MIRROR_NOTICE_PC_REFUSED => return end(device, Why::Refused, None),
        nectarlink_core::MIRROR_NOTICE_PC_LOCKED => {
            return change(&device, |view| view.away = Some(Away::Locked));
        }
        nectarlink_core::MIRROR_NOTICE_PC_SECURE_SCREEN => {
            return change(&device, |view| view.away = Some(Away::SecureScreen));
        }
        nectarlink_core::MIRROR_NOTICE_PC_DESKTOP_BACK => return change(&device, |view| view.away = None),
        nectarlink_core::MIRROR_NOTICE_PC_CAPTURE_FAILED => couldnt_show(device),
        nectarlink_core::MIRROR_CONNECTION_LOST => {
            tr!("Mirror", "The connection to %1 was lost.", name(device))
        }
        _ => return,
    };
    // The end of the stream comes before this or after it, or never when no
    // picture had come.
    let window = Window::screen(device);
    match phase(&window) {
        Some(Phase::Asking) => end(device, Why::Other, Some(reason)),
        Some(Phase::Ended(None)) => set_phase(window, Phase::Ended(Some(reason))),
        Some(Phase::Showing) => {
            state(|s| {
                s.end_reasons.entry(window).or_insert(reason);
            });
        }
        _ => {}
    }
}

fn began(device: DeviceId) {
    let window = Window::screen(device);
    state(|s| s.end_reasons.remove(&window));
    let first = phase(&window) != Some(Phase::Showing);
    change(&device, |view| {
        view.changing = false;
        view.away = None;
    });
    set_phase(window, Phase::Showing);
    if first {
        list_screens(device);
    }
}

fn stopped(device: DeviceId) {
    let window = Window::screen(device);
    // The stream of before the change: the new one follows, or `ask` gives up.
    if is_changing(&window) {
        return;
    }
    stop_recording(window);
    clear_window_buffers(&window);
    let reason = state(|s| s.end_reasons.remove(&window));
    end(device, Why::Other, reason);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn display(id: u32, primary: bool) -> MirrorDisplay {
        MirrorDisplay { id, width: 1920, height: 1080, primary, preview: Vec::new() }
    }

    #[test]
    fn the_window_gets_screens_to_pick_from_only_when_there_are_several() {
        let mut view = View::default();
        assert_eq!(
            view.json(),
            serde_json::json!({ "why": "", "away": "", "sound": false, "screens": [] }),
            "nothing is known at first, and the sound is off"
        );
        view.displays = vec![display(7, true)];
        assert_eq!(view.json()["screens"], serde_json::json!([]));

        view.displays = vec![display(7, false), display(9, true)];
        assert_eq!(
            view.json()["screens"],
            serde_json::json!([{ "id": 7, "shown": false }, { "id": 9, "shown": true }]),
            "the main one until another is picked"
        );
        view.display = Some(7);
        assert_eq!(view.shown(), Some(7));
        assert_eq!(view.json()["screens"][0]["shown"], true);
        // Without a main one named, the first is what a PC shows.
        view.display = None;
        view.displays = vec![display(1, false), display(2, false)];
        assert_eq!(view.shown(), Some(1));
    }

    #[test]
    fn the_window_hears_why_in_fixed_words() {
        let view = View { why: Why::ViewsThisPc, away: Some(Away::Locked), sound: true, ..View::default() };
        let json = view.json();
        assert_eq!(json["why"], "views_this_pc");
        assert_eq!(json["away"], "locked");
        assert_eq!(json["sound"], true);
        assert_eq!(Why::Refused.name(), "refused");
        assert_eq!(Away::SecureScreen.name(), "secure");
    }
}
