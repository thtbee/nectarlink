// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Another PC's screen in a window here (docs/protocol/mirror.md §9). The
//! picture comes, decodes and shows as a phone's does; what differs is here:
//! the other PC's user may take a while to answer, which of its screens is
//! shown, its sound (off until asked for), and what it says about its lock
//! screen. Changing the screen, the sound or the quality asks again over the
//! picture that shows: stopping first would end a yes given for this once.

use nectarlink_core::{
    MIRROR_DISPLAYS, MIRROR_MONITOR, MIRROR_MONITOR_EDGE, MirrorDisplay, MirrorMonitor, PcViewAnswer,
};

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
/// How often the list is asked for when it doesn't come and nobody has to say yes,
/// before that PC counts as unable to show anything.
const LIST_TRIES: u32 = 5;
/// How many looks a PC gets to offer its list once it's back: one that has just started
/// says only a moment after its first words that a switch is on there.
const OFFER_LOOKS: u32 = 2;
/// How often it's asked for again while the monitor someone chose isn't in it.
const LIST_AGAIN: Duration = Duration::from_secs(3);
/// How often a monitor that lost its connection looks whether the other PC is back.
const LOOK_EVERY: Duration = Duration::from_secs(1);
/// How many looks in a row have to find it: a link that comes may go again at once.
const SETTLED: u32 = 2;
/// The same while another device sees that PC's screen, which can take a while.
const SETTLED_IN_USE: u32 = 5;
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
    /// It was a monitor and comes back by itself once the other PC is there, and
    /// has the screen that was chosen.
    returning: Option<Patience>,
    /// It waits because another device sees that PC's screen now.
    in_use: bool,
    /// Its user picks the screen in their system's dialog (Linux): none is chosen
    /// here, and IDs from an earlier sharing say nothing.
    system_picks: bool,
    /// What comes isn't surely the screen that was chosen: it's not shown.
    covered: bool,
    /// The screen whose picture comes now, as its stream says.
    streams: Option<u32>,
    /// Which [`list_screens`] looks for this view: a newer one takes over.
    look: u64,
}

/// What the other PC said when it was asked for its screens.
#[derive(Debug)]
enum Answer {
    List(Vec<MirrorDisplay>),
    /// It tells only a PC that may see them now.
    Refused,
    /// It's from before that.
    Unsupported,
    /// Nothing, or nothing in time.
    Nothing,
}

impl Answer {
    fn of(answer: Result<Vec<MirrorDisplay>, Error>) -> Answer {
        match answer {
            Ok(displays) => Answer::List(displays),
            Err(Error::Denied) => Answer::Refused,
            Err(Error::Unsupported) => Answer::Unsupported,
            Err(_) => Answer::Nothing,
        }
    }
}

/// What became of an ask that the other PC said yes to, while no picture came of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Asked {
    Stands,
    /// The connection it went over is gone, also when another took its place at once
    /// and nobody heard of an end.
    Lost,
    /// That PC stopped it: something else is to see its screen, or its user said so.
    Stopped,
}

impl Asked {
    /// `over` and `now`: the connection it went over, and the one there is. `stands`:
    /// whether the core still waits for its picture ([`nectarlink_core::Node::views_pc`]).
    fn of(over: Option<u64>, now: Option<u64>, stands: bool) -> Asked {
        match (over, now) {
            (Some(over), Some(now)) if over != now => Asked::Lost,
            _ if stands => Asked::Stands,
            _ => Asked::Stopped,
        }
    }
}

/// What to do with that list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Next {
    /// Ask for the screen.
    Ask,
    /// Its user would have to say yes first, and nobody asked for that.
    AskAgain,
    /// Look again later, and say so.
    Wait,
    /// Ask for the list once more.
    Retry,
}

impl TheirScreen {
    /// The screen of `displays` with this `id`, to know it by.
    fn of(displays: &[MirrorDisplay], id: u32) -> Option<TheirScreen> {
        let MirrorDisplay { width, height, primary, ref name, is_virtual, .. } =
            *displays.iter().find(|d| d.id == id)?;
        let name = name.clone();
        let mut theirs =
            TheirScreen { width, height, primary, name, is_virtual, alike: 0, place: 0, namesakes: 0 };
        let alike: Vec<u32> = displays.iter().filter(|d| theirs.is_like(d)).map(|d| d.id).collect();
        theirs.alike = alike.len();
        theirs.place = alike.iter().position(|other| *other == id)?;
        theirs.namesakes = displays.iter().filter(|d| theirs.has_name_of(d)).count();
        Some(theirs)
    }

    /// The same name, or none on both, and as sure of being virtual or real.
    fn has_name_of(&self, d: &MirrorDisplay) -> bool {
        d.name == self.name && d.is_virtual == self.is_virtual
    }

    fn is_like(&self, d: &MirrorDisplay) -> bool {
        self.has_name_of(d) && (d.width, d.height, d.primary) == (self.width, self.height, self.primary)
    }

    /// Its ID in `displays` now, only if it's surely there: a screen that fits in
    /// everything, with as many like it as then, or the one monitor of its name whose
    /// resolution was changed since. Any other isn't it. What its user has before them
    /// would be shown in its place.
    fn find(&self, displays: &[MirrorDisplay]) -> Option<u32> {
        let alike: Vec<u32> = displays.iter().filter(|d| self.is_like(d)).map(|d| d.id).collect();
        if alike.len() == self.alike {
            return alike.get(self.place).copied();
        }
        let mut namesakes = displays.iter().filter(|d| self.has_name_of(d));
        let only = namesakes.next().filter(|_| namesakes.next().is_none())?;
        (alike.is_empty() && self.name.is_some() && self.namesakes == 1).then_some(only.id)
    }
}

/// Whether both say what they are, and it's not the same: one that doesn't say says nothing.
fn is_another(then: &MirrorDisplay, now: &MirrorDisplay) -> bool {
    then.name.as_ref().zip(now.name.as_ref()).is_some_and(|(then, now)| then != now)
        || then.is_virtual.zip(now.is_virtual).is_some_and(|(then, now)| then != now)
}

/// What a PC shows when it's asked for no screen in particular.
fn main_of(displays: &[MirrorDisplay]) -> Option<u32> {
    displays.iter().find(|d| d.primary).or(displays.first()).map(|d| d.id)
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
    /// Whether a screen was chosen for this monitor, and it isn't known yet which that
    /// is now, or that it's there at all. Until then nothing is shown: another one
    /// would be a copy of what its user has before them.
    fn is_unsure(&self) -> bool {
        self.monitor.is_some() && self.look_for.is_some() && !self.system_picks
    }

    /// Takes the list of its screens, and picks from it the one that was the
    /// monitor last time, if one is looked for and there. One that isn't stays
    /// looked for: a virtual monitor can be back later than its PC.
    fn take_list(&mut self, displays: Vec<MirrorDisplay>) {
        if displays.is_empty() {
            return;
        }
        let before = std::mem::replace(&mut self.displays, displays);
        if let Some(id) = self.display
            && !self.displays.iter().any(|d| d.id == id)
        {
            self.display = None;
            // The one picked is gone. No other takes its place as a monitor.
            if self.monitor.is_some() && self.look_for.is_none() && !self.system_picks {
                self.look_for = TheirScreen::of(&before, id);
            }
        }
        // Or it's another monitor now: one that Windows named while its PC was locked, as it
        // was before, can have been swapped then.
        if let Some(id) = self.display
            && self.monitor.is_some()
            && self.look_for.is_none()
            && !self.system_picks
            && let Some(then) = before.iter().find(|d| d.id == id)
            && self.displays.iter().any(|d| d.id == id && is_another(then, d))
        {
            self.display = None;
            self.look_for = TheirScreen::of(&before, id);
        }
        if let Some(theirs) = &self.look_for {
            // An ID from before says nothing: that PC may have started anew since.
            self.display = theirs.find(&self.displays);
            if self.display.is_some() {
                self.look_for = None;
            }
        }
        self.prefer_a_virtual_one();
    }

    /// Takes the list while a picture comes. Whether that's of another screen than
    /// it should be.
    fn take_list_of_what_shows(&mut self, displays: Vec<MirrorDisplay>) -> bool {
        // One that doesn't say is the one asked for, or the main one. Under a cover
        // that isn't enough: which is the main one can have changed since.
        let guess = || self.display.or_else(|| main_of(&displays));
        let shows = self.streams.or_else(|| if self.covered { None } else { guess() });
        self.take_list(displays);
        self.settle();
        !self.is_unsure() && self.shown() != shows
    }

    /// Covers a picture that isn't surely the right one. It's shown again once its
    /// stream says that it's of the screen it should be: whether that's so now.
    fn settle(&mut self) -> bool {
        let covered = self.is_unsure() || (self.covered && self.streams != self.shown());
        let uncovered = self.covered && !covered;
        self.covered = covered;
        uncovered
    }

    /// A stream says which screen it shows, before its first picture. Whether the
    /// picture of before has to go, as it was covered until now.
    fn takes_stream(&mut self, display: Option<u32>) -> bool {
        self.streams = display.or(self.display);
        self.settle()
    }

    /// Its screen couldn't be shown any more. Whether that's because the one that was
    /// chosen (`theirs`) is gone, by what the other PC lists now.
    fn lost_its_screen(&mut self, theirs: TheirScreen, answer: Answer) -> bool {
        let Answer::List(displays) = answer else { return false };
        self.lose_screens(Some(theirs));
        self.take_list(displays);
        self.misses_its_screen()
    }

    /// What to do before a first picture, now that it was asked for its screens.
    fn next(&mut self, answer: Answer) -> Next {
        if let Answer::List(displays) = answer {
            if !displays.is_empty() {
                self.take_list(displays);
                return if self.is_unsure() { Next::Wait } else { Next::Ask };
            }
        } else if self.system_picks || !self.is_unsure() {
            return Next::Ask;
        } else if let Answer::Unsupported = answer {
            self.look_for = None;
            return Next::Ask;
        } else if let Answer::Refused = answer {
            // Asked by hand, its user says yes first, and then it lists them: until
            // then the picture is covered. By itself it's asked for by its ID of a
            // moment ago, never without one.
            let by_hand = self.returning.is_none();
            return if by_hand || self.display.is_some() { Next::Ask } else { Next::AskAgain };
        }
        match self.returning {
            _ if self.system_picks => Next::Ask,
            Some(_) => Next::Wait,
            None => Next::Retry,
        }
    }

    /// The connection is gone. Whether it waits for it, as a monitor.
    fn loses_its_connection(&mut self, had_picture: bool, theirs: Option<TheirScreen>) -> bool {
        self.lost = false;
        let waits = self.monitor.is_some() && (had_picture || self.returning.is_some());
        if waits {
            self.returning.get_or_insert_with(|| Patience::new(Instant::now(), SystemTime::now()));
            self.lose_screens(theirs);
        }
        waits
    }

    /// Another device sees that PC's screen now. Whether it waits until that's over, as a
    /// monitor: however long it takes, as long as that PC is there to say so.
    fn gives_way(&mut self, had_picture: bool, theirs: Option<TheirScreen>) -> bool {
        if self.monitor.is_none() {
            return false;
        }
        self.returning = Some(Patience::new(Instant::now(), SystemTime::now()));
        self.loses_its_connection(had_picture, theirs);
        self.in_use = true;
        true
    }

    /// The connection is gone, and with it what's known of its screens. `theirs` is
    /// the one that was the monitor. One that says neither its name nor its kind isn't
    /// saved, but it's still looked for as long as this window is open: its ID changes
    /// when that PC restarts.
    fn lose_screens(&mut self, theirs: Option<TheirScreen>) {
        let mut shown = None;
        if !self.system_picks {
            self.display = self.shown();
            shown = self.display.and_then(|id| TheirScreen::of(&self.displays, id));
        }
        self.displays.clear();
        self.look_for = theirs.or(self.look_for.take()).or(shown);
        self.away = None;
        self.in_use = false;
        self.changing = false;
        self.covered = false;
        self.streams = None;
    }

    /// Another of its screens, picked by a person here.
    fn pick(&mut self, id: u32) -> bool {
        if self.shown() == Some(id) || !self.displays.iter().any(|d| d.id == id) {
            return false;
        }
        self.display = Some(id);
        self.look_for = None;
        // They're here, so its user may be asked.
        self.returning = None;
        self.in_use = false;
        true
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

    /// Whether the other PC says that it doesn't have the screen that was chosen.
    fn misses_its_screen(&self) -> bool {
        self.is_unsure() && !self.displays.is_empty()
    }

    /// The screen that shows: the one picked, or the main one. None while the one
    /// that was chosen isn't there.
    fn shown(&self) -> Option<u32> {
        self.display.or_else(|| if self.is_unsure() { None } else { main_of(&self.displays) })
    }

    fn json(&self) -> serde_json::Value {
        let shown = self.shown();
        // One screen: nothing to pick, unless it's another than the one chosen.
        let several = self.displays.len() > 1 || self.misses_its_screen();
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
            "inUse": self.in_use,
            "copyHint": self.copy_hint,
            "covered": self.covered,
            "missing": self.misses_its_screen(),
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
    let system_picks = is_linux(&device);
    views(|v| v.insert(device, View { monitor, look_for, system_picks, ..View::default() }));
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

async fn ask_for_list(node: &nectarlink_core::Node, device: DeviceId) -> Answer {
    let list = tokio::time::timeout(LIST_FIRST, node.mirror_displays(device)).await;
    list.map_or(Answer::Nothing, Answer::of)
}

fn is_linux(device: &DeviceId) -> bool {
    core_host::host().hub.read(|s| s.device(device).is_some_and(|d| d.info.os == "linux"))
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
        for look in 0..LIST_TRIES {
            // A PC that shows its screen without asking tells which it has, so the
            // first picture is of the right one. Any other, once it shows one.
            let answer = ask_for_list(&node, device).await;
            if !is_latest_attempt(window, attempt) || phase(&window) != Some(Phase::Asking) {
                return;
            }
            // Not offered (yet): it may have started a moment ago.
            if matches!(answer, Answer::Refused)
                && look < OFFER_LOOKS
                && is_returning(&device)
                && !node.peer_offers(device, MIRROR_DISPLAYS)
            {
                tokio::time::sleep(LOOK_EVERY).await;
                continue;
            }
            let Some(next) = views(|v| v.get_mut(&device).map(|view| view.next(answer))) else { return };
            match next {
                Next::Ask => return ask(device, PICTURE_WITHIN),
                Next::AskAgain => return end_for_a_question(device),
                Next::Wait => {
                    change(&device, |view| {
                        view.returning
                            .get_or_insert_with(|| Patience::new(Instant::now(), SystemTime::now()));
                    });
                    return wait_for(device);
                }
                // Says that it's gone.
                Next::Retry if !is_online(&device) => return ask(device, PICTURE_WITHIN),
                Next::Retry => tokio::time::sleep(LOOK_EVERY).await,
            }
        }
        if is_latest_attempt(window, attempt) {
            end(device, Why::Other, Some(couldnt_show(device)));
        }
    });
}

/// It can't come back by itself: its user would have to be asked, or on Linux their
/// system would ask them, which nothing they allow in NectarLink changes.
fn end_for_a_question(device: DeviceId) {
    // One from before monitors came back by themselves would ask whatever is allowed there.
    if core_host::node().is_some_and(|n| !n.peer_offers(device, MIRROR_MONITOR)) {
        return end(device, Why::Other, Some(update_there(device)));
    }
    if is_linux(&device) {
        let text = tr!("Mirror", "If %1 asks, choose a new virtual screen there.", name(device));
        return end(device, Why::Other, Some(text));
    }
    end(device, Why::AskAgain, None);
}

/// The connection to `device` is gone. A monitor that had a picture waits for it
/// to come back; any other window says so.
fn lost(device: DeviceId) {
    let window = Window::screen(device);
    let had_picture = phase(&window) == Some(Phase::Showing);
    let theirs = saved_monitor(&device).and_then(|saved| saved.theirs);
    let mut waits = false;
    change(&device, |view| waits = view.loses_its_connection(had_picture, theirs));
    if !waits {
        return end(device, Why::Other, Some(lost_text(device)));
    }
    if had_picture {
        tracing::info!(peer = %device.short(), "a monitor lost its connection; it waits for the other PC");
    }
    wait_without_picture(device, had_picture);
}

/// Another device sees that PC's screen now. A monitor waits until that one is done, and
/// never takes the screen back from it; any other window has only stopped.
fn taken(device: DeviceId) {
    let had_picture = match phase(&Window::screen(device)) {
        // Its stream can end before the PC says why.
        Some(Phase::Showing | Phase::Ended(None)) => true,
        Some(Phase::Asking) => false,
        _ => return,
    };
    let theirs = saved_monitor(&device).and_then(|saved| saved.theirs);
    let mut waits = false;
    change(&device, |view| waits = view.gives_way(had_picture, theirs));
    if waits {
        if had_picture {
            tracing::info!(peer = %device.short(), "another device sees that PC's screen; the monitor waits");
        }
        wait_without_picture(device, had_picture);
    } else {
        end(device, Why::Other, None);
    }
}

/// The monitor waits for `device`, without the picture it `had`.
fn wait_without_picture(device: DeviceId, had: bool) {
    let window = Window::screen(device);
    if had {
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
    let settled =
        if views(|v| v.get(&device).is_some_and(|view| view.in_use)) { SETTLED_IN_USE } else { SETTLED };
    core_host::spawn(async move {
        let mut found = 0;
        loop {
            tokio::time::sleep(LOOK_EVERY).await;
            if !is_latest_attempt(window, attempt) {
                return;
            }
            let on = screen_is_on();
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
            if found >= settled {
                return ask_for_theirs(device);
            }
        }
    });
}

/// Not while a Mac is awake for a moment behind a closed lid, where nobody would see
/// anything.
fn screen_is_on() -> bool {
    #[cfg(target_os = "macos")]
    return !crate::platform::input::display_asleep();
    #[cfg(not(target_os = "macos"))]
    true
}

/// The other PC couldn't show its screen (any more). If that's because the monitor that
/// was chosen went away, the window waits for it as for one that wasn't there to begin
/// with. Only with the list: anything else is a failure it doesn't try again.
fn wait_if_it_went(device: DeviceId) {
    let window = Window::screen(device);
    let monitor = views(|v| v.get(&device).is_some_and(|view| view.monitor.is_some() && !view.system_picks));
    let theirs = saved_monitor(&device).and_then(|saved| saved.theirs);
    let (true, Some(theirs), Some(node)) = (monitor, theirs, core_host::node()) else { return };
    let attempt = next_attempt(window);
    core_host::spawn(async move {
        let answer = ask_for_list(&node, device).await;
        // Closed, or tried again by hand meanwhile.
        if !is_latest_attempt(window, attempt) || phase(&window) == Some(Phase::Asking) {
            return;
        }
        let gone = views(|v| {
            let Some(view) = v.get_mut(&device).filter(|view| view.monitor.is_some()) else { return false };
            let gone = view.lost_its_screen(theirs, answer);
            if gone {
                view.why = Why::Other;
                view.returning = Some(Patience::new(Instant::now(), SystemTime::now()));
            }
            gone
        });
        if gone {
            tracing::info!(peer = %device.short(), "the monitor went away; waiting for it");
            stop_recording(window);
            clear_window_buffers(&window);
            ffi::video_clear(&window.key());
            state(|s| s.end_reasons.remove(&window));
            set_phase(window, Phase::Asking);
            wait_for(device);
        }
    });
}

fn is_online(device: &DeviceId) -> bool {
    core_host::host()
        .hub
        .read(|s| s.device(device).is_some_and(|d| matches!(d.link, LinkState::Online { .. })))
}

fn update_there(device: DeviceId) -> String {
    tr!("Mirror", "Update NectarLink on %1 to see its screen.", name(device))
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
    let Some((sound, display, monitor, astray)) = views(|v| {
        let view = v.get(&device)?;
        // Nobody is here to see that it's the wrong one.
        let astray = view.returning.is_some() && view.is_unsure() && view.display.is_none();
        Some((view.sound, view.display, view.monitor, astray))
    }) else {
        return;
    };
    if astray {
        return wait_for(device);
    }
    let relayed = on_relay(&device);
    let quality = crate::settings::mirror_quality().for_device(&device);
    let options = with_frame_rate(screen_options(quality, relayed), relayed);
    let options = match monitor {
        Some(monitor) => for_monitor(monitor, options, relayed),
        None => options,
    };
    // Back by itself: nobody at the other PC is to be asked for that.
    let returning = is_returning(&device);
    // Nor for a change to a picture that shows: this may not have heard yet that it was
    // stopped there, or that another device has the screen, and would take it back.
    let changes =
        within == CHANGE_WITHIN && core_host::node().is_some_and(|n| n.peer_offers(device, MIRROR_MONITOR));
    let by_itself = returning || changes;
    let options = MirrorStart { audio: sound, display, no_prompt: by_itself, ..options };
    let attempt = next_attempt(window);
    core_host::host().hub.changed(Changes::MIRROR);
    let Some(node) = core_host::node() else { return };
    core_host::spawn(async move {
        let over = node.session_epoch(&device);
        match node.pc_view_start(device, options).await {
            // Of an ask that something newer took the place of.
            _ if !is_latest_attempt(window, attempt) => {}
            Ok(PcViewAnswer::Starting | PcViewAnswer::Asking) => {
                // Locked, or asking for permission, it sends no picture until its user is
                // back: the time counts from then. A change waits no longer than a first
                // picture may take, as its view can also have ended there meanwhile.
                let last = (within == CHANGE_WITHIN).then(|| Instant::now() + PICTURE_WITHIN);
                let mut until = Instant::now() + within;
                let mut stopped_before = false;
                while Instant::now() < until {
                    tokio::time::sleep(Duration::from_secs(1)).await;
                    if !is_latest_attempt(window, attempt) || !waits(&device) {
                        return;
                    }
                    // A locked PC sends nothing whose end would say it. For one that comes
                    // back by itself, `stopped` leaves the end of an ask to this: it can't
                    // tell that from the end of the picture before. Twice in a row, as an
                    // event with the reason may be on its way.
                    match Asked::of(over, node.session_epoch(&device), node.views_pc(&device)) {
                        Asked::Lost => return lost(device),
                        Asked::Stopped if is_returning(&device) => {
                            if stopped_before {
                                return ended_there(device);
                            }
                            stopped_before = true;
                        }
                        Asked::Stopped | Asked::Stands => stopped_before = false,
                    }
                    if is_away(&device) {
                        until = Instant::now() + within;
                        until = last.map_or(until, |last| until.min(last));
                    }
                }
                tracing::warn!(peer = %device.short(), "the other PC's picture never came");
                // Before the stop, which would end it without the reason.
                end(device, Why::Other, Some(couldnt_show(device)));
                node.mirror_stop(device, MIRROR_SCREEN).await;
            }
            Ok(PcViewAnswer::InUse) => taken(device),
            Ok(PcViewAnswer::ViewsThisPc) => end(device, Why::ViewsThisPc, None),
            // Also where someone opened this before: that stop may be from after it, so only
            // Try again starts it anew.
            Ok(PcViewAnswer::Stopped) => end(device, Why::Other, None),
            Err(Error::Denied) if by_itself => end_for_a_question(device),
            Err(Error::Offline | Error::Network(_) | Error::Timeout) if returning => lost(device),
            Err(e) => {
                let reason = match e {
                    Error::Unsupported => update_there(device),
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
        view.in_use = false;
        view.covered = false;
        view.streams = None;
    });
    set_phase(window, Phase::Ended(reason));
}

/// A stream of `window` begins and says which of its PC's screens it shows.
pub(super) fn streams(window: &Window, display: Option<u32>) {
    let mut clear = false;
    views(|v| v.get_mut(&window.device).map(|view| clear = view.takes_stream(display)));
    if clear {
        // The last picture, of another screen, stayed for the change.
        ffi::video_clear(&window.key());
        core_host::host().hub.changed(Changes::MIRROR);
    }
}

/// The window closed.
pub(super) fn closed(device: &DeviceId) {
    crate::screen_on::hold(Window::screen(*device), false);
    views(|v| v.remove(device));
}

/// Shows another of its screens, by the ID in [`pc_json`].
pub fn pick_screen(window: Window, id: u32) {
    let device = window.device;
    if !views(|v| v.get_mut(&device).is_some_and(|view| view.pick(id))) {
        return;
    }
    remember_their_screen(&device, true);
    // In place of the one it waits for, which isn't there.
    if phase(&window) == Some(Phase::Asking) { ask(device, PICTURE_WITHIN) } else { again(device) }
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
            view.covered = false;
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
    remember_their_screen(&device, false);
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
    let linux = is_linux(&device);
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

/// While `device`'s screen is a monitor, keeps which of its screens that is. One that
/// wasn't `picked` just now is kept only if it says what it is, and doesn't replace a
/// memory that says more: Windows can fail to say what its monitors are for a moment.
fn remember_their_screen(device: &DeviceId, picked: bool) {
    let theirs = views(|v| {
        let view = v.get(device).filter(|view| view.monitor.is_some())?;
        // Not the one shown while last time's is still looked for.
        let theirs =
            view.look_for.is_none().then(|| TheirScreen::of(&view.displays, view.shown()?)).flatten();
        theirs.filter(|t| picked || view.system_picks || t.name.is_some() || t.is_virtual.is_some())
    });
    let Some(theirs) = theirs else { return };
    state(|s| {
        if let Some(saved) = s.saved.monitors.get_mut(&device.to_string())
            && saved.theirs.as_ref() != Some(&theirs)
            && (picked
                || theirs.is_virtual.is_some()
                || saved.theirs.as_ref().is_none_or(|before| before.is_virtual.is_none()))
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

/// Which screens it has, once it shares one: those it may show this PC. Looks on
/// while the one that was chosen isn't among them.
fn list_screens(device: DeviceId) {
    static LOOKS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let Some(node) = core_host::node() else { return };
    let window = Window::screen(device);
    let look = LOOKS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    views(|v| v.get_mut(&device).map(|view| view.look = look));
    core_host::spawn(async move {
        let looks_on = || views(|v| v.get(&device).is_some_and(|view| view.look == look && view.is_unsure()));
        let mut waits = LIST_AFTER.into_iter();
        let mut patience = Patience::new(Instant::now(), SystemTime::now());
        let mut unanswered = 0;
        while let Some(wait) = waits.next().or_else(|| looks_on().then_some(LIST_AGAIN)) {
            tokio::time::sleep(wait).await;
            if phase(&window) != Some(Phase::Showing) {
                return;
            }
            // Nothing can be shown without it, or nobody waits for that monitor any more.
            let over = patience.is_over(Instant::now(), SystemTime::now(), screen_is_on());
            if looks_on() && (over || unanswered >= LIST_AFTER.len() as u32 + LIST_TRIES) {
                // Before the stop, which would end it without the reason.
                end(device, Why::Other, Some(couldnt_show(device)));
                node.mirror_stop(device, MIRROR_SCREEN).await;
                return;
            }
            unanswered += 1;
            match node.mirror_displays(device).await {
                Ok(displays) if !displays.is_empty() => {
                    unanswered = 0;
                    let mut other = false;
                    change(&device, |view| other = view.take_list_of_what_shows(displays));
                    remember_their_screen(&device, false);
                    hint_at_copies(&device);
                    if other {
                        again(device);
                    }
                    if !looks_on() {
                        return;
                    }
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
        nectarlink_core::MIRROR_NOTICE_PC_IN_USE => return taken(device),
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
    if code == nectarlink_core::MIRROR_NOTICE_PC_CAPTURE_FAILED {
        wait_if_it_went(device);
    }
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
        view.in_use = false;
        view.lost = false;
        // Its screens can be others than before.
        unlisted |= view.returning.take().is_some() || view.displays.is_empty() || view.is_unsure();
        view.settle();
    });
    set_phase(window, Phase::Showing);
    if unlisted {
        list_screens(device);
    }
}

fn stopped(device: DeviceId) {
    let window = Window::screen(device);
    // The stream of before the change, or of before the monitor went: the new one
    // follows, or `ask` notices that none will.
    if is_changing(&window) || is_returning(&device) {
        return;
    }
    if views(|v| v.get(&device).is_some_and(|view| view.lost)) {
        return lost(device);
    }
    ended_there(device);
}

/// The other PC ended it: with its reason, if it said one.
fn ended_there(device: DeviceId) {
    let window = Window::screen(device);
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
            serde_json::json!({ "why": "", "away": "", "sound": false, "screens": [], "monitor": false, "returning": false, "inUse": false, "copyHint": false, "covered": false, "missing": false }),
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

    /// One of another PC's screens as Windows says it.
    fn screen(id: u32, width: u32, name: &str, is_virtual: bool) -> MirrorDisplay {
        let name = (!name.is_empty()).then(|| name.to_owned());
        MirrorDisplay { width, name, is_virtual: Some(is_virtual), ..display(id, id % 10 == 1) }
    }

    /// The laptop of the review: a monitor on its cable as the main screen, its own panel
    /// without a name, and a virtual monitor of the same size.
    fn laptop(at: u32) -> [MirrorDisplay; 3] {
        [
            screen(at + 1, 2560, "DELL", false),
            screen(at + 2, 1920, "", false),
            screen(at + 3, 1920, "VDD by MTT", true),
        ]
    }

    /// A view whose monitor was the screen with this `id` of `displays`.
    fn chose(displays: &[MirrorDisplay], id: u32) -> View {
        let monitor = Some(MirrorMonitor { width: 1920, height: 1080 });
        View { monitor, look_for: TheirScreen::of(displays, id), ..View::default() }
    }

    fn comes_back(view: View) -> View {
        View { returning: Some(Patience::new(Instant::now(), SystemTime::now())), ..view }
    }

    /// The IDs are new after a restart, and the virtual monitor of a driver comes and goes.
    #[test]
    fn a_monitor_opens_with_the_screen_it_was_last_time() {
        let of = |id, width, primary| MirrorDisplay { width, ..display(id, primary) };
        let then = [of(1, 1920, true), of(2, 1920, false), of(3, 2560, false), of(4, 2560, false)];
        let third = TheirScreen::of(&then, 3).unwrap();
        assert_eq!((third.alike, third.place, third.namesakes), (2, 0, 4));
        assert_eq!(TheirScreen::of(&then, 9), None);
        let now = [of(11, 1920, true), of(12, 1920, false), of(13, 2560, false), of(14, 2560, false)];
        assert_eq!(third.find(&now), Some(13));
        assert_eq!(TheirScreen::of(&then, 4).unwrap().find(&now), Some(14), "one of two alike, by its place");
        assert_eq!(
            third.find(&[of(21, 1920, true), of(23, 2560, false)]),
            None,
            "it may be the other of the two"
        );
        assert_eq!(third.find(&[of(21, 1920, true), of(22, 1920, false)]), None, "it isn't there");

        let mut view = chose(&then, 3);
        view.take_list(Vec::new());
        assert!(view.look_for.is_some(), "not known yet");
        view.take_list(now.to_vec());
        assert_eq!((view.display, &view.look_for), (Some(13), &None));
        let mut view = chose(&then, 1);
        view.take_list(now.to_vec());
        assert_eq!((view.display, view.shown()), (Some(11), Some(11)));
        // One picked since stays, and its place stays empty once it's gone.
        let mut view = View { display: Some(12), ..chose(&then, 9) };
        view.take_list(now.to_vec());
        assert_eq!(view.display, Some(12));
        view.take_list(now[..1].to_vec());
        assert_eq!((view.display, view.shown()), (None, None));
        assert!(view.misses_its_screen());
        view.take_list(now.to_vec());
        assert_eq!(view.shown(), Some(12), "it's back");
        // In a window it's only the main one again.
        let mut window = View { display: Some(12), ..View::default() };
        window.take_list(now.to_vec());
        window.take_list(now[..1].to_vec());
        assert_eq!((window.display, window.shown()), (None, Some(11)));
        assert!(!window.misses_its_screen());
    }

    /// A real screen its user looks at is never shown for the virtual one.
    #[test]
    fn a_real_screen_never_stands_in_for_the_virtual_monitor() {
        let vdd = TheirScreen::of(&laptop(0), 3).unwrap();
        assert_eq!(vdd.find(&laptop(10)), Some(13), "after a restart");
        let [dell, panel, made] = laptop(20);
        assert_eq!(vdd.find(&[dell.clone(), panel.clone()]), None, "the driver is off: not the panel");
        assert_eq!(
            vdd.find(&[dell.clone(), made.clone(), panel.clone()]),
            Some(23),
            "moved to the other side"
        );
        let elsewhere = [dell.clone(), panel.clone(), screen(24, 1920, "", false)];
        assert_eq!(vdd.find(&elsewhere), None, "a second real one without a name");
        // Windows says neither names nor kinds for a moment.
        let silent = |d: &MirrorDisplay| MirrorDisplay { name: None, is_virtual: None, ..d.clone() };
        assert_eq!(vdd.find(&laptop(20).each_ref().map(silent)), None);
        assert_eq!(vdd.find(&[silent(&dell), silent(&panel)]), None);
        // Nor the other way round.
        let own = TheirScreen::of(&laptop(0), 2).unwrap();
        assert_eq!(own.find(&laptop(20)), Some(22));
        assert_eq!(own.find(&[dell, screen(25, 1920, "", true)]), None);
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
        let mut main = chose(&screens(), 1);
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
        let dell = |id| screen(id, 2560, "DELL", false);
        let vdd = |id, width| screen(id, width, "VDD by MTT", true);
        let theirs = TheirScreen::of(&[dell(1), vdd(2, 1920)], 2).unwrap();
        assert_eq!(theirs.find(&[dell(11), vdd(15, 3024)]), Some(15));
        assert_eq!(theirs.find(&[dell(11), screen(15, 1920, "LG", true)]), None, "another one of its size");
        assert_eq!(theirs.find(&[dell(11), vdd(15, 3024), vdd(16, 2560)]), None, "which of the two?");
        // It was one of two: the one that's left may be the other.
        let of_two = TheirScreen::of(&[dell(1), vdd(2, 1920), vdd(3, 1920)], 2).unwrap();
        assert_eq!(of_two.find(&[dell(11), vdd(15, 1920)]), None);
        assert_eq!(of_two.find(&[dell(11), vdd(15, 3024)]), None);
        // The main monitor is off, and Windows made it the main one.
        assert_eq!(theirs.find(&[vdd(21, 1920)]), Some(21));
    }

    /// While the list doesn't come, is empty, or hasn't got it: that PC's main screen is
    /// never asked for in its place.
    #[test]
    fn a_monitor_that_comes_back_never_asks_for_another_screen() {
        let without = || laptop(10)[..2].to_vec();
        let mut view = comes_back(chose(&laptop(0), 3));
        for answer in [Answer::Nothing, Answer::List(Vec::new()), Answer::List(without()), Answer::Nothing] {
            assert_eq!(view.next(answer), Next::Wait);
            assert_eq!((view.display, view.shown()), (None, None));
        }
        assert_eq!(view.next(Answer::List(laptop(10).to_vec())), Next::Ask);
        assert_eq!(view.display, Some(13));

        // An ID from before the PC started anew is another screen's now.
        let mut view = comes_back(View { display: Some(12), ..chose(&laptop(0), 3) });
        assert_eq!(view.next(Answer::List(without())), Next::Wait);
        assert_eq!(view.display, None);

        // Allowed once, it isn't told the list: by the ID it had a moment ago, or not at all.
        let mut view = View { display: Some(3), displays: laptop(0).to_vec(), ..chose(&laptop(0), 9) };
        let theirs = TheirScreen::of(&laptop(0), 3);
        view.lose_screens(theirs);
        let mut view = comes_back(view);
        assert_eq!((view.next(Answer::Refused), view.display), (Next::Ask, Some(3)));
        view.display = None;
        assert_eq!(view.next(Answer::Refused), Next::AskAgain);
    }

    #[test]
    fn a_missing_monitor_opened_by_hand_waits_and_lets_its_user_pick() {
        let mut view = chose(&laptop(0), 3);
        assert_eq!(view.next(Answer::Nothing), Next::Retry);
        assert_eq!(view.next(Answer::List(laptop(10)[..1].to_vec())), Next::Wait);
        let json = view.json();
        assert_eq!(json["missing"], true);
        assert_eq!(json["screens"][0]["id"], 11, "also when it's the only one");
        assert_eq!(json["screens"][0]["shown"], false);
        let mut view = comes_back(view);
        assert!(!view.pick(99));
        assert!(view.pick(11));
        assert_eq!((view.shown(), view.returning, view.is_unsure()), (Some(11), None, false));

        // Its user has to say yes first, and only then it lists them. Meanwhile nothing shows.
        let mut view = chose(&laptop(0), 3);
        assert_eq!((view.next(Answer::Refused), view.display), (Next::Ask, None));
        assert!(view.is_unsure());
        // Too old to list any: there's nothing to choose.
        assert_eq!((view.next(Answer::Unsupported), view.is_unsure()), (Next::Ask, false));
        // On Linux it's chosen in the system's dialog there.
        let mut linux = comes_back(View { system_picks: true, ..chose(&laptop(0), 3) });
        for answer in [Answer::Refused, Answer::Nothing, Answer::List(Vec::new())] {
            assert_eq!(linux.next(answer), Next::Ask);
        }
    }

    /// While the other PC is locked nothing comes that could end: a phone may take its screen
    /// meanwhile, or it goes to sleep and dials again before anyone missed it.
    #[test]
    fn an_ask_that_waits_for_a_locked_pc_hears_of_its_end() {
        assert_eq!(Asked::of(Some(1), Some(1), true), Asked::Stands);
        assert_eq!(Asked::of(Some(1), Some(1), false), Asked::Stopped);
        assert_eq!(Asked::of(Some(1), Some(2), true), Asked::Lost);
        assert_eq!(Asked::of(Some(1), Some(2), false), Asked::Lost, "the end came with the connection's");
        // No connection at all: its own event says so.
        assert_eq!(Asked::of(Some(1), None, true), Asked::Stands);
    }

    /// The first is what a PC says that offers no list, as Windows without a screen switch on.
    #[test]
    fn a_pc_that_lists_nothing_yet_has_to_be_asked() {
        assert!(matches!(Answer::of(Err(Error::Denied)), Answer::Refused));
        assert!(matches!(Answer::of(Err(Error::Unsupported)), Answer::Unsupported));
        assert!(matches!(Answer::of(Err(Error::Timeout)), Answer::Nothing));
        assert!(matches!(Answer::of(Ok(Vec::new())), Answer::List(l) if l.is_empty()));
    }

    /// The laptop's cable goes, its panel comes in place of the DELL, and Windows makes the
    /// DELL the main screen again once it's back: what streams is the panel all the time.
    #[test]
    fn a_covered_picture_stays_covered_though_the_chosen_screen_is_the_main_one_now() {
        let panel = |primary| MirrorDisplay { primary, ..screen(12, 1920, "", false) };
        let mut view = chose(&laptop(0), 1);
        assert!(!view.takes_stream(Some(12)));
        assert!(view.covered);
        assert!(!view.take_list_of_what_shows(vec![panel(true)]));
        assert!(view.misses_its_screen());
        let both = || vec![screen(11, 2560, "DELL", false), panel(false)];
        assert!(view.take_list_of_what_shows(both()), "the DELL is asked for by its ID");
        assert_eq!(view.display, Some(11));
        assert!(view.covered, "the panel is what still comes");
        assert!(!view.takes_stream(Some(12)), "or comes again");
        assert!(view.covered);
        assert!(view.takes_stream(Some(11)), "the panel's last picture goes first");
        assert!(!view.covered);
        // Without a word of which one streams, the main one is a guess: not under a cover.
        let mut view = View { covered: true, ..chose(&laptop(0), 1) };
        assert!(view.take_list_of_what_shows(both()));
        assert!(view.covered);
    }

    /// A virtual machine's screen, of which Windows says neither name nor kind: nothing is
    /// saved for it, and after a restart it has another ID.
    #[test]
    fn a_screen_that_says_nothing_of_itself_comes_back_too() {
        let of = |id, width, primary| MirrorDisplay { width, ..display(id, primary) };
        let shows = |id| View {
            display: Some(id),
            displays: vec![of(1, 1920, true), of(2, 1280, false)],
            ..chose(&[], 0)
        };
        let mut view = shows(2);
        assert!(view.loses_its_connection(true, None));
        assert_eq!(view.next(Answer::Refused), Next::Ask);
        assert_eq!(view.display, Some(2), "by its ID while nobody lists them");
        assert_eq!(view.next(Answer::List(vec![of(11, 1920, true)])), Next::Wait);
        assert_eq!(view.next(Answer::List(vec![of(11, 1920, true), of(12, 1280, false)])), Next::Ask);
        assert_eq!(view.display, Some(12));
        // What was saved says more, and a window looks for nothing.
        let mut view = shows(2);
        let saved = TheirScreen::of(&laptop(0), 3);
        assert!(view.loses_its_connection(true, saved.clone()));
        assert_eq!(view.look_for, saved);
        let mut window = View { monitor: None, ..shows(2) };
        assert!(!window.loses_its_connection(true, None) && window.look_for.is_none());
    }

    /// Its driver is turned off while it shows.
    #[test]
    fn a_monitor_that_goes_away_while_it_shows_is_waited_for() {
        let theirs = || TheirScreen::of(&laptop(10), 13).unwrap();
        let showing =
            || View { display: Some(13), streams: Some(13), displays: laptop(10).to_vec(), ..chose(&[], 0) };
        let mut view = showing();
        assert!(view.lost_its_screen(theirs(), Answer::List(laptop(10)[..2].to_vec())));
        assert_eq!((view.display, view.shown()), (None, None));
        let mut view = comes_back(view);
        assert_eq!(view.next(Answer::List(laptop(10)[..2].to_vec())), Next::Wait);
        assert_eq!(view.next(Answer::List(laptop(20).to_vec())), Next::Ask);
        assert_eq!(view.display, Some(23));
        // It's there, so something else is wrong, or nobody says: not tried for ever.
        assert!(!showing().lost_its_screen(theirs(), Answer::List(laptop(10).to_vec())));
        for unsaid in [Answer::Refused, Answer::Nothing, Answer::List(Vec::new())] {
            assert!(!showing().lost_its_screen(theirs(), unsaid));
        }
    }

    /// A real monitor took the virtual one's place while its PC was locked, under its ID.
    #[test]
    fn a_monitor_swapped_while_its_pc_was_locked_isnt_shown_in_its_place() {
        let theirs = TheirScreen::of(&laptop(10), 13).unwrap();
        let mut view = View { display: Some(13), streams: Some(13), ..chose(&[], 0) };
        view.take_list(laptop(10).to_vec());
        let [dell, panel, made] = laptop(10);
        let silent = MirrorDisplay { name: None, is_virtual: None, ..made.clone() };
        assert!(!view.take_list_of_what_shows(vec![dell.clone(), panel.clone(), silent]));
        assert_eq!((view.display, view.covered), (Some(13), false), "Windows doesn't say for a moment");
        view.take_list(laptop(10).to_vec());
        let real = MirrorDisplay { name: Some("LG".into()), is_virtual: Some(false), ..made };
        assert!(!view.take_list_of_what_shows(vec![dell, panel, real]));
        assert_eq!((view.display, view.covered, &view.look_for), (None, true, &Some(theirs)));
        assert!(view.misses_its_screen());
    }

    /// A phone opened that PC's screen: the monitor waits for it, and says why.
    #[test]
    fn a_monitor_gives_way_to_another_device_and_a_window_just_ends() {
        let theirs = || TheirScreen::of(&laptop(10), 13);
        let shown = View { display: Some(13), displays: laptop(10).to_vec(), ..chose(&[], 0) };
        let mut view = shown.clone();
        assert!(view.gives_way(true, theirs()));
        let json = view.json();
        assert_eq!((&json["inUse"], &json["returning"]), (&true.into(), &true.into()));
        // Told so again each time it asks, however long it takes.
        let mut patience = view.returning.unwrap();
        patience.waited = Patience::WAITS;
        view.returning = Some(patience);
        assert!(view.gives_way(false, theirs()));
        assert_eq!(view.returning.unwrap().waited, Duration::ZERO);
        // It's by its ID of before that it asks, with "Allow once" too.
        assert_eq!((view.next(Answer::Refused), view.display), (Next::Ask, Some(13)));
        // The connection goes meanwhile: that's another reason.
        assert!(view.loses_its_connection(false, theirs()));
        assert_eq!(view.json()["inUse"], false);
        // Before its first picture it waits as well.
        assert!(View { returning: None, ..shown.clone() }.gives_way(false, theirs()));
        assert!(!View { monitor: None, ..shown }.gives_way(true, None), "a window");
    }

    /// A picture that isn't surely of the chosen screen stays covered.
    #[test]
    fn what_comes_is_shown_only_once_it_is_the_chosen_screen() {
        let mut view = View { covered: true, streams: Some(11), ..chose(&laptop(0), 3) };
        assert!(view.take_list_of_what_shows(laptop(10).to_vec()), "the main one came");
        assert!(view.covered, "until the picture of the right one is there");
        assert_eq!(view.display, Some(13));

        // Asked for by its ID of before, which another one may have now.
        let mut view = View { covered: true, display: Some(13), streams: Some(13), ..chose(&laptop(0), 3) };
        assert!(!view.take_list_of_what_shows(laptop(10).to_vec()));
        assert!(!view.covered);

        // The driver goes between the start and the list, or any time later.
        for display in [None, Some(13)] {
            let mut view = View { display, displays: laptop(10).to_vec(), ..chose(&laptop(0), 3) };
            view.look_for = view.look_for.filter(|_| display.is_none());
            assert!(!view.take_list_of_what_shows(laptop(10)[..2].to_vec()), "no other is asked for");
            assert!(view.covered && view.misses_its_screen());
            assert_eq!(view.json()["covered"], true);
        }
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
