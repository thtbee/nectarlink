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
/// How often a monitor that lost its connection looks whether the other PC is back.
const LOOK_EVERY: Duration = Duration::from_secs(1);
/// How many looks in a row have to find it: a link that comes may go again at once.
const SETTLED: u32 = 2;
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
    /// A monitor came back by itself, and its user would have to be asked first.
    AskAgain,
}

impl Why {
    fn name(self) -> &'static str {
        match self {
            Why::Other => "",
            Why::Refused => "refused",
            Why::ViewsThisPc => "views_this_pc",
            Why::AskAgain => "ask_again",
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

/// How long a monitor waits for a connection that was lost: an hour of this
/// computer being on, so a laptop closed for the night finds its monitor again
/// in the morning, and a day at most.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Patience {
    waited: Duration,
    looked: Instant,
    until: SystemTime,
}

impl Patience {
    const WAITS: Duration = Duration::from_secs(60 * 60);
    const AT_MOST: Duration = Duration::from_secs(24 * 60 * 60);

    fn new(now: Instant, clock: SystemTime) -> Patience {
        Patience { waited: Duration::ZERO, looked: now, until: clock + Self::AT_MOST }
    }

    /// Another look, with this computer's screen `on` or not: whether it has
    /// waited long enough. A gap much longer than from one look to the next was sleep.
    fn is_over(&mut self, now: Instant, clock: SystemTime, on: bool) -> bool {
        if on {
            self.waited += now.saturating_duration_since(self.looked).min(LOOK_EVERY * 5);
        }
        self.looked = now;
        self.waited >= Self::WAITS || clock >= self.until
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
    /// Says that this monitor is only a copy, until it's closed.
    copy_hint: bool,
    /// The connection was lost, rather than either side having stopped it.
    lost: bool,
    /// It was a monitor and comes back by itself once the other PC is there.
    returning: Option<Patience>,
}

impl TheirScreen {
    /// The screen of `displays` with this `id`, to know it by.
    fn of(displays: &[MirrorDisplay], id: u32) -> Option<TheirScreen> {
        let place = displays.iter().position(|d| d.id == id)?;
        let MirrorDisplay { width, height, primary, ref name, .. } = displays[place];
        Some(TheirScreen { width, height, primary, place, name: name.clone() })
    }

    /// Its ID in `displays` now. The same size in the same place first, then a
    /// monitor of its name alone, whose resolution was changed since. Any other
    /// isn't it: a main screen in place of a missing one would be a copy of what
    /// its user has before them.
    fn find(&self, displays: &[MirrorDisplay]) -> Option<u32> {
        let named = |d: &MirrorDisplay| self.name.is_none() || d.name.is_none() || d.name == self.name;
        let same = |d: &MirrorDisplay| {
            (d.width, d.height, d.primary) == (self.width, self.height, self.primary) && named(d)
        };
        let at_its_place = displays.get(self.place).filter(|d| same(d));
        let same_size = at_its_place.or_else(|| displays.iter().find(|d| same(d)));
        let its_name = || {
            let mut alike = displays.iter().filter(|d| self.name.is_some() && d.name == self.name);
            alike.next().filter(|_| alike.next().is_none())
        };
        same_size.or_else(its_name).map(|d| d.id)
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

/// The screen a new monitor starts with, of a PC that lists `displays`.
#[cfg(all(test, windows))]
pub(crate) fn first_choice_for_a_monitor(displays: Vec<MirrorDisplay>) -> Option<u32> {
    let monitor = Some(MirrorMonitor { width: 1920, height: 1080 });
    let mut view = View { monitor, ..View::default() };
    view.take_list(displays);
    view.shown()
}

/// Whether `device`'s screen is on its way back to a monitor here.
fn is_returning(device: &DeviceId) -> bool {
    views(|v| v.get(device).is_some_and(|view| view.returning.is_some()))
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
    /// monitor last time, if one is looked for and there. One that isn't stays
    /// looked for: a virtual monitor can be back later than its PC.
    fn take_list(&mut self, displays: Vec<MirrorDisplay>) {
        self.displays = displays;
        if self.displays.is_empty() {
            return;
        }
        // One picked before is gone, or has another ID since that PC started anew.
        if self.display.is_some_and(|id| !self.displays.iter().any(|d| d.id == id)) {
            self.display = None;
        }
        if let Some(found) = self.look_for.as_ref().and_then(|theirs| theirs.find(&self.displays)) {
            self.look_for = None;
            self.display = Some(found);
        }
        self.prefer_a_virtual_one();
    }

    /// As a monitor, a screen made for that comes before the main one, unless its
    /// user picked one, now or last time.
    fn prefer_a_virtual_one(&mut self) {
        if self.monitor.is_some() && self.display.is_none() && self.look_for.is_none() {
            self.display = self.displays.iter().find(|d| d.is_virtual == Some(true)).map(|d| d.id);
        }
    }

    /// Whether every screen it has is one its user already looks at. `false`
    /// also where the other PC can't tell.
    fn has_no_virtual_one(&self) -> bool {
        !self.displays.is_empty() && self.displays.iter().all(|d| d.is_virtual == Some(false))
    }

    /// Whether it comes back to a screen that the other PC says it doesn't have now.
    fn misses_its_screen(&self) -> bool {
        self.returning.is_some() && self.look_for.is_some() && !self.displays.is_empty()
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
        let mut screens: Vec<(u32, &MirrorDisplay)> =
            self.displays.iter().enumerate().map(|(i, d)| (d.shown_number(i), d)).collect();
        // As in its own settings, where it says the numbers.
        screens.sort_by_key(|(number, _)| *number);
        let screens: Vec<serde_json::Value> = screens
            .into_iter()
            .filter(|_| several)
            .map(|(number, d)| {
                let name = d.name.as_deref().unwrap_or_default();
                serde_json::json!({ "id": d.id, "shown": Some(d.id) == shown, "number": number, "name": name })
            })
            .collect();
        serde_json::json!({
            "why": self.why.name(),
            "away": self.away.map_or("", Away::name),
            "sound": self.sound,
            "screens": screens,
            "monitor": self.monitor.is_some(),
            "returning": self.returning.is_some(),
            "copyHint": self.copy_hint,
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
    let look_for = saved.as_ref().and_then(|saved| saved.theirs.clone());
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
    ask_for_theirs(device);
}

/// Asks for the screen that was the monitor last time, if one is looked for.
fn ask_for_theirs(device: DeviceId) {
    let window = Window::screen(device);
    let looks = views(|v| v.get(&device).is_some_and(|view| view.look_for.is_some()));
    let (true, Some(node)) = (looks, core_host::node()) else {
        return ask(device, PICTURE_WITHIN);
    };
    let attempt = next_attempt(window);
    core_host::host().hub.changed(Changes::MIRROR);
    core_host::spawn(async move {
        // A PC that shows its screen without asking tells which it has, so the
        // first picture is of the right one. Any other, once it shows one.
        let mut misses = false;
        if let Ok(Ok(displays)) = tokio::time::timeout(LIST_FIRST, node.mirror_displays(device)).await {
            views(|v| {
                let Some(view) = v.get_mut(&device) else { return };
                view.take_list(displays);
                misses = view.misses_its_screen();
            });
        }
        if !is_latest_attempt(window, attempt) || phase(&window) != Some(Phase::Asking) {
            return;
        }
        // Not its main screen meanwhile, which its user has before them.
        if misses { wait_for(device) } else { ask(device, PICTURE_WITHIN) }
    });
}

/// The connection to `device` is gone. A monitor that had a picture waits for it
/// to come back; any other window says so.
fn lost(device: DeviceId) {
    let window = Window::screen(device);
    let had_picture = phase(&window) == Some(Phase::Showing);
    let theirs = saved_monitor(&device).and_then(|saved| saved.theirs);
    let mut waits = false;
    change(&device, |view| {
        view.lost = false;
        waits = view.monitor.is_some() && (had_picture || view.returning.is_some());
        if waits {
            view.returning.get_or_insert_with(|| Patience::new(Instant::now(), SystemTime::now()));
            view.look_for = theirs;
            view.away = None;
            view.changing = false;
        }
    });
    if !waits {
        return end(device, Why::Other, Some(lost_text(device)));
    }
    if had_picture {
        tracing::info!(peer = %device.short(), "a monitor lost its connection; it waits for the other PC");
        stop_recording(window);
        clear_window_buffers(&window);
        ffi::video_clear(&window.key());
    }
    state(|s| s.end_reasons.remove(&window));
    set_phase(window, Phase::Asking);
    wait_for(device);
}

/// Looks for `device` until it's there, and then asks for its screen again.
/// Ends with the window, a newer ask, or [`Patience`].
fn wait_for(device: DeviceId) {
    let window = Window::screen(device);
    let attempt = next_attempt(window);
    core_host::spawn(async move {
        let mut found = 0;
        loop {
            tokio::time::sleep(LOOK_EVERY).await;
            if !is_latest_attempt(window, attempt) {
                return;
            }
            // Awake for a moment behind a closed lid, nobody would see it.
            #[cfg(target_os = "macos")]
            let on = !crate::platform::input::display_asleep();
            #[cfg(not(target_os = "macos"))]
            let on = true;
            let over = views(|v| {
                let patience = v.get_mut(&device)?.returning.as_mut()?;
                Some(patience.is_over(Instant::now(), SystemTime::now(), on))
            });
            match over {
                None => return,
                Some(true) => {
                    tracing::info!(peer = %device.short(), "the monitor waited long enough");
                    return end(device, Why::Other, Some(lost_text(device)));
                }
                Some(false) => {}
            }
            found = if on && is_online(&device) { found + 1 } else { 0 };
            if found >= SETTLED {
                return ask_for_theirs(device);
            }
        }
    });
}

fn is_online(device: &DeviceId) -> bool {
    core_host::host()
        .hub
        .read(|s| s.device(device).is_some_and(|d| matches!(d.link, LinkState::Online { .. })))
}

fn lost_text(device: DeviceId) -> String {
    tr!("Mirror", "The connection to %1 was lost.", name(device))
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
    // Back by itself: nobody at the other PC is to be asked for that.
    let returning = is_returning(&device);
    let options = MirrorStart { audio: sound, display, no_prompt: returning, ..options };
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
            Err(_) if !is_latest_attempt(window, attempt) => {}
            Err(Error::Denied) if returning => end(device, Why::AskAgain, None),
            Err(Error::Offline | Error::Network(_) | Error::Timeout) if returning => lost(device),
            Err(e) => {
                let reason = match e {
                    Error::Unsupported => {
                        tr!("Mirror", "Update NectarLink on %1 to see its screen.", name(device))
                    }
                    Error::Offline | Error::NotPaired => lost_text(device),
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
        view.returning = None;
    });
    set_phase(window, Phase::Ended(reason));
}

/// The window closed.
pub(super) fn closed(device: &DeviceId) {
    crate::screen_on::hold(Window::screen(*device), false);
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
        view.look_for = None;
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
        if size.is_none() {
            view.look_for = None;
        }
        let before = std::mem::replace(&mut view.monitor, size);
        if before.is_none() {
            view.prefer_a_virtual_one();
        }
        Some(before)
    });
    let Some(before) = before else { return };
    state(|s| {
        let id = device.to_string();
        let now = monitor.map(|(screen, MirrorMonitor { width, height })| SavedMonitor {
            screen,
            width,
            height,
            theirs: s.saved.monitors.get(&id).and_then(|saved| saved.theirs.clone()),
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
    match size {
        Some(_) => hint_at_copies(&device),
        None => change(&device, |view| view.copy_hint = false),
    }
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
            && saved.theirs.as_ref() != Some(&theirs)
        {
            saved.theirs = Some(theirs);
            s.saved.save();
        }
    });
}

/// Says once for each PC that this monitor only copies a screen its user already
/// has: Windows makes none by itself, and nobody would guess that.
fn hint_at_copies(device: &DeviceId) {
    let copies =
        views(|v| v.get(device).is_some_and(|view| view.monitor.is_some() && view.has_no_virtual_one()));
    let said = !copies
        || state(|s| {
            let new = s.saved.copy_hints.insert(device.to_string());
            if new {
                s.saved.save();
            }
            !new
        });
    if !said {
        change(device, |view| view.copy_hint = true);
    }
}

/// The hint was closed.
pub fn close_copy_hint(window: Window) {
    change(&window.device, |view| view.copy_hint = false);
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
                        // What shows was asked for by its ID, or is the main one.
                        view.displays = displays.clone();
                        let shows = view.shown();
                        view.take_list(displays);
                        other = view.shown() != shows;
                    });
                    remember_their_screen(&device);
                    hint_at_copies(&device);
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
                lost(*device);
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
            change(&device, |view| view.lost = true);
            lost_text(device)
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
    // The stream it was lost with says so too, a moment later.
    if code == nectarlink_core::MIRROR_CONNECTION_LOST && is_returning(&device) {
        return;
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
        view.lost = false;
        // Its screens can be others than before.
        unlisted |= view.returning.take().is_some() || view.displays.is_empty();
    });
    set_phase(window, Phase::Showing);
    if unlisted {
        list_screens(device);
    }
}

fn stopped(device: DeviceId) {
    let window = Window::screen(device);
    // The stream of before the change: the new one follows, or `ask` gives up.
    if is_changing(&window) || is_returning(&device) {
        return;
    }
    if views(|v| v.get(&device).is_some_and(|view| view.lost)) {
        return lost(device);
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
        MirrorDisplay {
            id,
            width: 1920,
            height: 1080,
            primary,
            preview: Vec::new(),
            number: None,
            name: None,
            is_virtual: None,
        }
    }

    #[test]
    fn the_window_gets_screens_to_pick_from_only_when_there_are_several() {
        let mut view = View::default();
        assert_eq!(
            view.json(),
            serde_json::json!({ "why": "", "away": "", "sound": false, "screens": [], "monitor": false, "returning": false, "copyHint": false }),
            "nothing is known at first, and the sound is off"
        );
        view.displays = vec![display(7, true)];
        assert_eq!(view.json()["screens"], serde_json::json!([]));

        view.displays = vec![display(7, false), display(9, true)];
        assert_eq!(
            view.json()["screens"],
            serde_json::json!([
                { "id": 7, "shown": false, "number": 1, "name": "" },
                { "id": 9, "shown": true, "number": 2, "name": "" }
            ]),
            "the main one until another is picked, by their places from a PC that says no numbers"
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
        assert_eq!(third, TheirScreen { width: 2560, height: 1080, primary: false, place: 2, name: None });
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
        assert_eq!((view.display, &view.look_for), (Some(13), &None));
        // Its main one is what shows by itself: nothing to ask for anew.
        let main = TheirScreen::of(&then, 1);
        let mut view = View { look_for: main, ..View::default() };
        view.take_list(now.to_vec());
        assert_eq!((view.display, view.shown()), (Some(11), Some(11)));
        // One picked since stays.
        let mut view = View { display: Some(12), ..View::default() };
        view.take_list(now.to_vec());
        assert_eq!(view.display, Some(12));
        view.take_list(now[..1].to_vec());
        assert_eq!(view.display, None, "it's gone");
    }

    #[test]
    fn a_monitor_takes_a_virtual_screen_unless_its_user_chose_another() {
        let size = Some(MirrorMonitor { width: 1920, height: 1080 });
        let of = |id, is_virtual| MirrorDisplay { is_virtual, ..display(id, id == 1) };
        let screens = || vec![of(1, Some(false)), of(2, Some(false)), of(3, Some(true))];
        let mut view = View { monitor: size, ..View::default() };
        view.take_list(screens());
        assert_eq!(view.shown(), Some(3));
        assert!(!view.has_no_virtual_one());
        // In a window it's the main one, as before.
        let mut window = View::default();
        window.take_list(screens());
        assert_eq!(window.shown(), Some(1));
        // Turned into a monitor there.
        window.monitor = size;
        window.prefer_a_virtual_one();
        assert_eq!(window.shown(), Some(3));
        // Picked now, or last time, also when that was the main one.
        let mut picked = View { monitor: size, display: Some(2), ..View::default() };
        picked.take_list(screens());
        assert_eq!(picked.shown(), Some(2));
        let look_for = TheirScreen::of(&screens(), 1);
        let mut main = View { monitor: size, look_for, ..View::default() };
        main.take_list(screens());
        main.take_list(screens());
        assert_eq!(main.shown(), Some(1));
        // None there, or a PC that doesn't say (0.1.8 and older, or Linux).
        let mut none = View { monitor: size, ..View::default() };
        none.take_list(vec![of(1, Some(false)), of(2, Some(false))]);
        assert_eq!(none.shown(), Some(1));
        assert!(none.has_no_virtual_one());
        for unsure in [vec![of(1, None), of(2, None)], vec![of(1, Some(false)), of(2, None)]] {
            let mut view = View { monitor: size, ..View::default() };
            view.take_list(unsure);
            assert_eq!(view.shown(), Some(1), "nothing is picked on a guess");
            assert!(!view.has_no_virtual_one(), "one of them may be a virtual one: nothing is said");
        }
    }

    /// We tell people to pick a sharper resolution for it: it's still the same monitor then.
    #[test]
    fn a_monitor_is_known_by_its_name_at_another_resolution() {
        let of =
            |id, width, name: &str| MirrorDisplay { width, name: Some(name.into()), ..display(id, id == 1) };
        let vdd = TheirScreen::of(&[of(1, 2560, "DELL"), of(2, 1920, "VDD by MTT")], 2).unwrap();
        assert_eq!(vdd.find(&[of(1, 2560, "DELL"), of(5, 3024, "VDD by MTT")]), Some(5));
        assert_eq!(vdd.find(&[of(1, 2560, "DELL"), of(5, 1920, "LG")]), None, "another one of its size");
        let two = [of(1, 2560, "DELL"), of(5, 3024, "VDD by MTT"), of(6, 2560, "VDD by MTT")];
        assert_eq!(vdd.find(&two), None, "nobody can tell which of the two");
        // Kept by the version before, which knew no names.
        let old: TheirScreen =
            serde_json::from_str(r#"{"width":1920,"height":1080,"primary":false,"place":1}"#).unwrap();
        assert_eq!(old.find(&[of(1, 2560, "DELL"), of(5, 1920, "VDD by MTT")]), Some(5));
    }

    #[test]
    fn the_screens_are_numbered_and_sorted_as_in_that_pcs_settings() {
        let of = |id, number| MirrorDisplay { number: Some(number), ..display(id, id == 7) };
        let view = View { displays: vec![of(7, 1), of(8, 4), of(9, 2)], ..View::default() };
        let screens = view.json()["screens"].clone();
        let seen: Vec<_> = screens.as_array().unwrap().iter().map(|s| (&s["number"], &s["id"])).collect();
        assert_eq!(serde_json::json!(seen), serde_json::json!([[1, 7], [2, 9], [4, 8]]));
    }

    #[test]
    fn a_monitor_waits_an_hour_awake_and_a_day_at_most() {
        let (now, clock) = (Instant::now(), SystemTime::now());
        let sec = Duration::from_secs;
        let mut patience = Patience::new(now, clock);
        for s in 1..3600 {
            assert!(!patience.is_over(now + sec(s), clock + sec(s), true), "{s}");
        }
        assert!(patience.is_over(now + sec(3600), clock + sec(3600), true));

        // The lid closed for the night: the clock went on, the waiting didn't.
        let mut patience = Patience::new(now, clock);
        assert!(!patience.is_over(now + sec(10), clock + sec(10), true));
        let night = sec(9 * 3600);
        assert!(!patience.is_over(now + night, clock + night, true));
        assert!(patience.waited <= sec(10));
        // Awake with its screen dark doesn't count either.
        assert!(!patience.is_over(now + night + sec(3), clock + night, false));
        assert!(patience.waited <= sec(10));
        assert!(patience.is_over(now + night, clock + sec(24 * 3600), false), "but not for ever");
    }

    /// Its virtual monitor can take longer to be back than the PC itself.
    #[test]
    fn a_monitor_does_not_come_back_as_a_copy_of_the_main_screen() {
        let theirs = TheirScreen::of(&[display(1, true), display(2, false)], 2);
        let returning = Some(Patience::new(Instant::now(), SystemTime::now()));
        let mut view = View { look_for: theirs, returning, ..View::default() };
        assert!(!view.misses_its_screen(), "nothing is known yet");
        view.take_list(vec![display(1, true)]);
        assert!(view.misses_its_screen());
        view.take_list(vec![display(1, true), display(5, false)]);
        assert!(!view.misses_its_screen());
        assert_eq!(view.display, Some(5));
        assert_eq!(view.json()["returning"], true);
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
        assert_eq!(Why::AskAgain.name(), "ask_again");
        assert_eq!(Away::SecureScreen.name(), "secure");
    }
}
