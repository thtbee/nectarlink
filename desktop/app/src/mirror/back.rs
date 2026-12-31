// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! A phone's screen and app windows that come back by themselves once the
//! connection they were lost with is there again (#1877). The window stays
//! where it is and waits a short time. Nobody clicked anything, so the phone is
//! asked with `no_prompt`: it goes on without a question or says no, and then
//! the window has its button. Not once this PC was locked, or disconnected from
//! the phone here. Another PC's screen has its own way ([`pc`]).

use super::*;

/// How long a window waits for the phone. The phone remembers what this PC saw
/// for a little longer, as it may have noticed the loss earlier.
const WAITS: Duration = Duration::from_secs(45);
/// How often it looks.
const LOOK_EVERY: Duration = Duration::from_millis(500);
/// How long the phone has to be there first: a connection that comes may go
/// again at once, and the phone still ends what the lost one had.
const SETTLED: Duration = Duration::from_secs(1);
/// How long a connected phone gets to say that it can: Elevated may have gone
/// with the cable, and starts again another way.
const OFFERS_WITHIN: Duration = Duration::from_secs(15);
/// How long the first picture may take.
const PICTURE_WITHIN: Duration = Duration::from_secs(15);

/// When a window lost its connection.
#[derive(Debug, Clone, Copy)]
pub(super) struct Lost {
    at: Instant,
    clock: SystemTime,
}

impl Lost {
    pub(super) fn now() -> Lost {
        Lost { at: Instant::now(), clock: SystemTime::now() }
    }

    /// How long ago that is. By the clock too: a PC that slept meanwhile was
    /// away that long, which its uptime needn't count.
    fn ago(&self, now: Instant, clock: SystemTime) -> Duration {
        now.saturating_duration_since(self.at).max(clock.duration_since(self.clock).unwrap_or_default())
    }
}

/// How things stand for a window that waits.
#[derive(Debug, Clone, Copy)]
struct Look {
    /// How long ago the connection was lost.
    ago: Duration,
    /// How long the phone has been back.
    online: Option<Duration>,
    /// Whether the phone says that it can go on without a question.
    offers: bool,
    /// This PC is locked, or disconnected from the phone here.
    called_off: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Next {
    Wait,
    Ask,
    GiveUp,
}

impl Look {
    fn next(self) -> Next {
        if self.called_off || self.ago >= WAITS {
            return Next::GiveUp;
        }
        match self.online {
            Some(online) if online < SETTLED => Next::Wait,
            Some(_) if self.offers => Next::Ask,
            Some(online) if online >= OFFERS_WITHIN => Next::GiveUp,
            _ => Next::Wait,
        }
    }
}

/// Whether `window` waits for its phone to come back, or for the picture since.
pub fn is_returning(window: &Window) -> bool {
    state(|s| s.returning.contains_key(window))
}

/// Whether `device` can show `window` again without a question.
fn offers(device: DeviceId, app: bool) -> bool {
    core_host::node().is_some_and(|node| {
        node.peer_offers(device, nectarlink_core::MIRROR_RESUME)
            && (!app || node.peer_offers(device, nectarlink_core::MIRROR_VIRTUAL_DISPLAY))
    })
}

/// `window`, which showed a picture, lost its connection: whether it waits for
/// the phone now. One whose phone would have to ask ends as always, with its button.
pub(super) fn waits(window: Window) -> bool {
    if !offers(window.device, window.session != MIRROR_SCREEN) {
        return false;
    }
    let open = state(|s| {
        let open = s.windows.contains_key(&window);
        if open {
            s.returning.insert(window, Lost::now());
        }
        open
    });
    if !open {
        return false;
    }
    tracing::info!(
        peer = %window.device.short(),
        session = window.session,
        "a mirroring lost its connection; it waits for the phone"
    );
    ffi::video_clear(&window.key());
    set_phase(window, Phase::Asking);
    wait(window);
    true
}

/// Looks for the phone until it's back, and then asks. Ends with the window, a
/// newer ask, or after [`WAITS`].
fn wait(window: Window) {
    let attempt = next_attempt(window);
    core_host::spawn(async move {
        let mut since: Option<Instant> = None;
        loop {
            tokio::time::sleep(LOOK_EVERY).await;
            // Over the system bus on Linux.
            let locked = tokio::task::spawn_blocking(crate::platform::session_lock_state).await;
            let locked = locked.ok().flatten() == Some(true);
            if !is_latest_attempt(window, attempt) {
                return;
            }
            let Some(lost) = state(|s| s.returning.get(&window).copied()) else { return };
            let (online, reconnects) = core_host::host().hub.read(|s| {
                s.device(&window.device)
                    .map_or((false, false), |d| (matches!(d.link, LinkState::Online { .. }), d.reconnect))
            });
            let now = Instant::now();
            since = if online { since.or(Some(now)) } else { None };
            let look = Look {
                ago: lost.ago(now, SystemTime::now()),
                online: since.map(|since| now.saturating_duration_since(since)),
                offers: online && offers(window.device, window.session != MIRROR_SCREEN),
                called_off: locked || !reconnects,
            };
            match look.next() {
                Next::Wait => {}
                Next::Ask => return ask(window),
                Next::GiveUp => return give_up(window),
            }
        }
    });
}

/// Asks the phone for `window` again, with nobody here who clicked anything.
fn ask(window: Window) {
    let device = window.device;
    let relayed = on_relay(&device);
    let quality = crate::settings::mirror_quality().for_device(&device);
    let options = if window.session == MIRROR_SCREEN {
        let (stay_awake, screen_off) = state(|s| power(s, &device));
        let options = with_frame_rate(screen_options(quality, relayed), relayed);
        MirrorStart { stay_awake, screen_off, audio: !muted(), ..options }
    } else {
        let app_key = state(|s| s.windows.get(&window).and_then(|shown| shown.pkg.clone()));
        let Some(app_key) = app_key else { return };
        let Some((pkg, app_user)) = nectarlink_core::parse_app_key(&app_key) else { return give_up(window) };
        MirrorStart {
            audio: false,
            session: window.session,
            app: Some(pkg.to_owned()),
            app_user,
            continue_open: continues_open(&device, &app_key),
            ..with_frame_rate(app_options(quality, relayed, flexible(&window)), relayed)
        }
    };
    let mut options = MirrorStart { no_prompt: true, ..options };
    let attempt = next_attempt(window);
    let sound_stop =
        if window.session == MIRROR_SCREEN { crate::phone_sound::stop_before_screen(device) } else { None };
    let Some(node) = core_host::node() else { return give_up(window) };
    // The window keeps its session, by which the phone knows what this PC saw. The number is new.
    let run = number(&node, window);
    options.run = run;
    let current = move || is_latest_attempt(window, attempt) && is_returning(&window);
    core_host::spawn(async move {
        if let Some(stop) = sound_stop {
            stop.await;
        }
        if !current() {
            return;
        }
        let over = node.session_epoch(&device);
        let answer = node.mirror_start(device, options).await;
        if !current() {
            return;
        }
        match answer {
            Ok(()) => {}
            // It went again.
            Err(Error::Offline | Error::Network(_) | Error::Timeout) => return wait(window),
            Err(error) => {
                tracing::info!(peer = %device.short(), session = window.session, %error, "the phone doesn't go on by itself");
                return give_up(window);
            }
        }
        let until = Instant::now() + PICTURE_WITHIN;
        while Instant::now() < until {
            tokio::time::sleep(LOOK_EVERY).await;
            if !current() {
                return;
            }
            if node.session_epoch(&device) != over {
                return wait(window);
            }
        }
        // Before the stop, whose end comes back here.
        give_up(window);
        node.mirror_stop_run(device, window.session, run).await;
    });
}

/// `window` doesn't come back by itself: it says why there's no picture, with its button.
pub(super) fn give_up(window: Window) {
    let device = window.device;
    if !is_returning(&window) {
        return;
    }
    let reason = tr!("Mirror", "The connection to %1 was lost.", phone_name(device));
    set_phase(window, Phase::Ended(Some(reason)));
    state(|s| s.window_ended(&device));
    if window.session == MIRROR_SCREEN {
        crate::webcam::on_mirror_stream_ended(device);
    } else {
        follow_app_windows(device);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BACK: Look =
        Look { ago: Duration::from_secs(5), online: Some(SETTLED), offers: true, called_off: false };

    #[test]
    fn it_asks_once_the_phone_is_back_and_can_go_on() {
        assert_eq!(BACK.next(), Next::Ask);
        assert_eq!(Look { online: None, ..BACK }.next(), Next::Wait);
        assert_eq!(
            Look { online: Some(Duration::ZERO), ..BACK }.next(),
            Next::Wait,
            "it may go again at once"
        );
        // Elevated went with the cable, and is on its way.
        let without = Look { offers: false, ..BACK };
        assert_eq!(without.next(), Next::Wait);
        assert_eq!(Look { online: Some(OFFERS_WITHIN), ..without }.next(), Next::GiveUp);
    }

    #[test]
    fn a_locked_pc_or_a_long_time_away_ends_the_wait() {
        assert_eq!(Look { called_off: true, ..BACK }.next(), Next::GiveUp);
        assert_eq!(Look { called_off: true, online: None, ..BACK }.next(), Next::GiveUp);
        assert_eq!(Look { ago: WAITS, ..BACK }.next(), Next::GiveUp);
        assert_eq!(Look { ago: WAITS, online: None, ..BACK }.next(), Next::GiveUp);
    }

    #[test]
    fn a_pc_that_slept_was_away_that_long() {
        let lost = Lost::now();
        let hour = Duration::from_secs(3600);
        assert_eq!(lost.ago(lost.at, lost.clock + hour), hour);
        assert_eq!(lost.ago(lost.at + hour, lost.clock), hour);
        // The clock was put back.
        assert_eq!(lost.ago(lost.at, lost.clock - hour), Duration::ZERO);
    }
}
