// SPDX-License-Identifier: MPL-2.0
//! One phone's or tablet's screen on another one (docs/protocol/mirror.md
//! §10, #1775).
//!
//! `mirror.*` is for a PC ([`crate::features`]' roles). Between two phones a
//! few of its messages come through here instead, and only for what this
//! module knows of: a question that's open, or a view somebody allowed on the
//! phone that's shown. The `mirroring` switch says nothing about another
//! phone, and there is no switch that allows a view beforehand.
//!
//! A device takes part in one view at a time, as the one that's shown or as
//! the one that looks. What ends it for the phone that's shown (it's locked,
//! nothing there says so any more, nobody touches it, the link isn't local any
//! more, the connection went, half an hour is over) is looked at here
//! again and again while it lasts ([`CHECK_EVERY`]), whatever the app does.

use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex, MutexGuard, Weak,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use nectarlink_protocol::{
    DeviceId, Envelope, ErrorCode, ProtocolError,
    messages::{
        MirrorInput, MirrorNotice, MirrorSession, MirrorStart, MirrorStop, mirror, mirror_keys, types,
    },
};
use tokio::sync::Notify;

use crate::{
    Error, MirrorStream, Result, events::NodeEvent, input_drops, node::Shared, remote::TokenBucket,
    session::Session,
};

/// The per-device switch that lets another phone or tablet ask for this one's
/// screen. On by default: it allows a question, never a view.
pub const TOGGLE: &str = "phone_screen";

/// What the Timeline calls a view, on the phone that's shown and on the
/// device that looks, and what its entries' `target` is.
pub(crate) const SHOWN_TITLE: &str = "Your screen on another device";
pub(crate) const SEEN_TITLE: &str = "Another device's screen";
pub(crate) const TIMELINE_TARGET: &str = "phone_screen";

/// How long a question waits for an answer, and after a yes, how long Android's
/// own question does.
pub const ANSWER_TIME: Duration = Duration::from_secs(60);

/// How long a view lasts at most. To go on, the device asks again.
pub const MAX_VIEW: Duration = Duration::from_secs(30 * 60);

/// How long a device waits before it may ask again: after its first no in a
/// row, the second, and every one after that. A yes starts it over, and Stop
/// is a no.
const PAUSES: [Duration; 3] =
    [Duration::from_secs(60), Duration::from_secs(5 * 60), Duration::from_secs(30 * 60)];

/// Questions in a row that may go away unanswered (the other side cancelled,
/// or its connection went) before they count as a no.
const TAKEN_BACK: u32 = 3;

/// How often a question or a view is held against what it needs: this phone
/// unlocked and saying who looks, a direct local link, the connection it began
/// on.
const CHECK_EVERY: Duration = Duration::from_millis(500);

/// How long a viewer waits for an answer: longer than both questions together.
const VIEWER_GIVES_UP: Duration = Duration::from_secs(150);

/// How long the reason of an ended view may take to arrive after its picture stopped.
const REASON_TIME: Duration = Duration::from_millis(700);

/// Taps and keys taken from a viewer: a second's worth at once, then a second.
/// Ten fingers at 60 moves a second fit in it.
const INPUT_RATE: f64 = 800.0;

/// The picture a viewer asks for.
const FPS: u32 = 60;
const BITRATE: u32 = 8_000_000;
/// Its longer side, at most.
pub const MAX_SIZE: u32 = 1920;
const MIN_SIZE: u32 = 480;

/// The keys a viewer may press. Not `lock`, which ends the view, nor the
/// notification shade's.
const KEYS: &[&str] = &[
    mirror_keys::BACK,
    mirror_keys::HOME,
    mirror_keys::RECENTS,
    mirror_keys::ENTER,
    mirror_keys::BACKSPACE,
    mirror_keys::DELETE,
    mirror_keys::LEFT,
    mirror_keys::RIGHT,
    mirror_keys::UP,
    mirror_keys::DOWN,
    mirror_keys::TAB,
];

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Why a view of a phone's screen didn't start, or ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PhoneScreenEnd {
    /// Someone said no on the phone.
    Refused,
    /// Nobody answered there.
    NoAnswer,
    /// It's locked, or was locked meanwhile.
    Locked,
    /// It was stopped on the phone that's shown.
    Stopped,
    /// It ended by itself: [`MAX_VIEW`] is over, or nobody touched the phone
    /// itself for as long as its screen stays on.
    TimeUp,
    /// The viewer left.
    Left,
    /// The two aren't connected directly on one network.
    NotLocal,
    /// The phone couldn't capture its screen.
    Failed,
    /// The connection went.
    Lost,
    /// It was asked too often: a pause runs after each no.
    Paused,
    /// It shows its screen to another device, or looks at one.
    Busy,
    /// It looks at this device's screen, or this device shows its own.
    SeesYours,
    /// It has no way to put the question up now.
    CantAsk,
    /// It doesn't let this device ask.
    Off,
    /// Its app is from before this.
    TooOld,
}

impl PhoneScreenEnd {
    /// The code `mirror.notice` carries to the viewer; `None` for what the
    /// other side finds out by itself.
    fn notice(self) -> Option<&'static str> {
        Some(match self {
            Self::Refused => mirror::NOTICE_PHONE_REFUSED,
            Self::NoAnswer => mirror::NOTICE_PHONE_NO_ANSWER,
            Self::Locked => mirror::NOTICE_PHONE_LOCKED,
            Self::Stopped => mirror::NOTICE_PHONE_STOPPED,
            Self::TimeUp => mirror::NOTICE_PHONE_TIME_UP,
            Self::NotLocal => mirror::NOTICE_PHONE_NOT_LOCAL,
            Self::Failed => mirror::NOTICE_PHONE_CAPTURE_FAILED,
            _ => return None,
        })
    }

    fn from_notice(code: &str) -> Option<Self> {
        [
            Self::Refused,
            Self::NoAnswer,
            Self::Locked,
            Self::Stopped,
            Self::TimeUp,
            Self::NotLocal,
            Self::Failed,
        ]
        .into_iter()
        .find(|why| why.notice() == Some(code))
    }

    /// The answer to a question that isn't put up.
    fn refusal(self) -> Envelope {
        let other = |code: &str| ErrorCode::Other(code.into());
        let (code, why) = match self {
            Self::Locked => (other(mirror::ERR_PHONE_LOCKED), "this phone is locked"),
            Self::NotLocal => (other(mirror::ERR_NOT_LOCAL), "only on the same network"),
            Self::Paused => (other(mirror::ERR_ASK_LATER), "asked too often"),
            Self::SeesYours => (other(mirror::ERR_VIEWS_YOU), "this phone sees yours"),
            Self::CantAsk => (other(mirror::ERR_CANT_ASK), "this phone can't ask its user now"),
            Self::Busy => (ErrorCode::Busy, "this phone shows or sees another screen"),
            Self::Off => (ErrorCode::Denied, "this device may not ask"),
            _ => (ErrorCode::Unsupported, "this device doesn't show its screen to a phone"),
        };
        Envelope::error(code, why)
    }

    fn from_refusal(code: &ErrorCode) -> Option<Self> {
        match code {
            ErrorCode::Busy => Some(Self::Busy),
            ErrorCode::Denied => Some(Self::Off),
            ErrorCode::Unsupported => Some(Self::TooOld),
            ErrorCode::Other(code) => {
                [Self::Locked, Self::NotLocal, Self::Paused, Self::SeesYours, Self::CantAsk]
                    .into_iter()
                    .find(|why| matches!(why.refusal_code(), ErrorCode::Other(own) if own == *code))
            }
            _ => None,
        }
    }

    fn refusal_code(self) -> ErrorCode {
        ErrorCode::Other(
            match self {
                Self::Locked => mirror::ERR_PHONE_LOCKED,
                Self::NotLocal => mirror::ERR_NOT_LOCAL,
                Self::Paused => mirror::ERR_ASK_LATER,
                Self::SeesYours => mirror::ERR_VIEWS_YOU,
                _ => mirror::ERR_CANT_ASK,
            }
            .into(),
        )
    }

    /// The word the log uses.
    pub fn code(self) -> &'static str {
        match self {
            Self::Refused => "refused",
            Self::NoAnswer => "no_answer",
            Self::Locked => "locked",
            Self::Stopped => "stopped",
            Self::TimeUp => "time_up",
            Self::Left => "left",
            Self::NotLocal => "not_local",
            Self::Failed => "failed",
            Self::Lost => "lost",
            Self::Paused => "paused",
            Self::Busy => "busy",
            Self::SeesYours => "sees_yours",
            Self::CantAsk => "cant_ask",
            Self::Off => "off",
            Self::TooOld => "too_old",
        }
    }
}

/// Another phone's question, for this phone's user.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PhoneScreenQuestion {
    /// The number of this question, which its answer names.
    pub ask: u64,
    /// The longer side of the picture, at most.
    pub max_size: u32,
    pub fps: u32,
    pub bitrate: u32,
}

/// What became of a [`PhoneScreenQuestion`] handed to the platform.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PhoneScreenAsk {
    /// It's up. The answer comes with [`crate::Node::phone_screen_answer`].
    Asking,
    /// The screen is shared already, with a PC.
    Busy,
    /// Nothing can be shown now.
    CantAsk,
}

/// How the phone that's asked or shown is right now, by its app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PhoneScreenLook {
    /// Unlocked, and it can say who looks.
    Ready,
    /// It's locked, its screen is off, or another of its users is in front.
    Locked,
    /// It can't say who sees its screen, so nobody may.
    NoSign,
    /// Only the viewer touched it for as long as its screen stays on by itself.
    Untouched,
}

/// How far a question got on the phone it's about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    /// The question is up.
    Asked,
    /// Someone tapped Allow; Android asks now.
    Allowed,
    /// The picture is on its way.
    Shown,
}

/// This phone's own screen, asked for or shown.
#[derive(Debug)]
struct Shown {
    peer: DeviceId,
    ask: u64,
    /// The connection it was asked over. A yes is for this one only.
    conn: usize,
    step: Step,
    /// When `step` began.
    since: Instant,
    input: TokenBucket,
    over: Arc<Notify>,
}

/// Another phone's screen, asked for or shown here.
#[derive(Debug, Clone, Copy)]
struct Seen {
    peer: DeviceId,
    ask: u64,
    /// Its picture came: no other stream counts for this ask.
    arrived: bool,
}

/// A device's questions that weren't answered with a yes.
#[derive(Debug, Default)]
struct Noes {
    /// In a row.
    count: usize,
    taken_back: u32,
    until: Option<Instant>,
}

impl Noes {
    fn said(&mut self, now: Instant) {
        let pause = PAUSES[self.count.min(PAUSES.len() - 1)];
        self.count += 1;
        self.taken_back = 0;
        self.until = Some(now + pause);
    }

    fn taken_back(&mut self, now: Instant) {
        self.taken_back += 1;
        if self.taken_back >= TAKEN_BACK {
            self.said(now);
        }
    }

    fn paused(&self, now: Instant) -> bool {
        self.until.is_some_and(|until| now < until)
    }
}

#[derive(Debug, Default)]
pub(crate) struct PhoneScreens {
    shown: Option<Shown>,
    seen: Option<Seen>,
    /// Kept while the app runs, also when the device goes away and comes back.
    noes: HashMap<DeviceId, Noes>,
    /// Tests only: every connection counts as one through the internet.
    #[cfg(feature = "test-support")]
    pub(crate) far: bool,
}

impl PhoneScreens {
    #[cfg(feature = "test-support")]
    pub(crate) fn on_another_connection(&mut self) {
        if let Some(shown) = &mut self.shown {
            shown.conn = shown.conn.wrapping_add(1);
        }
    }

    /// Puts a question up for `peer`, or says why not.
    fn ask(
        &mut self,
        peer: DeviceId,
        conn: usize,
        ask: u64,
        now: Instant,
    ) -> std::result::Result<Arc<Notify>, PhoneScreenEnd> {
        if let Some(seen) = &self.seen {
            return Err(if seen.peer == peer { PhoneScreenEnd::SeesYours } else { PhoneScreenEnd::Busy });
        }
        if self.shown.is_some() {
            return Err(PhoneScreenEnd::Busy);
        }
        if self.noes.get(&peer).is_some_and(|noes| noes.paused(now)) {
            return Err(PhoneScreenEnd::Paused);
        }
        let over = Arc::new(Notify::new());
        let input = TokenBucket::new(INPUT_RATE, INPUT_RATE, now);
        self.shown =
            Some(Shown { peer, ask, conn, step: Step::Asked, since: now, input, over: over.clone() });
        Ok(over)
    }

    /// Whether `peer`'s question is up and waits for Allow or Android's own.
    fn waits_for(&self, peer: &DeviceId) -> bool {
        self.shown.as_ref().is_some_and(|s| s.peer == *peer && s.step != Step::Shown)
    }

    fn shows_to(&self, peer: &DeviceId) -> bool {
        self.shown.as_ref().is_some_and(|s| s.peer == *peer && s.step == Step::Shown)
    }

    /// Moves `ask` from one step to the next. False when it isn't there any more.
    fn step(&mut self, ask: u64, from: Step, to: Step, now: Instant) -> bool {
        let Some(shown) = self.shown.as_mut().filter(|s| s.ask == ask && s.step == from) else {
            return false;
        };
        (shown.step, shown.since) = (to, now);
        if to == Step::Shown {
            let peer = shown.peer;
            self.noes.remove(&peer);
        }
        true
    }

    /// Takes away what's shown or asked, `ask` or whatever it is, and counts it.
    fn end(&mut self, ask: Option<u64>, why: PhoneScreenEnd, now: Instant) -> Option<Shown> {
        if ask.is_some_and(|ask| self.shown.as_ref().is_none_or(|s| s.ask != ask)) {
            return None;
        }
        let shown = self.shown.take()?;
        let noes = self.noes.entry(shown.peer).or_default();
        match (shown.step, why) {
            // Stop on this phone is a no to going on.
            (Step::Shown, PhoneScreenEnd::Stopped) => noes.said(now),
            (Step::Shown, _) => {}
            (_, PhoneScreenEnd::Refused | PhoneScreenEnd::NoAnswer) => noes.said(now),
            (_, PhoneScreenEnd::Left | PhoneScreenEnd::Lost | PhoneScreenEnd::Locked) => noes.taken_back(now),
            _ => {}
        }
        shown.over.notify_one();
        Some(shown)
    }
}

/// The one kind of `mirror.start` a phone sends another: its screen, without
/// sound, a power setting, an app or anything else.
fn start_options(max_size: u32) -> MirrorStart {
    MirrorStart {
        max_size: max_size.clamp(MIN_SIZE, MAX_SIZE),
        fps: FPS,
        bitrate: BITRATE,
        audio: false,
        session: mirror::SCREEN,
        app: None,
        stay_awake: false,
        screen_off: false,
        watch: None,
        sound_only: false,
        display: None,
        app_user: None,
        window: None,
        no_prompt: false,
        notification_key: None,
        camera: false,
        monitor: None,
        continue_open: false,
        run: None,
    }
}

/// Whether `options` asks for the screen and nothing else.
fn is_plain(options: &MirrorStart) -> bool {
    let MirrorStart {
        max_size: _,
        fps: _,
        bitrate: _,
        audio,
        session,
        app,
        stay_awake,
        screen_off,
        watch,
        sound_only,
        display,
        app_user,
        window,
        no_prompt,
        notification_key,
        camera,
        monitor,
        continue_open,
        run: _,
    } = options;
    options.is_valid()
        && *session == mirror::SCREEN
        && !(*audio || *stay_awake || *screen_off || *sound_only || *no_prompt || *camera || *continue_open)
        && app.is_none()
        && watch.is_none()
        && display.is_none()
        && app_user.is_none()
        && window.is_none()
        && notification_key.is_none()
        && monitor.is_none()
}

/// Whether a viewer may send `input`: fingers, text, and [`KEYS`].
fn is_viewer_input(input: &MirrorInput) -> bool {
    input.is_valid()
        && match input {
            MirrorInput::Touch { .. } | MirrorInput::Text { .. } => true,
            MirrorInput::Key { key } => KEYS.contains(&key.as_str()),
            MirrorInput::Scroll { .. } | MirrorInput::Gamepad { .. } | MirrorInput::Mouse { .. } => false,
        }
}

/// How this phone is, by its app. One that can't say is locked.
async fn look(shared: &Shared) -> PhoneScreenLook {
    let platform = shared.platform.clone();
    tokio::task::spawn_blocking(move || platform.phone_screen_look()).await.unwrap_or(PhoneScreenLook::Locked)
}

/// Whether `session` runs directly between the two on one network, or over a
/// cable: not through a relay, a tailnet, the internet or Bluetooth. By the
/// same reading of the networks as unlocking a PC.
async fn is_local(shared: &Shared, session: &Session) -> bool {
    #[cfg(feature = "test-support")]
    if lock(&shared.phone_screens).far {
        return false;
    }
    if session.on_bluetooth() {
        return false;
    }
    shared.local_nets.settled_for_unlock().await;
    session
        .selected_ip_path()
        .is_some_and(|(addr, usb)| usb || shared.is_unlock_local_ip(&session.peer, addr.ip()))
}

impl Shared {
    /// Whether a phone or tablet's `mirror.*` message comes through (the roles
    /// alone refuse them all): asking, always; the rest only as part of a
    /// question or a view this device knows of.
    pub(crate) fn phone_screen_takes(&self, peer: &DeviceId, t: &str) -> bool {
        let screens = lock(&self.phone_screens);
        let shown = screens.shown.as_ref().is_some_and(|s| s.peer == *peer);
        let seen = screens.seen.is_some_and(|s| s.peer == *peer);
        match t {
            types::MIRROR_START => true,
            types::MIRROR_STOP => shown || seen,
            types::MIRROR_NOTICE => seen,
            types::MIRROR_KEYFRAME | types::MIRROR_INPUT => screens.shows_to(peer),
            _ => false,
        }
    }

    /// Whether a video stream from a phone or tablet comes through: only the
    /// one this device asked for and hasn't got.
    pub(crate) fn phone_screen_takes_stream(&self, peer: &DeviceId, svc: &str) -> bool {
        svc == mirror::SERVICE
            && lock(&self.phone_screens).seen.is_some_and(|s| s.peer == *peer && !s.arrived)
    }

    /// Whether `peer` waits for an answer here. Until then nothing it does to
    /// this phone counts, its touchpad included: it could answer for itself.
    pub(crate) fn phone_screen_waits_for(&self, peer: &DeviceId) -> bool {
        lock(&self.phone_screens).waits_for(peer)
    }

    /// Whether this phone's screen is shown to another phone, or its user just allowed that. A
    /// question nobody answered keeps no PC out: anyone could hold it up for a minute that way.
    pub(crate) fn phone_screen_shown(&self) -> bool {
        lock(&self.phone_screens).shown.as_ref().is_some_and(|s| s.step != Step::Asked)
    }

    /// Whether `peer` may be sent this phone's screen now.
    pub(crate) fn phone_screen_may_send(&self, peer: &DeviceId) -> bool {
        lock(&self.phone_screens).shown.as_ref().is_some_and(|s| s.peer == *peer && s.step != Step::Asked)
    }

    /// Ends the question or view `ask`, or whichever there is: the picture
    /// first, then the app's capture, then `peer` hears why.
    pub(crate) fn end_phone_screen(&self, ask: Option<u64>, why: PhoneScreenEnd) -> bool {
        let Some(shown) = lock(&self.phone_screens).end(ask, why, Instant::now()) else { return false };
        let peer = shown.peer;
        self.end_mirror_sends(&peer);
        tracing::info!(peer = %peer.short(), reason = why.code(), "showing this screen to a phone is over");
        let platform = self.platform.clone();
        drop(self.runtime.spawn_blocking(move || platform.phone_screen_over(&peer, shown.ask, why)));
        // Not even looked for when there's nothing to say: a lost connection is ended with the
        // sessions locked. So `Lost` must never get a notice.
        if let Some(code) = why.notice()
            && let Some(session) = self.session(&peer)
        {
            self.runtime.spawn(async move {
                let _ = crate::mirror::notice(&session, mirror::SCREEN, code, None).await;
            });
        }
        true
    }

    /// Ends what `peer` has to do with it, on either side (with the sessions locked, only for a
    /// reason without a notice): the switch went
    /// off, the connection went or it was unpaired.
    pub(crate) fn end_phone_screen_with(&self, peer: &DeviceId, why: PhoneScreenEnd) {
        let (shown, seen) = {
            let screens = lock(&self.phone_screens);
            (
                screens.shown.as_ref().filter(|s| s.peer == *peer).map(|s| s.ask),
                screens.seen.filter(|s| s.peer == *peer).map(|s| s.ask),
            )
        };
        if let Some(ask) = shown {
            self.end_phone_screen(Some(ask), why);
        }
        if let Some(ask) = seen {
            self.end_seen_phone(ask, why);
        }
    }

    /// `peer` may not ask any more: a question of its goes away, and so does its view.
    pub(crate) fn end_phone_screen_shown_to(&self, peer: &DeviceId) {
        let ask = lock(&self.phone_screens).shown.as_ref().filter(|s| s.peer == *peer).map(|s| s.ask);
        if let Some(ask) = ask {
            self.end_phone_screen(Some(ask), PhoneScreenEnd::Stopped);
        }
    }

    /// The other phone's screen (`ask`) is over here: the app hears it once.
    fn end_seen_phone(&self, ask: u64, why: PhoneScreenEnd) {
        let Some(seen) = ({
            let mut screens = lock(&self.phone_screens);
            if screens.seen.is_some_and(|s| s.ask == ask) { screens.seen.take() } else { None }
        }) else {
            return;
        };
        self.stop_showing(&seen.peer, mirror::SCREEN);
        tracing::info!(peer = %seen.peer.short(), reason = why.code(), "seeing a phone's screen is over");
        self.emit(NodeEvent::PhoneScreenOver { device: seen.peer, why });
    }

    /// `peer`'s video stream arrived. `None` when none was asked for, or it's
    /// the second one.
    pub(crate) fn phone_screen_arrives(self: &Arc<Self>, peer: &DeviceId) -> Option<Arriving> {
        let mut screens = lock(&self.phone_screens);
        let seen = screens.seen.as_mut().filter(|s| s.peer == *peer && !s.arrived)?;
        seen.arrived = true;
        Some(Arriving { shared: self.clone(), ask: seen.ask, lost: false })
    }
}

/// The picture of a phone's screen while it's shown here. Dropped, the view is
/// over: why may still be on its way ([`REASON_TIME`]).
pub(crate) struct Arriving {
    shared: Arc<Shared>,
    ask: u64,
    /// The connection went, and nothing more comes.
    pub(crate) lost: bool,
}

impl Drop for Arriving {
    fn drop(&mut self) {
        let (shared, ask) = (self.shared.clone(), self.ask);
        if self.lost {
            shared.end_seen_phone(ask, PhoneScreenEnd::Lost);
            return;
        }
        let runtime = shared.runtime.clone();
        runtime.spawn(async move {
            tokio::time::sleep(REASON_TIME).await;
            shared.end_seen_phone(ask, PhoneScreenEnd::Stopped);
        });
    }
}

fn next_ask() -> u64 {
    static ASKS: AtomicU64 = AtomicU64::new(1);
    ASKS.fetch_add(1, Ordering::Relaxed)
}

// ---- The phone that's shown ----

/// Handles `mirror.*` from another phone or tablet, once
/// [`Shared::phone_screen_takes`] let it through.
pub(crate) async fn handle(shared: &Arc<Shared>, session: &Arc<Session>, env: &Envelope) -> Result<bool> {
    let peer = session.peer;
    match env.t.as_str() {
        types::MIRROR_START => {
            let reply = asked(shared, session, env).await;
            session.send(reply.reply_to(env.id)).await?;
        }
        types::MIRROR_STOP => {
            let _: MirrorStop = env.body()?;
            let why = if lock(&shared.phone_screens).shown.is_some() {
                PhoneScreenEnd::Left
            } else {
                PhoneScreenEnd::Stopped
            };
            shared.end_phone_screen_with(&peer, why);
            session.send(Envelope::empty(types::OK).reply_to(env.id)).await?;
        }
        types::MIRROR_NOTICE => {
            let notice: MirrorNotice = env.body()?;
            if !notice.is_valid() || notice.session != mirror::SCREEN {
                return Ok(true);
            }
            if let Some(why) = PhoneScreenEnd::from_notice(&notice.code) {
                shared.end_phone_screen_with(&peer, why);
            } else if notice.code == mirror::NOTICE_INPUT_BLOCKED {
                shared.emit(NodeEvent::PhoneScreenTouchBlocked { device: peer });
            }
        }
        types::MIRROR_KEYFRAME => {
            let MirrorSession { session: mirroring } = env.body()?;
            if mirroring == mirror::SCREEN {
                let platform = shared.platform.clone();
                tokio::task::spawn_blocking(move || platform.mirror_keyframe_requested(&peer, mirroring));
            }
        }
        types::MIRROR_INPUT => {
            let input: MirrorInput = env.body()?;
            let MirrorSession { session: mirroring } = env.body()?;
            if let Some(reason) = input_refusal(shared, &peer, mirroring, &input) {
                input_drops::dropped(&peer, "screen", reason);
                return Ok(true);
            }
            let platform = shared.platform.clone();
            // Awaited, so fingers and keys keep their order.
            let _ = tokio::task::spawn_blocking(move || platform.phone_screen_input(&peer, input)).await;
        }
        _ => return Ok(false),
    }
    Ok(true)
}

/// Why a viewer's `input` isn't applied, if it isn't.
fn input_refusal(
    shared: &Shared,
    peer: &DeviceId,
    mirroring: u32,
    input: &MirrorInput,
) -> Option<&'static str> {
    if mirroring != mirror::SCREEN || !is_viewer_input(input) {
        return Some("invalid");
    }
    if !shared.we_offer(mirror::INPUT)
        || (matches!(input, MirrorInput::Touch { pointer: 1.., .. }) && !shared.we_offer(mirror::TOUCH_MULTI))
    {
        return Some("input_not_offered");
    }
    let mut screens = lock(&shared.phone_screens);
    let Some(shown) = screens.shown.as_mut().filter(|s| s.peer == *peer && s.step == Step::Shown) else {
        return Some("no_share");
    };
    (!shown.input.take(Instant::now())).then_some("rate_limited")
}

/// Another phone asks for this one's screen: the answer to its `mirror.start`.
async fn asked(shared: &Arc<Shared>, session: &Arc<Session>, env: &Envelope) -> Envelope {
    let peer = session.peer;
    let Some(options) = env.body::<MirrorStart>().ok().filter(is_plain) else {
        return Envelope::error(ErrorCode::BadMessage, "only the screen itself, without sound");
    };
    let offers = shared.store.peer_has_cap(&peer, mirror::VIEW_PHONE).unwrap_or(false);
    shared.prefer_hotspot(session).await;
    let refused = if !offers || !shared.we_offer(mirror::CAPTURE_PHONE) {
        Some(PhoneScreenEnd::TooOld)
    } else if !shared.toggle_on(&peer, TOGGLE) {
        Some(PhoneScreenEnd::Off)
    } else if !is_local(shared, session).await {
        Some(PhoneScreenEnd::NotLocal)
    } else {
        match look(shared).await {
            PhoneScreenLook::Locked => Some(PhoneScreenEnd::Locked),
            PhoneScreenLook::NoSign => Some(PhoneScreenEnd::CantAsk),
            PhoneScreenLook::Ready | PhoneScreenLook::Untouched => None,
        }
    };
    if let Some(why) = refused {
        tracing::info!(peer = %peer.short(), reason = why.code(), "a phone may not ask for this screen now");
        return why.refusal();
    }
    let ask = next_ask();
    let over = match lock(&shared.phone_screens).ask(peer, session.conn.stable_id(), ask, Instant::now()) {
        Ok(over) => over,
        Err(why) => {
            tracing::info!(peer = %peer.short(), reason = why.code(), "not asking about this screen");
            return why.refusal();
        }
    };
    let question = PhoneScreenQuestion {
        ask,
        max_size: options.max_size.clamp(MIN_SIZE, MAX_SIZE),
        fps: options.fps.min(FPS),
        bitrate: options.bitrate.min(BITRATE),
    };
    let platform = shared.platform.clone();
    let up = tokio::task::spawn_blocking(move || platform.phone_screen_asked(&peer, question))
        .await
        .unwrap_or(PhoneScreenAsk::CantAsk);
    let why = match up {
        PhoneScreenAsk::Asking => {
            tokio::spawn(watch(Arc::downgrade(shared), ask, over));
            if lock(&shared.phone_screens).shown.as_ref().is_none_or(|s| s.ask != ask) {
                // Taken back while it went up: the app may have heard that first.
                let platform = shared.platform.clone();
                drop(tokio::task::spawn_blocking(move || {
                    platform.phone_screen_over(&peer, ask, PhoneScreenEnd::Left);
                }));
            }
            return Envelope::error(ErrorCode::Other(mirror::ERR_ASKING.into()), "asking this phone's user");
        }
        PhoneScreenAsk::Busy => PhoneScreenEnd::Busy,
        PhoneScreenAsk::CantAsk => PhoneScreenEnd::CantAsk,
    };
    // Nobody saw it: it counts as nothing.
    let _ = lock(&shared.phone_screens).end(Some(ask), why, Instant::now());
    tracing::info!(peer = %peer.short(), reason = why.code(), "couldn't ask about this screen");
    why.refusal()
}

/// Holds the question or view `ask` against what it needs until it's over.
async fn watch(shared: Weak<Shared>, ask: u64, over: Arc<Notify>) {
    loop {
        tokio::select! {
            () = over.notified() => return,
            () = tokio::time::sleep(CHECK_EVERY) => {}
        }
        let Some(shared) = shared.upgrade() else { return };
        let Some((peer, conn, step, since)) = ({
            let screens = lock(&shared.phone_screens);
            screens.shown.as_ref().filter(|s| s.ask == ask).map(|s| (s.peer, s.conn, s.step, s.since))
        }) else {
            return;
        };
        if let Some(why) = must_end(&shared, &peer, conn, step, since).await {
            shared.end_phone_screen(Some(ask), why);
            return;
        }
    }
}

/// Why a question or view can't go on, if it can't.
async fn must_end(
    shared: &Shared,
    peer: &DeviceId,
    conn: usize,
    step: Step,
    since: Instant,
) -> Option<PhoneScreenEnd> {
    // A connection that took its place wasn't said yes to.
    let Some(session) = shared.session(peer).filter(|s| s.conn.stable_id() == conn) else {
        return Some(PhoneScreenEnd::Lost);
    };
    if let Some(why) = looked(look(shared).await, step) {
        return Some(why);
    }
    if !is_local(shared, &session).await {
        return Some(PhoneScreenEnd::NotLocal);
    }
    let streams = lock(&shared.mirror_sends).contains_key(peer);
    ran_out(step, since.elapsed(), streams)
}

/// Why `step` can't go on with the phone as it is.
fn looked(look: PhoneScreenLook, step: Step) -> Option<PhoneScreenEnd> {
    match (look, step) {
        (PhoneScreenLook::Locked, _) => Some(PhoneScreenEnd::Locked),
        // Whoever turned the sign off, the viewer perhaps: nobody may look without it.
        (PhoneScreenLook::NoSign, Step::Shown) => Some(PhoneScreenEnd::Stopped),
        (PhoneScreenLook::NoSign, _) => Some(PhoneScreenEnd::Failed),
        (PhoneScreenLook::Untouched, Step::Shown) => Some(PhoneScreenEnd::TimeUp),
        (PhoneScreenLook::Ready | PhoneScreenLook::Untouched, _) => None,
    }
}

/// Why `step` can't go on after `lasted`: nobody answered, the picture ended,
/// or it was long enough.
fn ran_out(step: Step, lasted: Duration, streams: bool) -> Option<PhoneScreenEnd> {
    match step {
        Step::Asked | Step::Allowed => (lasted >= ANSWER_TIME).then_some(PhoneScreenEnd::NoAnswer),
        Step::Shown if !streams => Some(PhoneScreenEnd::Failed),
        Step::Shown => (lasted >= MAX_VIEW).then_some(PhoneScreenEnd::TimeUp),
    }
}

/// Someone answered question `ask` on this phone. False when a yes doesn't
/// count: it isn't open any more, or the phone is locked.
pub(crate) async fn answer(shared: &Shared, ask: u64, yes: bool) -> bool {
    if !yes {
        shared.end_phone_screen(Some(ask), PhoneScreenEnd::Refused);
        return false;
    }
    if let Some(why) = looked(look(shared).await, Step::Asked) {
        shared.end_phone_screen(Some(ask), why);
        return false;
    }
    lock(&shared.phone_screens).step(ask, Step::Asked, Step::Allowed, Instant::now())
}

/// Opens the video stream for `ask`, which was said yes to and which Android
/// lets this phone capture.
pub(crate) async fn open(shared: &Arc<Shared>, ask: u64) -> Result<MirrorStream> {
    let Some((peer, conn)) = ({
        let screens = lock(&shared.phone_screens);
        screens.shown.as_ref().filter(|s| s.ask == ask && s.step == Step::Allowed).map(|s| (s.peer, s.conn))
    }) else {
        return Err(Error::Denied);
    };
    if let Some(why) = must_end(shared, &peer, conn, Step::Allowed, Instant::now()).await {
        shared.end_phone_screen(Some(ask), why);
        return Err(Error::Denied);
    }
    let session = shared.session(&peer).filter(|s| s.conn.stable_id() == conn).ok_or(Error::Offline)?;
    let stream = crate::mirror::open(shared, &session, false, None).await?;
    if !lock(&shared.phone_screens).step(ask, Step::Allowed, Step::Shown, Instant::now()) {
        stream.close();
        return Err(Error::Denied);
    }
    Ok(stream)
}

// ---- The device that looks ----

/// Asks the phone on `session` for its screen, at most `max_size` pixels long.
/// `None` once it asks its user: the picture follows a yes, and
/// [`NodeEvent::PhoneScreenOver`] anything else.
pub(crate) async fn ask(
    shared: &Arc<Shared>,
    session: &Session,
    max_size: u32,
) -> Result<Option<PhoneScreenEnd>> {
    let peer = session.peer;
    if !shared.both_phones(&peer) || !shared.we_offer(mirror::VIEW_PHONE) {
        return Err(Error::Unsupported);
    }
    // One from before this hears nothing of it.
    if !shared.store.peer_has_cap(&peer, mirror::CAPTURE_PHONE)? {
        return Ok(Some(PhoneScreenEnd::TooOld));
    }
    shared.prefer_hotspot(session).await;
    if !is_local(shared, session).await {
        return Ok(Some(PhoneScreenEnd::NotLocal));
    }
    let ask = next_ask();
    {
        // Noted before it's sent: two phones that ask each other at once both
        // hear that the other one is looking, and neither shows anything.
        let mut screens = lock(&shared.phone_screens);
        if let Some(shown) = &screens.shown {
            let asked = shown.step == Step::Asked;
            return Ok(Some(if asked { PhoneScreenEnd::Busy } else { PhoneScreenEnd::SeesYours }));
        }
        if screens.seen.is_some() {
            return Ok(Some(PhoneScreenEnd::Busy));
        }
        screens.seen = Some(Seen { peer, ask, arrived: false });
    }
    let answer = async {
        let env = Envelope::new(types::MIRROR_START, &start_options(max_size))?;
        match session.request(env, crate::session::REQUEST_TIMEOUT).await?.expect(types::OK) {
            Err(ProtocolError::Remote { code: ErrorCode::Other(code), .. }) if code == mirror::ERR_ASKING => {
                Ok(None)
            }
            Err(ProtocolError::Remote { code, msg }) => match PhoneScreenEnd::from_refusal(&code) {
                Some(why) => Ok(Some(why)),
                None => Err(Error::from(ProtocolError::Remote { code, msg })),
            },
            Err(e) => Err(Error::from(e)),
            // A phone always asks someone first.
            Ok(()) => Err(Error::Protocol("a phone's screen without a question".into())),
        }
    }
    .await;
    let still = {
        let mut screens = lock(&shared.phone_screens);
        let still = screens.seen.is_some_and(|s| s.ask == ask);
        if still && !matches!(answer, Ok(None)) {
            screens.seen = None;
        }
        still
    };
    if matches!(answer, Ok(None)) {
        if still {
            let weak = Arc::downgrade(shared);
            tokio::spawn(async move {
                tokio::time::sleep(VIEWER_GIVES_UP).await;
                let Some(shared) = weak.upgrade() else { return };
                let waits = lock(&shared.phone_screens).seen.is_some_and(|s| s.ask == ask && !s.arrived);
                if waits {
                    shared.end_seen_phone(ask, PhoneScreenEnd::NoAnswer);
                }
            });
        } else {
            // Left meanwhile, perhaps before the question was up there.
            let _ = crate::mirror::stop(session, mirror::SCREEN, None).await;
        }
    }
    answer
}

/// This device doesn't look at `peer`'s screen any more, or wait for it.
pub(crate) async fn leave(shared: &Shared, peer: DeviceId) {
    let ask = lock(&shared.phone_screens).seen.filter(|s| s.peer == peer).map(|s| s.ask);
    let Some(ask) = ask else { return };
    shared.end_seen_phone(ask, PhoneScreenEnd::Left);
    if let Some(session) = shared.session(&peer) {
        let _ = crate::mirror::stop(&session, mirror::SCREEN, None).await;
    }
}

/// A finger, a key or text for the phone shown here (not answered).
pub(crate) async fn input(shared: &Shared, session: &Session, input: MirrorInput) -> Result<()> {
    if !lock(&shared.phone_screens).seen.is_some_and(|s| s.peer == session.peer && s.arrived) {
        return Err(Error::Denied);
    }
    if !is_viewer_input(&input) {
        return Err(Error::Protocol("invalid input".into()));
    }
    let offers = |cap: &str| shared.store.peer_has_cap(&session.peer, cap).unwrap_or(false);
    if !offers(mirror::INPUT)
        || (matches!(input, MirrorInput::Touch { pointer: 1.., .. }) && !offers(mirror::TOUCH_MULTI))
    {
        return Err(Error::Unsupported);
    }
    session.send(nectarlink_protocol::messages::mirror_input_envelope(&input, mirror::SCREEN)?).await
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: DeviceId = DeviceId([1; 32]);
    const B: DeviceId = DeviceId([2; 32]);

    /// It's said with the sessions locked, where sending a notice would wait for itself.
    #[test]
    fn a_lost_connection_sends_no_notice() {
        assert_eq!(PhoneScreenEnd::Lost.notice(), None);
    }

    #[test]
    fn each_no_in_a_row_makes_the_next_question_wait_longer() {
        let mut screens = PhoneScreens::default();
        let mut now = Instant::now();
        for (n, pause) in PAUSES.into_iter().chain([PAUSES[2]]).enumerate() {
            let ask = n as u64;
            screens.ask(A, 0, ask, now).expect("asks");
            screens.end(Some(ask), PhoneScreenEnd::Refused, now).expect("was up");
            let early = now + pause - Duration::from_secs(1);
            assert_eq!(screens.ask(A, 0, 90, early).unwrap_err(), PhoneScreenEnd::Paused, "after no {n}");
            // Another device isn't held up by it.
            screens.ask(B, 0, 91, early).expect("asks");
            screens.end(Some(91), PhoneScreenEnd::CantAsk, early);
            now += pause;
        }
        screens.ask(A, 0, 100, now).expect("asks");
        assert!(screens.step(100, Step::Asked, Step::Allowed, now));
        assert!(screens.step(100, Step::Allowed, Step::Shown, now));
        screens.end(None, PhoneScreenEnd::Left, now).expect("was shown");
        screens.ask(A, 0, 101, now).expect("a yes starts it over");
    }

    #[test]
    fn stop_is_a_no_and_no_other_end_of_a_view_is() {
        let ends = [
            (PhoneScreenEnd::Stopped, true),
            (PhoneScreenEnd::Locked, false),
            (PhoneScreenEnd::TimeUp, false),
            (PhoneScreenEnd::Left, false),
            (PhoneScreenEnd::Lost, false),
            (PhoneScreenEnd::NotLocal, false),
            (PhoneScreenEnd::Failed, false),
        ];
        for (why, waits) in ends {
            let mut screens = PhoneScreens::default();
            let now = Instant::now();
            for ask in 0..u64::from(TAKEN_BACK) {
                screens.ask(A, 0, ask, now).expect("asks");
                assert!(screens.step(ask, Step::Asked, Step::Allowed, now));
                assert!(screens.step(ask, Step::Allowed, Step::Shown, now));
                screens.end(None, why, now).expect("was shown");
                if waits {
                    break;
                }
            }
            assert_eq!(screens.ask(A, 0, 9, now).is_err(), waits, "{why:?}");
            screens.end(Some(9), PhoneScreenEnd::CantAsk, now);
            screens.ask(A, 0, 10, now + PAUSES[0]).expect("a minute later");
        }
    }

    #[test]
    fn a_view_ends_with_the_lock_the_sign_and_nobody_there() {
        use PhoneScreenLook as Look;
        for step in [Step::Asked, Step::Allowed, Step::Shown] {
            assert_eq!(looked(Look::Ready, step), None);
            assert_eq!(looked(Look::Locked, step), Some(PhoneScreenEnd::Locked));
            assert!(looked(Look::NoSign, step).is_some(), "{step:?}");
        }
        assert_eq!(looked(Look::Untouched, Step::Shown), Some(PhoneScreenEnd::TimeUp));
        assert_eq!(looked(Look::Untouched, Step::Asked), None, "the last view's touches");
    }

    #[test]
    fn questions_taken_back_again_and_again_count_as_a_no() {
        for why in [PhoneScreenEnd::Left, PhoneScreenEnd::Lost, PhoneScreenEnd::Locked] {
            let mut screens = PhoneScreens::default();
            let now = Instant::now();
            for ask in 0..u64::from(TAKEN_BACK) {
                screens.ask(A, 0, ask, now).expect("asks");
                screens.end(Some(ask), why, now).expect("was up");
            }
            assert_eq!(screens.ask(A, 0, 9, now).unwrap_err(), PhoneScreenEnd::Paused, "{why:?}");
        }
    }

    #[test]
    fn a_question_only_goes_one_way_and_once() {
        let mut screens = PhoneScreens::default();
        let now = Instant::now();
        screens.ask(A, 0, 1, now).expect("asks");
        assert!(screens.waits_for(&A) && !screens.shows_to(&A) && !screens.waits_for(&B));
        assert!(!screens.step(1, Step::Allowed, Step::Shown, now), "nobody said yes");
        assert!(!screens.step(2, Step::Asked, Step::Allowed, now), "a yes to another question");
        assert!(screens.step(1, Step::Asked, Step::Allowed, now));
        assert!(!screens.step(1, Step::Asked, Step::Allowed, now), "the same yes again");
        assert!(screens.step(1, Step::Allowed, Step::Shown, now));
        assert!(screens.shows_to(&A) && !screens.shows_to(&B) && !screens.waits_for(&A));
        assert_eq!(screens.ask(B, 0, 3, now).unwrap_err(), PhoneScreenEnd::Busy, "one at a time");
        assert!(screens.end(Some(3), PhoneScreenEnd::Stopped, now).is_none(), "an older or other ask");
        assert!(screens.end(Some(1), PhoneScreenEnd::Stopped, now).is_some());
        assert!(!screens.step(1, Step::Allowed, Step::Shown, now), "over is over");
    }

    #[test]
    fn a_question_doesnt_wait_for_ever() {
        let early = ANSWER_TIME - Duration::from_millis(1);
        for step in [Step::Asked, Step::Allowed] {
            assert_eq!(ran_out(step, early, false), None);
            assert_eq!(ran_out(step, ANSWER_TIME, false), Some(PhoneScreenEnd::NoAnswer));
        }
        assert_eq!(ran_out(Step::Shown, Duration::ZERO, false), Some(PhoneScreenEnd::Failed));
    }

    #[test]
    fn a_view_lasts_half_an_hour_at_most() {
        assert_eq!(ran_out(Step::Shown, MAX_VIEW - Duration::from_millis(1), true), None);
        assert_eq!(ran_out(Step::Shown, MAX_VIEW, true), Some(PhoneScreenEnd::TimeUp));
        assert_eq!(MAX_VIEW, Duration::from_secs(1800));
    }

    #[test]
    fn a_device_that_looks_isnt_shown() {
        let mut screens =
            PhoneScreens { seen: Some(Seen { peer: A, ask: 1, arrived: true }), ..Default::default() };
        assert_eq!(screens.ask(A, 0, 2, Instant::now()).unwrap_err(), PhoneScreenEnd::SeesYours);
        assert_eq!(screens.ask(B, 0, 2, Instant::now()).unwrap_err(), PhoneScreenEnd::Busy);
    }

    #[test]
    fn every_reason_reaches_the_viewer_as_itself() {
        for why in [
            PhoneScreenEnd::Refused,
            PhoneScreenEnd::NoAnswer,
            PhoneScreenEnd::Locked,
            PhoneScreenEnd::Stopped,
            PhoneScreenEnd::NotLocal,
            PhoneScreenEnd::Failed,
        ] {
            assert_eq!(PhoneScreenEnd::from_notice(why.notice().expect("has a code")), Some(why));
        }
        assert_eq!(PhoneScreenEnd::from_notice(mirror::NOTICE_PC_REFUSED), None);
        for why in [
            PhoneScreenEnd::Locked,
            PhoneScreenEnd::NotLocal,
            PhoneScreenEnd::Paused,
            PhoneScreenEnd::SeesYours,
            PhoneScreenEnd::CantAsk,
            PhoneScreenEnd::Busy,
            PhoneScreenEnd::Off,
            PhoneScreenEnd::TooOld,
        ] {
            let Err(ProtocolError::Remote { code, .. }) = why.refusal().expect(types::OK) else {
                panic!("{why:?} isn't refused");
            };
            assert_eq!(PhoneScreenEnd::from_refusal(&code), Some(why));
        }
    }

    #[test]
    fn only_the_screen_itself_can_be_asked_for() {
        let plain = start_options(5000);
        assert!(is_plain(&plain));
        assert_eq!((plain.max_size, start_options(0).max_size), (MAX_SIZE, MIN_SIZE));
        for other in [
            MirrorStart { audio: true, ..plain.clone() },
            MirrorStart { audio: true, sound_only: true, ..plain.clone() },
            MirrorStart { stay_awake: true, ..plain.clone() },
            MirrorStart { screen_off: true, ..plain.clone() },
            MirrorStart { session: 1, app: Some("com.example.app".into()), ..plain.clone() },
            MirrorStart { watch: Some("player".into()), ..plain.clone() },
            MirrorStart { display: Some(1), ..plain.clone() },
            MirrorStart { window: Some("1:2:3".into()), ..plain.clone() },
            MirrorStart { camera: true, ..plain.clone() },
            MirrorStart { continue_open: true, ..plain.clone() },
        ] {
            assert!(!is_plain(&other), "{other:?}");
        }
    }

    #[test]
    fn a_viewer_sends_fingers_text_and_a_few_keys() {
        let key = |key: &str| MirrorInput::Key { key: key.into() };
        for name in ["back", "home", "recents", "enter", "backspace"] {
            assert!(is_viewer_input(&key(name)), "{name}");
        }
        for name in ["lock", "notifications", "keyboard_on", "keyboard_off", "copy", "send", "power"] {
            assert!(!is_viewer_input(&key(name)), "{name}");
        }
        assert!(is_viewer_input(&MirrorInput::Text { text: "hi".into() }));
        assert!(!is_viewer_input(&MirrorInput::Scroll { x: 0.5, y: 0.5, dx: 0.0, dy: 1.0, page: false }));
    }
}
