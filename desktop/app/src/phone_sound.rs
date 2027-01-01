// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The phone's sound on this PC without a mirror window
//! (`MirrorStart::sound_only`, docs/protocol/mirror.md): what the phone plays
//! comes out of the PC's speakers or headphones. Opening the phone's mirror
//! window takes over, since that brings the sound too.

use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Duration,
};

use nectarlink_core::{
    DeviceId, Error, FeatureState, LinkState, MIRROR_SCREEN, MirrorAudioConfig, MirrorConfig, MirrorSink,
    MirrorStart,
};

use crate::{
    bridge::app::show_message,
    core_host,
    i18n::tr,
    platform::audio_out::Player,
    state::{AppState, Changes},
};

/// How long the phone's prompt may go unanswered.
const ASK_TIMEOUT: Duration = Duration::from_secs(120);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    /// Asked; the phone may be showing its prompt.
    Asking,
    /// Its sound is playing here.
    Playing,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Session {
    device: DeviceId,
    request: u64,
    phase: Phase,
    /// For app windows (`no_prompt`): the phone doesn't ask its user, so
    /// while it's asked, nothing waits on anyone (#1061).
    quiet: bool,
}

impl Session {
    /// Asked for app windows and not playing yet: a phone that can't share
    /// its sound without asking ends it quietly, so there's nothing to show.
    fn waiting_quietly(self) -> bool {
        self.quiet && self.phase == Phase::Asking
    }
}

/// What a phone was asked for, until it's told to stop.
#[derive(Debug, Clone, Copy)]
struct Remote {
    session: Session,
    /// Its number, where the phone goes by them: a stop for it leaves the phone's screen alone,
    /// which goes as session 0 too.
    run: Option<u64>,
}

impl Remote {
    async fn stop(self, node: &nectarlink_core::Node) {
        node.mirror_stop_run(self.session.device, MIRROR_SCREEN, self.run).await;
    }
}

/// The one phone whose sound plays here, if any.
static ACTIVE: Mutex<Option<Session>> = Mutex::new(None);
static NEXT_REQUEST: AtomicU64 = AtomicU64::new(0);
/// Serialize remote stop/start commands, including rapid source changes.
static REMOTE: tokio::sync::Mutex<Option<Remote>> = tokio::sync::Mutex::const_new(None);
/// Whether it plays for the phone's app windows (it stops with the last
/// one), rather than because it was turned on here.
static FOR_APPS: AtomicBool = AtomicBool::new(false);

fn active() -> Option<Session> {
    *ACTIVE.lock().unwrap_or_else(|e| e.into_inner())
}

fn changed() {
    // Home's switch, and app windows' sound button.
    core_host::host().hub.changed(Changes::MEDIA | Changes::MIRROR);
}

/// A callback from an old stream must not change a newer request, even
/// when the user has switched away from and back to the same phone.
fn replace_current(active: &mut Option<Session>, expected: Session, next: Option<Session>) -> bool {
    if active.is_some_and(|s| s.device == expected.device && s.request == expected.request) {
        *active = next;
        true
    } else {
        false
    }
}

fn update_current(expected: Session, next: Option<Session>) -> bool {
    let replaced = replace_current(&mut ACTIVE.lock().unwrap_or_else(|e| e.into_inner()), expected, next);
    if replaced {
        changed();
    }
    replaced
}

fn is_current(session: Session) -> bool {
    active().is_some_and(|s| s.device == session.device && s.request == session.request)
}

fn take_current(active: &mut Option<Session>, expected: Session, phase: Option<Phase>) -> Option<Session> {
    active.filter(|s| {
        s.device == expected.device
            && s.request == expected.request
            && phase.is_none_or(|phase| s.phase == phase)
    })?;
    active.take()
}

fn clear_current(session: Session, phase: Option<Phase>) -> bool {
    let cleared =
        take_current(&mut ACTIVE.lock().unwrap_or_else(|e| e.into_inner()), session, phase).is_some();
    if cleared {
        changed();
    }
    cleared
}

// ---- How loud it plays here (#577) ----

/// The gain for `level` (`0..=100`): squared, so the slider's steps sound
/// even, the way a volume control feels.
fn gain(level: u8) -> f32 {
    let x = f32::from(level.min(100)) / 100.0;
    x * x
}

/// Scales 16-bit little-endian PCM to the phone sound volume. Untouched at 100.
pub fn apply_volume(data: &mut [u8]) {
    scale(data, crate::settings::phone_sound_volume());
}

fn scale(data: &mut [u8], level: u8) {
    if level >= 100 {
        return;
    }
    let gain = gain(level);
    let (samples, _) = data.as_chunks_mut::<2>();
    for sample in samples {
        let value = f32::from(i16::from_le_bytes(*sample)) * gain;
        *sample = (value.round() as i16).to_le_bytes();
    }
}

/// The phone whose sound plays here now (on its own, or with its screen).
fn sounding_phone() -> Option<DeviceId> {
    active().filter(|s| s.phase == Phase::Playing).map(|s| s.device).or_else(crate::mirror::sound_device)
}

/// Tells `device` the volume, so its volume keys and panel start from it.
/// Phones from before #577 don't take it, which is fine.
pub fn tell_phone(device: DeviceId) {
    let Some(node) = core_host::node() else { return };
    let level = crate::settings::phone_sound_volume();
    core_host::spawn(async move {
        if let Err(e) = node.mirror_volume(device, level).await
            && !matches!(e, Error::Unsupported)
        {
            tracing::debug!(error = %e, "couldn't tell the phone its sound volume");
        }
    });
}

/// The slider here moved. `done`: let go, so it's saved and the phone told.
pub fn set_volume(level: u8, done: bool) {
    if done {
        crate::settings::remember_phone_sound_volume(level);
        if let Some(device) = sounding_phone() {
            tell_phone(device);
        }
    } else {
        crate::settings::set_phone_sound_volume(level);
    }
    changed();
}

/// The phone's volume keys, while its sound plays here.
pub fn volume_from_phone(device: DeviceId, level: u8) {
    if sounding_phone() != Some(device) {
        return;
    }
    crate::settings::remember_phone_sound_volume(level);
    changed();
}

/// The selected phone, if it is online and can share its sound alone.
fn phone(device: DeviceId) -> Option<(DeviceId, String)> {
    core_host::host().hub.read(|s| sharing_phone(s, device))
}

fn sharing_phone(s: &AppState, device: DeviceId) -> Option<(DeviceId, String)> {
    let phone = s.devices.iter().find(|d| d.id == device)?;
    (matches!(phone.link, LinkState::Online { .. })
        && s.matrices.get(&device).and_then(|m| m.state("mirroring.sound")) == Some(FeatureState::Available))
    .then(|| (device, s.name_of(&device).unwrap_or_else(|| phone.info.name.clone())))
}

/// Whether `device`'s sound is playing here without its screen's window.
pub fn playing(device: &DeviceId) -> bool {
    state_for(active(), device) == "playing"
}

fn state_for(session: Option<Session>, device: &DeviceId) -> &'static str {
    match session.filter(|s| s.device == *device && !s.waiting_quietly()) {
        None => "off",
        Some(Session { phase: Phase::Asking, .. }) => "asking",
        Some(Session { phase: Phase::Playing, .. }) => "playing",
    }
}

/// "off", "asking" (waiting for this phone) or "playing".
pub fn state(device: &DeviceId) -> &'static str {
    state_for(active(), device)
}

/// The phone whose sound plays here, or that's being asked for it (not
/// quietly, for app windows: turning it on here asks again).
pub fn target() -> Option<DeviceId> {
    active().filter(|s| !s.waiting_quietly()).map(|session| session.device)
}

/// Starts or stops playing the selected phone's sound here.
pub fn set_on(device: DeviceId, on: bool) {
    if !on {
        stop_for_window(device);
        return;
    }
    if let Some((device, name)) = phone(device) {
        start(device, name, false);
    }
}

/// `device`'s app windows opened (`open`) or all closed (#121): its sound
/// plays here while they're open. Sound turned on here stays as it is.
pub fn for_app_windows(device: DeviceId, open: bool) {
    match active() {
        None if open => {
            let Some((_, name)) = phone(device) else { return };
            start(device, name, true);
        }
        Some(session) if session.device == device && !open && FOR_APPS.load(Ordering::Relaxed) => {
            stop(session)
        }
        _ => {}
    }
}

/// Turned on here, the phone's sound has to be heard here. Sound that only comes
/// along with app windows stays muted.
fn ends_mute(quiet: bool, muted: bool) -> bool {
    muted && !quiet
}

/// Asks `device` for its sound. `quiet`: for app windows, which work without
/// it, so a phone that can't share it only says so in the log.
fn start(device: DeviceId, name: String, quiet: bool) {
    let Some(node) = core_host::node() else { return };
    // The mute of a mirror window may be long forgotten, and nothing on Home ends it.
    if ends_mute(quiet, crate::mirror::muted()) {
        crate::mirror::set_muted(false);
    }
    let session = {
        let mut active = ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(current) = *active {
            // App windows must not replace sound explicitly turned on here.
            if quiet {
                return;
            }
            FOR_APPS.store(false, Ordering::Relaxed);
            // Asked for quietly for app windows, the phone may have gone
            // without: turned on here, it's asked again, and may ask its user.
            if current.device == device && !current.waiting_quietly() {
                return;
            }
        }
        FOR_APPS.store(quiet, Ordering::Relaxed);
        let session = Session {
            device,
            request: NEXT_REQUEST.fetch_add(1, Ordering::Relaxed),
            phase: Phase::Asking,
            quiet,
        };
        *active = Some(session);
        session
    };
    changed();
    core_host::spawn(async move {
        let mut remote = REMOTE.lock().await;
        if !is_current(session) {
            return;
        }
        if let Some(previous) = remote.take() {
            previous.stop(&node).await;
        }
        if !is_current(session) {
            return;
        }
        let run = node.mirror_new_run(device, MIRROR_SCREEN);
        *remote = Some(Remote { session, run });
        let options = MirrorStart {
            max_size: 0,
            fps: 0,
            bitrate: 0,
            audio: true,
            session: MIRROR_SCREEN,
            app: None,
            stay_awake: false,
            screen_off: false,
            watch: None,
            sound_only: true,
            display: None,
            app_user: None,
            window: None,
            // App windows work without it: no screen-capture prompt for it (#1061).
            no_prompt: quiet,
            notification_key: None,
            camera: false,
            monitor: None,
            continue_open: false,
            run,
        };
        // The phone creates its remote volume session when the stream starts.
        // Tell it the saved level first, in the same ordered control stream,
        // so that session never comes up at the 100% default (#882).
        let level = crate::settings::phone_sound_volume();
        if let Err(e) = node.mirror_volume(device, level).await
            && !matches!(e, Error::Unsupported)
        {
            tracing::debug!(error = %e, "couldn't tell the phone its sound volume");
        }
        if let Err(e) = node.mirror_start(device, options).await {
            *remote = None;
            if !update_current(session, None) {
                return;
            }
            if quiet {
                tracing::info!(error = %e, "the phone's sound didn't come with its app windows");
                return;
            }
            show_message(start_problem(&e, &name));
            return;
        }
        drop(remote);
        // Nobody answered the phone's prompt: stop waiting.
        tokio::time::sleep(ASK_TIMEOUT).await;
        if clear_current(session, Some(Phase::Asking)) {
            stop_remote(session);
        }
    });
}

/// The phone's answer to `mirror.start` when it shares nothing and asks
/// nobody for it: core's `mirror.rs` sends this when the phone's app said no.
const COULD_NOT_ASK: &str = "the phone couldn't ask";

/// Whether the phone said it couldn't ask its user to share its sound or screen.
pub(crate) fn could_not_ask(e: &Error) -> bool {
    matches!(e, Error::Protocol(reason) if reason.ends_with(COULD_NOT_ASK))
}

/// What the person is told when `name` didn't start sharing its sound. Only
/// the phone's own "couldn't ask" says so: a timeout or a dropped link has
/// nothing to do with its notifications (#1327).
fn start_problem(e: &Error, name: &str) -> String {
    match e {
        Error::Denied => tr!("PhoneSound", "Mirroring is turned off for this phone."),
        Error::Unsupported => tr!("PhoneSound", "Update NectarLink on %1 to play its sound here.", name),
        Error::Offline | Error::NotPaired => tr!("PhoneSound", "The phone isn't connected."),
        e if could_not_ask(e) => {
            tracing::warn!(error = %e, "the phone couldn't ask to share its sound");
            tr!(
                "PhoneSound",
                "%1 couldn't ask to share its sound. Restart Elevated there, or allow NectarLink's notifications.",
                name
            )
        }
        e => {
            tracing::warn!(error = %e, "the phone couldn't share its sound");
            tr!("PhoneSound", "%1 didn't start sharing its sound. Try again.", name)
        }
    }
}

/// Stops this request and tells its phone.
fn stop(session: Session) {
    if clear_current(session, None) {
        stop_remote(session);
    }
}

fn stop_remote(session: Session) {
    let Some(node) = core_host::node() else { return };
    core_host::spawn(async move {
        let mut remote = REMOTE.lock().await;
        if let Some(asked) = remote.take_if(|asked| asked.session.request == session.request) {
            asked.stop(&node).await;
        }
    });
}

/// Stops playing `device`'s sound here and tells the phone.
pub fn stop_for_window(device: DeviceId) {
    if let Some(session) = active().filter(|s| s.device == device) {
        stop(session);
    }
}

/// The mirror window is about to ask `device` for its screen, which brings
/// the sound too: the phone shares one or the other, so this one ends first.
/// The returned stop is awaited before the screen is asked for, so the phone
/// gets the two in order; started side by side, the screen request could
/// reach the phone while its sound session was still on, and the phone then
/// asked for screen-capture consent even with Elevated running (#893).
pub fn stop_before_screen(
    device: DeviceId,
) -> Option<impl std::future::Future<Output = ()> + Send + 'static> {
    let session = active().filter(|s| s.device == device)?;
    if !clear_current(session, None) {
        return None;
    }
    let node = core_host::node()?;
    Some(async move {
        let mut remote = REMOTE.lock().await;
        if let Some(asked) = remote.take_if(|asked| asked.session.request == session.request) {
            asked.stop(&node).await;
        }
    })
}

/// The sink for `device`'s sound stream while it plays here without a window.
pub fn sink(device: &DeviceId) -> Option<Arc<dyn MirrorSink>> {
    active()
        .filter(|s| s.device == *device)
        .map(|session| Arc::new(Sink { session, player: Mutex::new(None) }) as Arc<dyn MirrorSink>)
}

/// What the PC says when it can't start playing a phone's sound.
fn cannot_play_message() -> String {
    #[cfg(target_os = "linux")]
    {
        tr!("PhoneSound", "Install pulseaudio-utils or pipewire-bin to hear the phone here, then try again.")
    }
    #[cfg(not(target_os = "linux"))]
    {
        tr!("PhoneSound", "The phone's sound can't play on this PC: its speakers couldn't be started.")
    }
}

/// Plays the sound stream; there's no picture with it.
struct Sink {
    session: Session,
    player: Mutex<Option<Player>>,
}

impl MirrorSink for Sink {
    fn config(&self, _config: MirrorConfig) {}

    fn packet(&self, _keyframe: bool, _time_us: u64, _data: Vec<u8>) {}

    fn ended(&self) {}

    fn audio_config(&self, config: MirrorAudioConfig) {
        if !is_current(self.session) {
            return;
        }
        // A new format: a new player (the old one ends when dropped).
        let player = Player::start(config.rate, u16::from(config.channels))
            .inspect_err(|e| tracing::warn!(error = %e, "can't play the phone's sound"))
            .ok();
        let playing = player.is_some();
        *self.player.lock().unwrap_or_else(|e| e.into_inner()) = player;
        if playing {
            update_current(self.session, Some(Session { phase: Phase::Playing, ..self.session }));
            tell_phone(self.session.device);
        } else {
            // Nothing here can play it: stop and say why, rather than show
            // "asking" for two minutes and play nothing (#1263).
            stop(self.session);
            if !self.session.quiet {
                show_message(cannot_play_message());
            }
        }
    }

    fn audio(&self, _time_us: u64, mut data: Vec<u8>) {
        // The mirror window's mute is the phone's sound on this PC.
        if !is_current(self.session) || crate::mirror::muted() {
            return;
        }
        apply_volume(&mut data);
        if let Some(player) = self.player.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            crate::pc_mute::playing_here(&data);
            player.push(data);
        }
    }

    fn audio_ended(&self) {
        self.player.lock().unwrap_or_else(|e| e.into_inner()).take();
        // An empty Elevated stream can be followed by the phone's consent
        // prompt. Keep waiting for that fallback until sound plays or times out.
        if clear_current(self.session, Some(Phase::Playing)) {
            let session = self.session;
            core_host::spawn(async move {
                let mut remote = REMOTE.lock().await;
                if remote.is_some_and(|asked| asked.session.request == session.request) {
                    *remote = None;
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIRST: DeviceId = DeviceId([1; 32]);
    const SECOND: DeviceId = DeviceId([2; 32]);

    #[test]
    fn ended_stream_clears_only_its_own_playing_request() {
        let request = Session { device: SECOND, request: 1, phase: Phase::Asking, quiet: false };
        let playing = Session { phase: Phase::Playing, ..request };
        let mut active = Some(playing);
        assert_eq!(take_current(&mut active, request, None), Some(playing));
        assert_eq!(take_current(&mut active, request, None), None);
        // A locally stopped stream has already been cleared.
        assert_eq!(take_current(&mut None, request, None), None);
    }

    #[test]
    fn timeouts_and_old_streams_cannot_end_playing_or_newer_requests() {
        let old = Session { device: SECOND, request: 1, phase: Phase::Asking, quiet: false };
        let playing = Session { phase: Phase::Playing, ..old };
        let mut active = Some(playing);
        assert_eq!(take_current(&mut active, old, Some(Phase::Asking)), None);
        assert_eq!(active, Some(playing));
        let new = Session { request: 2, ..old };
        active = Some(new);
        assert_eq!(take_current(&mut active, old, None), None);
        assert_eq!(active, Some(new));
        assert_eq!(take_current(&mut active, new, Some(Phase::Asking)), Some(new));
    }

    #[test]
    fn empty_elevated_stream_keeps_waiting_for_phone_consent() {
        let request = Session { device: SECOND, request: 1, phase: Phase::Asking, quiet: false };
        let mut active = Some(request);
        assert_eq!(take_current(&mut active, request, Some(Phase::Playing)), None);
        assert_eq!(active, Some(request));
        // The fallback capture can start on the same request.
        let playing = Session { phase: Phase::Playing, ..request };
        assert!(replace_current(&mut active, request, Some(playing)));
        assert_eq!(state_for(active, &SECOND), "playing");
        assert_eq!(take_current(&mut active, request, Some(Phase::Playing)), Some(playing));
    }

    #[test]
    fn requests_target_the_selected_phone_without_falling_back_to_the_first() {
        use crate::state::DeviceView;
        use nectarlink_core::{CapabilityMatrix, ConnectionPath, DeviceInfo, DeviceKind, PowerLevel};

        let mut state = AppState::default();
        for (id, name) in [(FIRST, "Pixel 7a"), (SECOND, "V2443A")] {
            state.devices.push(DeviceView {
                id,
                info: DeviceInfo {
                    name: name.into(),
                    kind: DeviceKind::Phone,
                    os: "android".into(),
                    os_ver: "15".into(),
                    model: None,
                    accent: None,
                    screen: None,
                    install_id: None,
                    app: None,
                },
                paired_at: 0,
                link: LinkState::Online { path: ConnectionPath::Lan, rtt_ms: 4 },
                battery: None,
                power: PowerLevel::Basic,
                reconnect: true,
                removed_by_peer: false,
                bluetooth_only: Default::default(),
                sleeps: false,
                asleep: false,
                proximity: None,
            });
            state.matrices.insert(
                id,
                CapabilityMatrix {
                    device: id,
                    features: [("mirroring.sound", FeatureState::Available)].into(),
                },
            );
        }
        assert_eq!(sharing_phone(&state, SECOND), Some((SECOND, "V2443A".into())));
        state.devices[1].link = LinkState::Offline { last_seen: None };
        assert_eq!(sharing_phone(&state, SECOND), None);
        state.devices[1].link = LinkState::Online { path: ConnectionPath::Lan, rtt_ms: 4 };
        state.matrices.remove(&SECOND);
        assert_eq!(sharing_phone(&state, SECOND), None);
        assert_eq!(sharing_phone(&state, FIRST), Some((FIRST, "Pixel 7a".into())));
    }

    #[test]
    fn the_volume_scales_the_sound_and_leaves_it_alone_at_full() {
        let samples: Vec<u8> =
            [1000i16, -1000, i16::MAX, i16::MIN].iter().flat_map(|s| s.to_le_bytes()).collect();
        let mut full = samples.clone();
        scale(&mut full, 100);
        assert_eq!(full, samples);
        let mut half = samples.clone();
        scale(&mut half, 50);
        let half: Vec<i16> = half.as_chunks::<2>().0.iter().map(|b| i16::from_le_bytes(*b)).collect();
        assert_eq!(half, [250, -250, 8192, -8192]);
        let mut silent = samples;
        scale(&mut silent, 0);
        assert!(silent.iter().all(|&b| b == 0));
    }

    #[test]
    fn each_phone_shows_only_its_own_sound_state() {
        for phase in [Phase::Asking, Phase::Playing] {
            let first = Session { device: FIRST, request: 0, phase, quiet: false };
            let second = Session { device: SECOND, request: 1, phase, quiet: false };
            assert_eq!(state_for(Some(first), &SECOND), "off");
            assert_eq!(state_for(Some(second), &FIRST), "off");
            let expected = if phase == Phase::Asking { "asking" } else { "playing" };
            assert_eq!(state_for(Some(second), &SECOND), expected);
        }
        assert_eq!(state_for(None, &SECOND), "off");
    }

    #[test]
    fn app_windows_quiet_request_shows_nothing_until_the_sound_plays() {
        // The phone doesn't ask its user for app windows' sound (#1061), so
        // Home doesn't say to allow it, and turning it on there asks again.
        let quiet = Session { device: SECOND, request: 1, phase: Phase::Asking, quiet: true };
        assert!(quiet.waiting_quietly());
        assert_eq!(state_for(Some(quiet), &SECOND), "off");
        let playing = Session { phase: Phase::Playing, ..quiet };
        assert!(!playing.waiting_quietly());
        assert_eq!(state_for(Some(playing), &SECOND), "playing");
        // Turned on here, it may ask: that shows.
        let asked = Session { quiet: false, ..quiet };
        assert!(!asked.waiting_quietly());
        assert_eq!(state_for(Some(asked), &SECOND), "asking");
    }

    #[test]
    fn turning_the_sound_on_ends_an_old_mute() {
        assert!(ends_mute(false, true));
        // Coming along with app windows, it stays as their button says.
        assert!(!ends_mute(true, true));
        assert!(!ends_mute(false, false));
    }

    #[test]
    fn old_phone_callbacks_and_stop_do_not_clear_the_selected_phone() {
        let first = Session { device: FIRST, request: 0, phase: Phase::Playing, quiet: false };
        let second = Session { device: SECOND, request: 1, phase: Phase::Asking, quiet: false };
        let mut active = Some(second);
        assert!(!replace_current(&mut active, first, None));
        assert!(!replace_current(&mut active, first, Some(first)));
        assert_eq!(active, Some(second));
        let playing = Session { phase: Phase::Playing, ..second };
        assert!(replace_current(&mut active, second, Some(playing)));
        assert_eq!(state_for(active, &SECOND), "playing");
        assert!(replace_current(&mut active, second, None));
        assert_eq!(active, None);
    }

    #[test]
    fn switching_back_does_not_accept_callbacks_from_the_old_request() {
        let old = Session { device: FIRST, request: 0, phase: Phase::Asking, quiet: false };
        let new = Session { request: 2, ..old };
        let mut active = Some(new);
        // A late error, end-of-stream, or timeout from the earlier request.
        assert!(!replace_current(&mut active, old, None));
        // A late audio format must not mark the new request as playing.
        assert!(!replace_current(&mut active, old, Some(Session { phase: Phase::Playing, ..old })));
        assert_eq!(active, Some(new));
    }

    #[test]
    fn only_the_phone_saying_it_could_not_ask_points_at_the_phone() {
        // What core makes of the phone's `INTERNAL: the phone couldn't ask` (#1327).
        let asked = start_problem(&Error::Protocol("INTERNAL: the phone couldn't ask".into()), "GT Pro");
        assert!(asked.starts_with("GT Pro couldn't ask"), "{asked}");
        assert!(asked.contains("Elevated") && asked.contains("notifications"), "{asked}");
        // Nothing else blames the phone's notifications or repeats its reason.
        for e in [
            Error::Timeout,
            Error::Network("reset".into()),
            Error::Protocol("INTERNAL: invalid mirroring options".into()),
            Error::Internal("x".into()),
        ] {
            let said = start_problem(&e, "GT Pro");
            assert_eq!(said, "GT Pro didn't start sharing its sound. Try again.");
        }
        assert!(start_problem(&Error::Denied, "GT Pro").contains("turned off"));
        assert!(start_problem(&Error::Unsupported, "GT Pro").contains("Update NectarLink on GT Pro"));
        assert!(start_problem(&Error::Offline, "GT Pro").contains("isn't connected"));
    }
}
