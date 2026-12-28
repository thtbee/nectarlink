// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Another PC's screen in a window here (docs/protocol/mirror.md §9). The
//! picture comes, decodes and shows as a phone's does; what differs is here:
//! the other PC's user may take a while to answer, which of its screens is
//! shown, its sound (off until asked for), and what it says about its lock
//! screen. Changing the screen, the sound or the quality asks again over the
//! picture that shows: stopping first would end a yes given for this once.

use nectarlink_core::{MIRROR_MONITOR, MIRROR_MONITOR_EDGE, MirrorDisplay, MirrorMonitor, PcViewAnswer};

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
/// How long opening a monitor waits for that list, to begin with the screen it was.
/// A PC that asks its user first says no at once.
const LIST_FIRST: Duration = Duration::from_secs(2);
/// The bitrate asked for a monitor: text at its edges is what shows a low one.
const MONITOR_BITRATE: u32 = 20_000_000;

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
    /// The monitor of this PC it's used as (docs/protocol/mirror.md §9.2).
    monitor: Option<MirrorMonitor>,
    /// Which of its screens it was as a monitor last time, until the list of
    /// them says which that is now.
    look_for: Option<TheirScreen>,
}

impl TheirScreen {
    /// The screen of `displays` with this `id`, to know it by.
    fn of(displays: &[MirrorDisplay], id: u32) -> Option<TheirScreen> {
        let place = displays.iter().position(|d| d.id == id)?;
        let MirrorDisplay { width, height, primary, .. } = displays[place];
        Some(TheirScreen { width, height, primary, place })
    }

    /// Its ID in `displays` now. One of another size isn't it: a main screen in
    /// place of a missing one would be a copy of what its user has before them.
    fn find(self, displays: &[MirrorDisplay]) -> Option<u32> {
        let same =
            |d: &MirrorDisplay| (d.width, d.height, d.primary) == (self.width, self.height, self.primary);
        let at_its_place = displays.get(self.place).filter(|d| same(d));
        at_its_place.or_else(|| displays.iter().find(|d| same(d))).map(|d| d.id)
    }
}

/// What's asked for a screen that's a monitor here: its own pixels, as many as
/// this monitor has, whatever the quality is set to. Over the relay the usual
/// `options` stay, which may go by somebody's mobile data.
fn for_monitor(monitor: MirrorMonitor, options: MirrorStart, on_relay: bool) -> MirrorStart {
    let options = MirrorStart { monitor: Some(monitor), ..options };
    if on_relay {
        return options;
    }
    let max_size = monitor.width.max(monitor.height).min(MIRROR_MONITOR_EDGE);
    MirrorStart { max_size, bitrate: MONITOR_BITRATE, ..options }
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

/// Whether `window` shows another PC's screen as a monitor of it.
pub(super) fn is_monitor(window: &Window) -> bool {
    window.session == MIRROR_SCREEN
        && views(|v| v.get(&window.device).is_some_and(|view| view.monitor.is_some()))
}

/// What `window` needs to know of another PC, for QML: null for a phone's.
pub fn pc_json(window: &Window) -> serde_json::Value {
    if window.session != MIRROR_SCREEN {
        return serde_json::Value::Null;
    }
    views(|v| v.get(&window.device).map_or(serde_json::Value::Null, View::json))
}

impl View {
    /// Takes the list of its screens, and picks from it the one that was the
    /// monitor last time, if one is looked for and there.
    fn take_list(&mut self, displays: Vec<MirrorDisplay>) {
        self.displays = displays;
        if self.displays.is_empty() {
            return;
        }
        let found = self.look_for.take().and_then(|theirs| theirs.find(&self.displays));
        if found.is_some_and(|id| self.shown() != Some(id)) {
            self.display = found;
        }
    }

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
            "monitor": self.monitor.is_some(),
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
    let saved = saved_monitor(&device);
    let look_for = saved.as_ref().and_then(|saved| saved.theirs);
    let monitor = saved.map(|saved| MirrorMonitor { width: saved.width, height: saved.height });
    views(|v| v.insert(device, View { monitor, look_for, ..View::default() }));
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
    let (Some(_), Some(node)) = (look_for, core_host::node()) else {
        return ask(device, PICTURE_WITHIN);
    };
    core_host::host().hub.changed(Changes::MIRROR);
    core_host::spawn(async move {
        // A PC that shows its screen without asking tells which it has, so the
        // first picture is of the right one. Any other, once it shows one.
        if let Ok(Ok(displays)) = tokio::time::timeout(LIST_FIRST, node.mirror_displays(device)).await {
            views(|v| v.get_mut(&device).map(|view| view.take_list(displays)));
        }
        if phase(&window) == Some(Phase::Asking) {
            ask(device, PICTURE_WITHIN);
        }
    });
}

/// Asks again with what's picked now, over the picture that shows.
pub(super) fn again(device: DeviceId) {
    again_within(device, CHANGE_WITHIN);
}

fn again_within(device: DeviceId, within: Duration) {
    let window = Window::screen(device);
    if phase(&window) != Some(Phase::Showing) {
        return;
    }
    // Goes on in another file with the new stream.
    with_recording(&window, |r| r.new_stream());
    change(&device, |view| view.changing = true);
    ask(device, within);
}

fn ask(device: DeviceId, within: Duration) {
    let window = Window::screen(device);
    let Some((sound, display, monitor)) =
        views(|v| v.get(&device).map(|view| (view.sound, view.display, view.monitor)))
    else {
        return;
    };
    let relayed = on_relay(&device);
    let quality = crate::settings::mirror_quality().for_device(&device);
    let options = with_frame_rate(screen_options(quality, relayed), relayed);
    let options = match monitor {
        Some(monitor) => for_monitor(monitor, options, relayed),
        None => options,
    };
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
        remember_their_screen(&window.device);
        again(window.device);
    }
}

/// Which PC's screen is a monitor here, and how.
fn saved_monitor(device: &DeviceId) -> Option<SavedMonitor> {
    state(|s| s.saved.monitors.get(&device.to_string()).cloned())
}

/// The monitor of this PC that `device`'s screen fills, as its window named it.
pub fn monitor_screen(window: &Window) -> String {
    let saved = (window.session == MIRROR_SCREEN).then(|| saved_monitor(&window.device)).flatten();
    saved.map(|saved| saved.screen).unwrap_or_default()
}

/// Uses the other PC's screen as a monitor from now on, on this PC's `screen` of
/// `size` pixels, or as a window again (`None`). The window says it again each
/// time it fills a monitor: nothing is asked anew for the same one.
pub fn set_monitor(window: Window, monitor: Option<(String, MirrorMonitor)>) {
    let device = window.device;
    if !shows(&window) || monitor.as_ref().is_some_and(|(_, size)| !size.is_valid()) {
        return;
    }
    let size = monitor.as_ref().map(|(_, size)| *size);
    let before = views(|v| {
        let view = v.get_mut(&device)?;
        view.look_for = view.look_for.filter(|_| size.is_some());
        Some(std::mem::replace(&mut view.monitor, size))
    });
    let Some(before) = before else { return };
    state(|s| {
        let id = device.to_string();
        let now = monitor.map(|(screen, MirrorMonitor { width, height })| SavedMonitor {
            screen,
            width,
            height,
            theirs: s.saved.monitors.get(&id).and_then(|saved| saved.theirs),
        });
        let was = match &now {
            Some(now) => s.saved.monitors.insert(id, now.clone()),
            None => s.saved.monitors.remove(&id),
        };
        if was != now {
            s.saved.save();
        }
    });
    remember_their_screen(&device);
    if before == size {
        return;
    }
    if before.is_none() == size.is_none() {
        return again(device);
    }
    // Linux asks its user which screen it is to be: its picture takes that long, and
    // the ones to pick from until now were of a sharing that's over.
    let linux = core_host::host().hub.read(|s| s.device(&device).is_some_and(|d| d.info.os == "linux"));
    if linux {
        change(&device, |view| {
            view.displays.clear();
            view.display = None;
        });
    }
    if linux && size.is_some() && core_host::node().is_some_and(|n| n.peer_offers(device, MIRROR_MONITOR)) {
        let text = tr!("Mirror", "If %1 asks, choose a new virtual screen there.", name(device));
        set_notice_for(window, text, MONITOR_NOTICE_DURATION);
    }
    again_within(device, PICTURE_WITHIN);
}

/// While `device`'s screen is a monitor, keeps which of its screens that is.
fn remember_their_screen(device: &DeviceId) {
    let theirs = views(|v| {
        let view = v.get(device).filter(|view| view.monitor.is_some())?;
        // Not the one shown while last time's is still looked for.
        view.look_for.is_none().then(|| TheirScreen::of(&view.displays, view.shown()?)).flatten()
    });
    let Some(theirs) = theirs else { return };
    state(|s| {
        if let Some(saved) = s.saved.monitors.get_mut(&device.to_string())
            && saved.theirs.replace(theirs) != Some(theirs)
        {
            s.saved.save();
        }
    });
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
                    let mut other = false;
                    change(&device, |view| {
                        let shown = view.display;
                        view.take_list(displays);
                        other = view.display != shown;
                    });
                    if other {
                        again(device);
                    }
                    return;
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
    // A dialog on Linux that was closed: no new picture is coming, and the one
    // that still shows is of before.
    if code == nectarlink_core::MIRROR_NOTICE_PC_CAPTURE_FAILED
        && phase(&window) == Some(Phase::Showing)
        && is_changing(&window)
        && is_monitor(&window)
    {
        return end(device, Why::Other, Some(reason));
    }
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
    let mut unlisted = phase(&window) != Some(Phase::Showing);
    change(&device, |view| {
        view.changing = false;
        view.away = None;
        unlisted |= view.displays.is_empty();
    });
    set_phase(window, Phase::Showing);
    if unlisted {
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
            serde_json::json!({ "why": "", "away": "", "sound": false, "screens": [], "monitor": false }),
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

    /// The IDs are new after a restart, and the virtual monitor of a driver comes and goes.
    #[test]
    fn a_monitor_opens_with_the_screen_it_was_last_time() {
        let of = |id, width, primary| MirrorDisplay { width, ..display(id, primary) };
        let then = [of(1, 1920, true), of(2, 1920, false), of(3, 2560, false), of(4, 2560, false)];
        let third = TheirScreen::of(&then, 3).unwrap();
        assert_eq!(third, TheirScreen { width: 2560, height: 1080, primary: false, place: 2 });
        assert_eq!(TheirScreen::of(&then, 9), None);
        let now = [of(11, 1920, true), of(12, 1920, false), of(13, 2560, false), of(14, 2560, false)];
        assert_eq!(third.find(&now), Some(13));
        assert_eq!(TheirScreen::of(&then, 4).unwrap().find(&now), Some(14), "one of two alike, by its place");
        assert_eq!(third.find(&[of(21, 1920, true), of(23, 2560, false)]), Some(23), "one before it is gone");
        assert_eq!(third.find(&[of(21, 1920, true), of(22, 1920, false)]), None, "it isn't there");

        let mut view = View { look_for: Some(third), ..View::default() };
        view.take_list(Vec::new());
        assert!(view.look_for.is_some(), "not known yet");
        view.take_list(now.to_vec());
        assert_eq!((view.display, view.look_for), (Some(13), None));
        // Its main one is what shows by itself: nothing to ask for anew.
        let main = TheirScreen::of(&then, 1);
        let mut view = View { look_for: main, ..View::default() };
        view.take_list(now.to_vec());
        assert_eq!(view.display, None);
        // One picked since stays.
        let mut view = View { display: Some(12), ..View::default() };
        view.take_list(now.to_vec());
        assert_eq!(view.display, Some(12));
    }

    #[test]
    fn a_monitor_is_asked_for_in_this_monitors_pixels_whatever_the_quality() {
        let monitor = |width, height| MirrorMonitor { width, height };
        for quality in [Quality::Balanced, Quality::Smoother, Quality::Sharper, Quality::Adaptive(2)] {
            let asked = for_monitor(monitor(2560, 1600), screen_options(quality, false), false);
            assert_eq!((asked.max_size, asked.bitrate), (2560, 20_000_000), "{quality:?}");
            assert_eq!(asked.monitor, Some(monitor(2560, 1600)));
        }
        let asked = |width, height| for_monitor(monitor(width, height), OPTIONS, false);
        assert_eq!(asked(1080, 1920).max_size, 1920, "upright");
        assert_eq!(asked(5120, 2880).max_size, 3840);
        assert!(asked(5120, 2880).is_valid());
        // Through the relay it's still a monitor, no larger than any screen.
        let relayed = for_monitor(monitor(3840, 2160), screen_options(Quality::Sharper, true), true);
        assert_eq!((relayed.max_size, relayed.bitrate), (OPTIONS.max_size, OPTIONS.bitrate));
        assert!(relayed.monitor.is_some());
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
