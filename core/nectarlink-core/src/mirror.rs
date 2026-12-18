// SPDX-License-Identifier: MPL-2.0
//! Screen mirroring (docs/protocol/mirror.md): a PC asks a phone for its
//! screen; once the phone's user agrees, the phone streams encoded video
//! on a stream of its own, which the PC decodes and shows.
//!
//! The phone side keeps latency low over throughput: when the network
//! can't keep up, frames are dropped (never queued for long) and the
//! encoder is asked for a keyframe to start clean from.
//!
//! When the PC asks for it and the phone can, the phone's sound comes on a
//! second stream (PCM), dropped rather than delayed in the same way.
//!
//! Each mirroring is a session the PC numbers: 0 for the phone's screen,
//! others for apps the phone runs on displays of their own (Elevated), each
//! in a window of its own on the PC.

use std::collections::VecDeque;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, AtomicU64, Ordering},
};
use std::time::{Duration, Instant};

use iroh::endpoint::{RecvStream, SendStream, VarInt};
use nectarlink_protocol::{
    DeviceId, Envelope, ErrorCode, MAX_FRAME_LEN, PacketKind,
    messages::{
        AppManage, AppsQuery, MirrorAudioConfig, MirrorConfig, MirrorDisplay, MirrorDisplays, MirrorInput,
        MirrorNotice, MirrorOpenNotification, MirrorPower, MirrorResize, MirrorRotate, MirrorSession,
        MirrorSound, MirrorStart, MirrorStop, MirrorVolume, MirrorWindow, MirrorWindows, PhoneApp, PhoneApps,
        PointerAt, PointerEdge, PointerEnter, PointerMove, PointerScreen, StreamHeader, app_manage, mirror,
        types,
    },
    read_video_packet, video_packet_header, write_frame,
};
use tokio::sync::mpsc;

use crate::{Error, Result, events::NodeEvent, node::Shared, session::Session};

/// The device toggle that allows phone-to-PC mirroring for a device.
pub(crate) const TOGGLE: &str = "mirroring";
/// The per-device toggle that allows PC-to-phone reverse mirroring (off by default).
pub const PC_MIRROR_TOGGLE: &str = "pc_mirror";
/// The per-device toggle that lets a phone view this PC's webcam (off by
/// default), apart from its screen: it allows viewing only, no control.
pub const PC_CAMERA_TOGGLE: &str = "pc_camera";

fn is_local_desktop(shared: &Shared) -> bool {
    let local = shared.local.read().unwrap_or_else(|e| e.into_inner());
    matches!(crate::features::role_of(&local.device), Some(crate::features::Role::Desktop))
}

pub(crate) fn pc_mirror_allowed(shared: &Shared, peer: &DeviceId) -> bool {
    shared.toggle_on(peer, PC_MIRROR_TOGGLE)
        || shared.pc_mirror_sessions.lock().unwrap_or_else(|e| e.into_inner()).contains(peer)
}

/// Whether `peer` may view this PC's webcam: always, or allowed once for this
/// connection.
pub(crate) fn pc_camera_allowed(shared: &Shared, peer: &DeviceId) -> bool {
    shared.toggle_on(peer, PC_CAMERA_TOGGLE)
        || shared.pc_camera_sessions.lock().unwrap_or_else(|e| e.into_inner()).contains(peer)
}
/// Packets waiting to go out, at most. Beyond this the network is behind:
/// sending more would only add delay.
const QUEUE: usize = 4;
/// The same for a stream that's held back (`Pacer`): enough to ride out a
/// short wait, as overflowing costs a keyframe, which is what's slow to send.
const PACED_QUEUE: usize = 8;
/// Sound packets waiting to go out, at most (each is a few milliseconds).
const AUDIO_QUEUE: usize = 24;
/// Video stops going out once the oldest packet not yet reported received is
/// this much later than a round trip takes. QUIC would take megabytes more, and
/// on a slow link that's many seconds between moving the pointer and seeing it.
const MAX_LAG: Duration = Duration::from_millis(250);
/// How long a measured round trip stays in use: long enough to span a busy
/// spell, short enough to notice a move from Wi-Fi to a relay.
const TRIP_MEMORY: Duration = Duration::from_secs(10);
/// Icons in a `mirror.apps` answer, at most, in bytes: the rest go without
/// (the answer stays well inside a frame).
const ICONS_BUDGET: usize = 768 * 1024;
/// Room a `mirror.apps` answer leaves in its frame, for the envelope around
/// it: [`fit_apps`] drops icons, then apps, until the rest fits.
const APPS_FRAME_MARGIN: usize = 16 * 1024;
/// How long a PC waits for a phone to do something to one of its apps: it
/// checks the result before it answers.
pub(crate) const APP_MANAGE_TIMEOUT: Duration = Duration::from_secs(20);
/// How long a PC waits for every app of a phone (`AppsQuery::all`): the
/// phone reads each one's name, hundreds of them.
const ALL_APPS_TIMEOUT: Duration = Duration::from_secs(30);

/// Why a phone didn't do what a PC asked of one of its apps
/// (`mirror.apps.manage`, #762), as its platform says.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AppManageRefusal {
    /// The phone's "Manage apps from this PC" switch is off for that PC.
    #[error("Manage apps from this PC is off on the phone")]
    SwitchOff,
    /// The phone never does that to this app.
    #[error("the phone doesn't do this to that app")]
    Protected,
    /// Not on this phone, or not on its Android.
    #[error("the phone can't do this")]
    Unsupported,
    /// It tried and it didn't work. The reason is for logs and never names
    /// the app.
    #[error("it didn't work: {0}")]
    Failed(String),
}

/// Why a PC's `mirror.apps.manage` didn't happen: the phone's own reasons,
/// which the PC tells its user, or any other error.
#[derive(Debug, thiserror::Error)]
pub enum AppManageError {
    /// "Manage apps from this PC" is off on the phone.
    #[error("Manage apps from this PC is off on the phone")]
    SwitchOff,
    /// The phone never does that to this app.
    #[error("the phone doesn't do this to that app")]
    Protected,
    #[error(transparent)]
    Other(#[from] Error),
}

impl AppManageError {
    /// The phone's answer, read: its own refusals by code, anything else as
    /// any other request's would be.
    pub(crate) fn from_reply(reply: &Envelope) -> std::result::Result<(), Self> {
        match reply.expect(types::OK) {
            Ok(()) => Ok(()),
            Err(nectarlink_protocol::ProtocolError::Remote { code: ErrorCode::Other(code), .. })
                if code == app_manage::SWITCH_OFF =>
            {
                Err(Self::SwitchOff)
            }
            Err(nectarlink_protocol::ProtocolError::Remote { code: ErrorCode::Other(code), .. })
                if code == app_manage::PROTECTED =>
            {
                Err(Self::Protected)
            }
            Err(e) => Err(Self::Other(e.into())),
        }
    }
}

/// What the PC's app gets of a mirroring stream. Called from the core's
/// threads; must return quickly (hand the work to a thread of its own).
pub trait MirrorSink: Send + Sync {
    /// The stream's format: first, and again when it changes.
    fn config(&self, config: MirrorConfig);
    /// Encoded video (Annex B), `keyframe` when it starts fresh.
    fn packet(&self, keyframe: bool, time_us: u64, data: Vec<u8>);
    /// The stream ended (the phone stopped, or the connection dropped).
    fn ended(&self);
    /// The sound's format: first on the sound stream, and when it changes.
    fn audio_config(&self, _config: MirrorAudioConfig) {}
    /// Sound, in that format.
    fn audio(&self, _time_us: u64, _data: Vec<u8>) {}
    /// The sound stream ended.
    fn audio_ended(&self) {}
}

impl std::fmt::Debug for dyn MirrorSink {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("MirrorSink")
    }
}

// ---- The PC ----

/// Whether `options` asks for a PC's screen itself: not an app window, a
/// player (Play on phone) or a phone's sound on its own.
fn is_screen_view(options: &MirrorStart) -> bool {
    options.session == mirror::SCREEN
        && options.app.is_none()
        && options.watch.is_none()
        && !options.sound_only
        && !options.camera
}

/// A phone's view of a PC's screen asks for the PC's sound only from a PC
/// that sends it ([`mirror::CAPTURE_SOUND`]): any other gets the screen alone.
fn pc_sound_if_offered(mut options: MirrorStart, offered: bool) -> MirrorStart {
    if options.audio && is_screen_view(&options) && !offered {
        options.audio = false;
    }
    options
}

/// The notification that opened an app window goes only to a phone that
/// opens its screen there ([`mirror::NOTIFICATION_LINK`], #879); without it
/// the app opens as it would from its icon.
fn without_unoffered_notification(options: MirrorStart, offered: bool) -> MirrorStart {
    if offered { options } else { MirrorStart { notification_key: None, ..options } }
}

pub(crate) async fn start(shared: &Shared, session: &Session, options: MirrorStart) -> Result<()> {
    let desktop = is_local_desktop(shared);
    // A phone asking a PC for its screen: with its sound only if the PC sends it.
    let options = if desktop {
        options
    } else {
        pc_sound_if_offered(options, peer_offers(shared, &session.peer, mirror::CAPTURE_SOUND))
    };
    // The app opens all the same on a phone that can't open the notification's screen.
    let options = without_unoffered_notification(
        options,
        peer_offers(shared, &session.peer, mirror::NOTIFICATION_LINK),
    );
    let allowed = if desktop {
        shared.toggle_on(&session.peer, TOGGLE)
    } else {
        shared.store.toggle(&session.peer, PC_MIRROR_TOGGLE)?.unwrap_or(true)
    };
    if !allowed {
        return Err(Error::Denied);
    }
    if !options.is_valid() {
        // Refused here, before anything reaches the phone: say which options.
        tracing::warn!(
            session = options.session,
            app = options.app.is_some(),
            watch = options.watch.is_some(),
            stay_awake = options.stay_awake,
            screen_off = options.screen_off,
            sound_only = options.sound_only,
            "not asking the phone: invalid mirroring options"
        );
        return Err(Error::Protocol("invalid mirroring options".into()));
    }
    if options.window.is_some() && !peer_offers(shared, &session.peer, mirror::WINDOWS) {
        return Err(Error::Unsupported);
    }
    if options.camera && !peer_offers(shared, &session.peer, mirror::CAMERA) {
        return Err(Error::Unsupported);
    }
    if options.app_user.is_some() && !peer_offers(shared, &session.peer, mirror::APP_PROFILES) {
        return Err(Error::Unsupported);
    }
    let env = Envelope::new(types::MIRROR_START, &options)?;
    session.request(env, crate::session::REQUEST_TIMEOUT).await?.expect(types::OK)?;
    Ok(())
}

/// Tells the viewer something about its mirroring (`mirror.notice`), by `code`.
pub(crate) async fn notice(session: &Session, mirroring: u32, code: &str) -> Result<()> {
    let body = MirrorNotice { session: mirroring, code: code.to_owned() };
    if !body.is_valid() {
        return Err(Error::Protocol("invalid mirror notice".into()));
    }
    session.send(Envelope::new(types::MIRROR_NOTICE, &body)?).await
}

/// `reason` trimmed and cut to what `mirror.stop` carries, whole characters only.
pub(crate) fn cap_reason(reason: &str) -> String {
    let reason = reason.trim();
    let mut end = reason.len().min(MirrorStop::MAX_REASON);
    while !reason.is_char_boundary(end) {
        end -= 1;
    }
    reason[..end].trim_end().to_owned()
}

/// Ends a mirroring (`mirror.stop`); a phone may say why (`reason`).
pub(crate) async fn stop(session: &Session, mirroring: u32, reason: Option<String>) -> Result<()> {
    let body = MirrorStop { session: mirroring, reason };
    if !body.is_valid() {
        return Err(Error::Protocol("invalid mirror stop".into()));
    }
    let env = Envelope::new(types::MIRROR_STOP, &body)?;
    session.request(env, crate::session::REQUEST_TIMEOUT).await?.expect(types::OK)?;
    Ok(())
}

/// Mouse and keyboard on a phone's mirrored screen or app window (not
/// answered: input is only worth it right away).
pub(crate) async fn input(
    shared: &Shared,
    session: &Session,
    mirroring: u32,
    input: MirrorInput,
) -> Result<()> {
    let allowed = if is_local_desktop(shared) {
        shared.toggle_on(&session.peer, TOGGLE)
    } else {
        // Whether this phone may control the PC is the PC's to say: it refuses,
        // and asks its user, when `remote_input` is off there.
        shared.store.toggle(&session.peer, PC_MIRROR_TOGGLE)?.unwrap_or(true)
    };
    if !allowed {
        return Err(Error::Denied);
    }
    if !input.is_valid() {
        return Err(Error::Protocol("invalid input".into()));
    }
    // A phone before #739 reads every finger as the first one, so it never
    // hears of a second.
    if let MirrorInput::Touch { pointer: 1.., .. } = input
        && !shared.offers(&session.peer, mirror::TOUCH_MULTI)?
    {
        return Err(Error::Unsupported);
    }
    session.send(input_envelope(&input, mirroring)?).await
}

fn input_envelope(input: &MirrorInput, mirroring: u32) -> Result<Envelope> {
    Ok(nectarlink_protocol::messages::mirror_input_envelope(input, mirroring)?)
}

pub(crate) async fn request_keyframe(session: &Session, mirroring: u32) {
    if let Ok(env) = Envelope::new(types::MIRROR_KEYFRAME, &MirrorSession { session: mirroring }) {
        let _ = session.send(env).await;
    }
}

/// Opens a notification's screen (`key`) in the phone's app window
/// `mirroring`, which is already open (#879). Not answered.
pub(crate) async fn open_notification(
    shared: &Shared,
    session: &Session,
    mirroring: u32,
    key: String,
) -> Result<()> {
    if !shared.toggle_on(&session.peer, TOGGLE) {
        return Err(Error::Denied);
    }
    let msg = MirrorOpenNotification { session: mirroring, key };
    if !msg.is_valid() {
        return Err(Error::Protocol("invalid notification to open".into()));
    }
    // A phone from before it would only answer that it doesn't know it.
    if !peer_offers(shared, &session.peer, mirror::NOTIFICATION_LINK) {
        return Err(Error::Unsupported);
    }
    session.send(Envelope::new(types::MIRROR_OPEN_NOTIFICATION, &msg)?).await
}

/// Resize an app window's display (`mirroring` != 0) on a phone.
pub(crate) async fn resize(
    shared: &Shared,
    session: &Session,
    mirroring: u32,
    width: u32,
    height: u32,
    zoom: u32,
) -> Result<()> {
    if !shared.toggle_on(&session.peer, TOGGLE) {
        return Err(Error::Denied);
    }
    let msg = MirrorResize { session: mirroring, width, height, zoom };
    if !msg.is_valid() {
        return Err(Error::Protocol("invalid resize".into()));
    }
    session.send(Envelope::new(types::MIRROR_RESIZE, &msg)?).await
}

/// Turns a mirrored phone's screen to landscape or portrait (#473; not answered).
pub(crate) async fn rotate(shared: &Shared, session: &Session, landscape: bool) -> Result<()> {
    if !shared.toggle_on(&session.peer, TOGGLE) {
        return Err(Error::Denied);
    }
    session.send(Envelope::new(types::MIRROR_ROTATE, &MirrorRotate { landscape })?).await
}

/// Update `stay_awake` and `screen_off` on a phone while mirroring its screen (`session == 0`).
pub(crate) async fn power(
    shared: &Shared,
    session: &Session,
    stay_awake: bool,
    screen_off: bool,
) -> Result<()> {
    if !shared.toggle_on(&session.peer, TOGGLE) {
        return Err(Error::Denied);
    }
    let msg = MirrorPower { stay_awake, screen_off };
    session.send(Envelope::new(types::MIRROR_POWER, &msg)?).await
}

/// Sends the phone's sound here, or leaves it on the phone (not answered).
pub(crate) async fn sound(shared: &Shared, session: &Session, on: bool) -> Result<()> {
    if !shared.toggle_on(&session.peer, TOGGLE) {
        return Err(Error::Denied);
    }
    session.send(Envelope::new(types::MIRROR_SOUND, &MirrorSound { on })?).await
}

/// Tells the other side how loud the phone's sound plays on the PC (#577):
/// the PC's slider moved, or the phone's volume keys were pressed.
pub(crate) async fn volume(shared: &Shared, session: &Session, level: u8) -> Result<()> {
    let msg = MirrorVolume { level };
    if !msg.is_valid() {
        return Err(Error::Protocol("volume over 100".into()));
    }
    if !shared.toggle_on(&session.peer, TOGGLE) {
        return Err(Error::Denied);
    }
    if !shared.we_offer(mirror::VOLUME) || !shared.offers(&session.peer, mirror::VOLUME)? {
        return Err(Error::Unsupported);
    }
    session.send(Envelope::new(types::MIRROR_VOLUME, &msg)?).await
}

// ---- The PC's mouse on a phone (`pointer.*`, #107) ----

/// Whether the phone on `session` takes the PC's mouse, and may.
fn pointer_allowed(shared: &Shared, session: &Session) -> Result<()> {
    // A PC's mouse on another PC (D432) is that PC's to allow (remote input);
    // choosing the side here is this one's consent.
    if !shared.is_desktop(&session.peer) && !shared.toggle_on(&session.peer, TOGGLE) {
        return Err(Error::Denied);
    }
    if !shared.store.peer_has_cap(&session.peer, mirror::POINTER).unwrap_or(false) {
        return Err(Error::Unsupported);
    }
    Ok(())
}

/// The PC's mouse goes over to a phone at `edge`, `y` of the way down: the
/// phone's screen as its pointer sees it. Fails when the phone can't show a
/// pointer of its own right now (no Elevated).
pub(crate) async fn pointer_enter(
    shared: &Shared,
    session: &Session,
    edge: PointerEdge,
    y: f32,
) -> Result<PointerScreen> {
    pointer_allowed(shared, session)?;
    let body = PointerEnter { edge, y };
    if !body.is_valid() {
        return Err(Error::Protocol("invalid pointer.enter".into()));
    }
    let env = Envelope::new(types::POINTER_ENTER, &body)?;
    let screen: PointerScreen =
        session.request(env, POINTER_ENTER_TIMEOUT).await?.expect_body(types::POINTER_ENTER)?;
    if !screen.is_valid() {
        return Err(Error::Protocol("invalid pointer screen".into()));
    }
    Ok(screen)
}

/// Moves the phone's pointer (not answered: only worth it right away).
pub(crate) async fn pointer_move(shared: &Shared, session: &Session, moved: PointerMove) -> Result<()> {
    pointer_allowed(shared, session)?;
    if !moved.is_valid() {
        return Err(Error::Protocol("invalid pointer.move".into()));
    }
    session.send(Envelope::new(types::POINTER_MOVE, &moved)?).await
}

/// Where the phone's pointer is, in pixels of its [`PointerScreen`].
pub(crate) async fn pointer_where(shared: &Shared, session: &Session) -> Result<PointerAt> {
    pointer_allowed(shared, session)?;
    let env = Envelope::empty(types::POINTER_WHERE);
    let at: PointerAt =
        session.request(env, crate::session::REQUEST_TIMEOUT).await?.expect_body(types::POINTER_WHERE)?;
    if !at.is_valid() {
        return Err(Error::Protocol("invalid pointer position".into()));
    }
    Ok(at)
}

/// The PC's mouse came back to the PC: the phone puts its pointer away.
pub(crate) async fn pointer_leave(session: &Session) -> Result<()> {
    session.send(Envelope::empty(types::POINTER_LEAVE)).await
}

/// How long a phone gets to show its pointer: it adds a virtual mouse and
/// measures it.
const POINTER_ENTER_TIMEOUT: Duration = Duration::from_secs(6);

/// The apps a phone can open in windows of their own, by name. With
/// `with_off`, from a phone that looks after its apps for a PC, also the ones
/// turned off on it (`off`), which only turn on again (#762).
pub(crate) async fn apps(shared: &Shared, session: &Session, with_off: bool) -> Result<Vec<PhoneApp>> {
    if !shared.toggle_on(&session.peer, TOGGLE) {
        return Err(Error::Denied);
    }
    let with_off = with_off && peer_offers(shared, &session.peer, mirror::APP_MANAGE);
    // Phones before 0.1.7 ignore the body; the same goes without one.
    let env = if with_off {
        Envelope::new(types::MIRROR_APPS, &AppsQuery { off: true, all: false })?
    } else {
        Envelope::empty(types::MIRROR_APPS)
    };
    let PhoneApps { mut apps } =
        session.request(env, crate::session::REQUEST_TIMEOUT).await?.expect_body(types::MIRROR_APPS)?;
    sanitize_apps(&mut apps);
    if !with_off {
        apps.retain(|a| !a.off);
    }
    // Only the full list holds apps that can't open (#762).
    apps.retain(|a| !a.removed && !a.no_launcher);
    if !peer_offers(shared, &session.peer, mirror::APP_PROFILES) {
        apps.retain(|a| a.user_id.is_none());
    }
    apps.truncate(mirror::MAX_APPS);
    for app in &mut apps {
        app.label = app.label.chars().take(100).collect();
        if app.icon.as_ref().is_some_and(|i| i.len() > mirror::MAX_ICON_BYTES) {
            app.icon = None;
        }
    }
    apps.sort_by_cached_key(|a| (a.label.to_lowercase(), a.user_id.unwrap_or(0)));
    Ok(apps)
}

/// Every app of a phone's main user (#762): preinstalled ones and ones
/// without an icon too, turned off and removed ones, each marked, without
/// icons (the usual list has those). Only from a phone that offers
/// `mirror.apps.all`.
pub(crate) async fn all_apps(shared: &Shared, session: &Session) -> Result<Vec<PhoneApp>> {
    if !shared.toggle_on(&session.peer, TOGGLE) {
        return Err(Error::Denied);
    }
    if !peer_offers(shared, &session.peer, mirror::APP_LIST_ALL) {
        return Err(Error::Unsupported);
    }
    let env = Envelope::new(types::MIRROR_APPS, &AppsQuery { off: true, all: true })?;
    let PhoneApps { mut apps } =
        session.request(env, ALL_APPS_TIMEOUT).await?.expect_body(types::MIRROR_APPS)?;
    sanitize_apps(&mut apps);
    apps.retain(|a| a.user_id.is_none());
    apps.truncate(mirror::MAX_ALL_APPS);
    for app in &mut apps {
        app.label = app.label.chars().take(100).collect();
        app.icon = None;
    }
    apps.sort_by_cached_key(|a| a.label.to_lowercase());
    Ok(apps)
}

/// The screens a PC offers this viewer; none from a PC that doesn't offer
/// `mirror.displays` (it shares its main screen). A portal may only list them
/// after sharing starts.
pub(crate) async fn displays(
    shared: &Shared,
    session: &Session,
    want_previews: bool,
) -> Result<Vec<MirrorDisplay>> {
    if !shared.offers(&session.peer, mirror::DISPLAYS)? {
        return Ok(Vec::new());
    }
    // An empty body asks for the list without previews (#1024).
    let env = if want_previews {
        Envelope::new(types::MIRROR_DISPLAYS, &MirrorDisplays { want_previews, ..Default::default() })?
    } else {
        Envelope::empty(types::MIRROR_DISPLAYS)
    };
    let answer: MirrorDisplays =
        session.request(env, crate::session::REQUEST_TIMEOUT).await?.expect_body(types::MIRROR_DISPLAYS)?;
    if !answer.is_valid() {
        return Err(Error::Protocol("invalid display list".into()));
    }
    Ok(answer.displays)
}

pub(crate) async fn windows(shared: &Shared, session: &Session) -> Result<Vec<MirrorWindow>> {
    if !shared.offers(&session.peer, mirror::WINDOWS)? {
        return Ok(Vec::new());
    }
    let env =
        Envelope::new(types::MIRROR_WINDOWS, &MirrorWindows { want_previews: true, ..Default::default() })?;
    let answer: MirrorWindows =
        session.request(env, crate::session::REQUEST_TIMEOUT).await?.expect_body(types::MIRROR_WINDOWS)?;
    if !answer.is_valid() {
        return Err(Error::Protocol("invalid window list".into()));
    }
    Ok(answer.windows)
}

/// A phone opened a video stream (its header already read). Its first
/// packet says which mirroring it is.
pub(crate) async fn receive(shared: Arc<Shared>, peer: DeviceId, mut send: SendStream, recv: RecvStream) {
    let refuse = |mut send: SendStream, mut recv: RecvStream| {
        let _ = send.reset(VarInt::from_u32(mirror::STOPPED));
        let _ = recv.stop(VarInt::from_u32(mirror::STOPPED));
    };
    let shows = shared.we_offer(mirror::VIEW);
    let allowed = if is_local_desktop(&shared) {
        shared.toggle_on(&peer, TOGGLE)
    } else {
        shared.store.toggle(&peer, PC_MIRROR_TOGGLE).ok().flatten().unwrap_or(true)
    };
    if !shows || !allowed {
        return refuse(send, recv);
    }
    let mut recv = tokio::io::BufReader::with_capacity(64 * 1024, recv);
    let first = match read_video_packet(&mut recv).await {
        Ok(Some(p)) if p.kind == PacketKind::Config => {
            let config = MirrorConfig::from_cbor(&p.data).ok().filter(|c| c.is_valid());
            if config.is_none() {
                tracing::warn!("a phone sent a video format this PC can't show");
            }
            config
        }
        Ok(Some(_)) => {
            tracing::warn!("a phone's video stream started without its format");
            None
        }
        Ok(None) | Err(_) => {
            tracing::warn!("a phone's video stream ended before its first frame");
            None
        }
    };
    let Some(config) = first else {
        return refuse(send, recv.into_inner());
    };
    let mirroring = config.session;
    let Some(sink) = shared.platform.mirror_sink(&peer, mirroring) else {
        return refuse(send, recv.into_inner());
    };
    // Ready to be stopped before anyone hears it's showing: a stop sent the
    // moment it appears must not be lost.
    let stopped = shared.new_mirror_stop(&peer, mirroring, mirror::OP_VIDEO);
    let started_at = std::time::Instant::now();
    let title = if mirroring == mirror::SCREEN {
        "Screen mirroring".to_owned()
    } else {
        format!("App window #{mirroring}")
    };
    let tl_row = shared.record_timeline(crate::timeline::NewTimelineEntry {
        kind: crate::TimelineKind::Session,
        device_id: peer,
        device_name: shared.peer_name(&peer),
        incoming: true,
        timestamp: crate::now_unix(),
        title,
        detail: format!("{}×{}", config.width, config.height),
        target: "mirror".into(),
        size_bytes: 0,
        duration_secs: 0,
        ref_id: None,
    });
    shared.emit(NodeEvent::Mirroring { device: peer, session: mirroring, on: true });
    sink.config(config);
    // Reports what arrived, for a sender that uses it (`Pacer`). They go ahead
    // of anything else this side is sending, or they'd measure that instead.
    let reports = peer_reports(&shared, &peer);
    let _ = send.set_priority(AUDIO_PRIORITY);
    if reports {
        let _ = send.write_all(&[1]).await;
    }
    let end = loop {
        let packet = tokio::select! {
            _ = stopped.notified() => break ShowEnd::Here,
            packet = read_video_packet(&mut recv) => packet,
        };
        match packet {
            Ok(Some(p)) if p.kind == PacketKind::Config => match MirrorConfig::from_cbor(&p.data) {
                Ok(config) if config.is_valid() && config.session == mirroring => sink.config(config),
                _ => {
                    tracing::warn!("a phone sent a video format this PC can't show");
                    break ShowEnd::BadFormat;
                }
            },
            Ok(Some(p)) => sink.packet(p.kind == PacketKind::Keyframe, p.time_us, p.data),
            Ok(None) => break ShowEnd::SenderEnded,
            Err(e) => break ShowEnd::Failed(e.to_string()),
        }
        if reports && send.write_all(&[1]).await.is_err() {
            break ShowEnd::ReportFailed;
        }
    };
    // Which side ended it and why (#1113).
    end.log(&peer, mirroring, "video", started_at);
    let _ = recv.into_inner().stop(VarInt::from_u32(mirror::STOPPED));
    let _ = send.finish();
    if let Some(row_id) = tl_row {
        shared.finish_timeline_session(row_id, started_at.elapsed().as_secs().max(1));
    }
    if shared.clear_mirror_stop(&peer, mirroring, mirror::OP_VIDEO, &stopped) {
        sink.ended();
        shared.emit(NodeEvent::Mirroring { device: peer, session: mirroring, on: false });
    }
}

/// A phone opened a sound stream (its header already read).
pub(crate) async fn receive_audio(
    shared: Arc<Shared>,
    peer: DeviceId,
    mut send: SendStream,
    mut recv: RecvStream,
) {
    // Sound comes with the screen, or on its own (`MirrorStart::sound_only`);
    // the app gives a sink for either.
    let listens = shared.we_offer(mirror::LISTEN);
    let allowed = if is_local_desktop(&shared) {
        shared.toggle_on(&peer, TOGGLE)
    } else {
        shared.store.toggle(&peer, PC_MIRROR_TOGGLE).ok().flatten().unwrap_or(true)
    };
    let sink = (listens && allowed).then(|| shared.platform.mirror_sink(&peer, mirror::SCREEN)).flatten();
    let Some(sink) = sink else {
        let _ = send.reset(VarInt::from_u32(mirror::STOPPED));
        let _ = recv.stop(VarInt::from_u32(mirror::STOPPED));
        return;
    };
    let mut recv = tokio::io::BufReader::with_capacity(16 * 1024, recv);
    let stopped = shared.new_mirror_stop(&peer, mirror::SCREEN, mirror::OP_AUDIO);
    let started_at = std::time::Instant::now();
    let mut decoder = SoundDecoder::Pcm;
    let end = loop {
        let packet = tokio::select! {
            _ = stopped.notified() => break ShowEnd::Here,
            packet = read_video_packet(&mut recv) => packet,
        };
        match packet {
            Ok(Some(p)) if p.kind == PacketKind::Config => {
                let format = MirrorAudioConfig::from_cbor(&p.data).ok().and_then(|config| {
                    SoundDecoder::for_config(&config, shared.we_offer(mirror::AUDIO_OPUS))
                });
                match format {
                    Some((next, plays)) => {
                        decoder = next;
                        sink.audio_config(plays);
                    }
                    None => {
                        tracing::warn!("a phone sent a sound format this PC can't play");
                        break ShowEnd::BadFormat;
                    }
                }
            }
            Ok(Some(p)) => match decoder.decode(p.data) {
                Decoded::Play(pcm) => sink.audio(p.time_us, pcm),
                Decoded::Skip => {}
                // The decoder can't be trusted after that: the sound ends,
                // and the app hears it did.
                Decoded::Broken => {
                    tracing::warn!("the phone's sound decoder failed; ending the sound");
                    break ShowEnd::BadFormat;
                }
            },
            Ok(None) => break ShowEnd::SenderEnded,
            Err(e) => break ShowEnd::Failed(e.to_string()),
        }
    };
    end.log(&peer, mirror::SCREEN, "sound", started_at);
    let _ = recv.into_inner().stop(VarInt::from_u32(mirror::STOPPED));
    let _ = send.finish();
    if shared.clear_mirror_stop(&peer, mirror::SCREEN, mirror::OP_AUDIO, &stopped) {
        sink.audio_ended();
    }
}

/// Turns a phone's sound into the PCM the app plays: as it came, or decoded
/// from Opus (#1043).
enum SoundDecoder {
    Pcm,
    #[cfg(feature = "opus")]
    Opus(Box<OpusSound>),
    /// A decoder that panics, for the test that the sound then ends cleanly.
    #[cfg(test)]
    Panics,
}

/// What became of one frame packet.
#[derive(Debug, PartialEq, Eq)]
enum Decoded {
    /// PCM bytes for the app.
    Play(Vec<u8>),
    /// An Opus packet that doesn't decode: skipped, the next one plays.
    Skip,
    /// The decoder panicked: the stream ends ([`ShowEnd::BadFormat`]).
    Broken,
}

#[cfg(feature = "opus")]
struct OpusSound {
    decoder: opus::Decoder,
    channels: usize,
    /// One packet's sound, at most 120 ms (Opus' longest).
    out: Vec<i16>,
    /// Packets that wouldn't decode, so only the first is logged.
    failed: u64,
}

/// The most sample frames one Opus packet holds: 120 ms at 48 kHz.
#[cfg(feature = "opus")]
const OPUS_MAX_FRAMES: usize = 5760;

impl SoundDecoder {
    /// For a config packet: how to read the frames that follow, and the format
    /// the app gets (always PCM). `None` for a format this PC can't play;
    /// Opus only when this PC offers it (`offers_opus`).
    fn for_config(
        config: &MirrorAudioConfig,
        offers_opus: bool,
    ) -> Option<(SoundDecoder, MirrorAudioConfig)> {
        if config.is_valid() {
            return Some((SoundDecoder::Pcm, config.clone()));
        }
        #[cfg(feature = "opus")]
        if offers_opus && config.is_opus() {
            let layout = match config.channels {
                1 => opus::Channels::Mono,
                2 => opus::Channels::Stereo,
                _ => return None,
            };
            let channels = usize::from(config.channels);
            let decoder = opus::Decoder::new(mirror::OPUS_RATE, layout).ok()?;
            let plays = MirrorAudioConfig {
                codec: mirror::PCM.into(),
                rate: mirror::OPUS_RATE,
                channels: config.channels,
            };
            let sound = OpusSound { decoder, channels, out: vec![0; OPUS_MAX_FRAMES * channels], failed: 0 };
            return Some((SoundDecoder::Opus(Box::new(sound)), plays));
        }
        #[cfg(not(feature = "opus"))]
        let _ = offers_opus;
        None
    }

    /// One frame packet as PCM bytes. A panic in the decoder is caught
    /// here, so it ends this stream (and the app hears the sound ended)
    /// instead of unwinding through the connection's task.
    fn decode(&mut self, data: Vec<u8>) -> Decoded {
        let decoded = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match self {
            SoundDecoder::Pcm => Some(data),
            #[cfg(feature = "opus")]
            SoundDecoder::Opus(sound) => sound.decode(&data),
            #[cfg(test)]
            SoundDecoder::Panics => panic!("a decoder bug"),
        }));
        match decoded {
            Ok(Some(pcm)) => Decoded::Play(pcm),
            Ok(None) => Decoded::Skip,
            Err(_) => Decoded::Broken,
        }
    }
}

#[cfg(feature = "opus")]
impl OpusSound {
    fn decode(&mut self, packet: &[u8]) -> Option<Vec<u8>> {
        // An empty packet would ask the decoder to make up a lost one.
        if packet.is_empty() {
            return None;
        }
        match self.decoder.decode(packet, &mut self.out, false) {
            Ok(frames) => {
                let samples = &self.out[..frames.min(OPUS_MAX_FRAMES) * self.channels];
                let mut pcm = Vec::with_capacity(samples.len() * 2);
                for &sample in samples {
                    pcm.extend_from_slice(&sample.to_le_bytes());
                }
                Some(pcm)
            }
            Err(e) => {
                if self.failed == 0 {
                    tracing::warn!(error = %e, "a phone's Opus sound packet didn't decode; skipping it");
                }
                self.failed += 1;
                None
            }
        }
    }
}

// ---- The phone ----

/// Handles `mirror.*` on a session. Returns false for other types.
pub(crate) async fn handle(shared: &Arc<Shared>, session: &Arc<Session>, env: &Envelope) -> Result<bool> {
    let peer = session.peer;
    let platform = shared.platform.clone();
    match env.t.as_str() {
        // A phone asks this PC to play its sound (#398): the PC asks back
        // with mirror.start, so the phone's own consent still applies.
        types::MIRROR_LISTEN_ASK if is_local_desktop(shared) => {
            let reply = if shared.we_offer(mirror::LISTEN_ASK) && shared.toggle_on(&peer, TOGGLE) {
                tokio::task::spawn_blocking(move || platform.phone_sound_asked(&peer));
                Envelope::empty(types::OK)
            } else {
                Envelope::error(ErrorCode::Denied, "this PC doesn't play this phone's sound")
            };
            session.send(reply.reply_to(env.id)).await?;
        }
        types::MIRROR_WINDOWS => {
            let reply = if !is_local_desktop(shared) || !shared.we_offer(mirror::WINDOWS) {
                Envelope::error(ErrorCode::Unsupported, "this device doesn't list windows")
            } else if !pc_mirror_allowed(shared, &peer) {
                Envelope::error(ErrorCode::Denied, "this PC doesn't share its screen with this device")
            } else {
                let request: MirrorWindows = env.body()?;
                let mut windows =
                    tokio::task::spawn_blocking(move || platform.mirror_windows(request.want_previews))
                        .await
                        .unwrap_or_default();
                windows.truncate(mirror::MAX_WINDOWS);
                let body = MirrorWindows { windows, ..Default::default() };
                if body.is_valid() {
                    Envelope::new(types::MIRROR_WINDOWS, &body)?
                } else {
                    Envelope::error(ErrorCode::Internal, "invalid window list")
                }
            };
            session.send(reply.reply_to(env.id)).await?;
        }
        types::MIRROR_DISPLAYS => {
            // Only to a phone this PC shares its screen with.
            let reply = if !is_local_desktop(shared) || !shared.we_offer(mirror::DISPLAYS) {
                Envelope::error(ErrorCode::Unsupported, "this device doesn't list its screens")
            } else if !pc_mirror_allowed(shared, &peer) {
                Envelope::error(ErrorCode::Denied, "this PC doesn't share its screen with this device")
            } else {
                let request: MirrorDisplays = env.body()?;
                let mut displays = tokio::task::spawn_blocking(move || {
                    platform.mirror_displays(&peer, request.want_previews)
                })
                .await
                .unwrap_or_default();
                displays.truncate(mirror::MAX_DISPLAYS);
                let body = MirrorDisplays { displays, ..Default::default() };
                if body.is_valid() {
                    Envelope::new(types::MIRROR_DISPLAYS, &body)?
                } else {
                    Envelope::error(ErrorCode::Internal, "invalid display list")
                }
            };
            session.send(reply.reply_to(env.id)).await?;
        }
        types::MIRROR_START => {
            let options: MirrorStart = env.body()?;
            let desktop = is_local_desktop(shared);
            // The PC's sound with its screen, while this PC sends it.
            let options = if desktop {
                pc_sound_if_offered(options, shared.we_offer(mirror::CAPTURE_SOUND))
            } else {
                options
            };
            let options = without_unoffered_notification(options, shared.we_offer(mirror::NOTIFICATION_LINK));
            let needs = if desktop && options.window.is_some() {
                mirror::WINDOWS
            } else if desktop && options.camera {
                mirror::CAMERA
            } else if options.sound_only {
                mirror::SOUND
            } else if options.app.is_some() {
                mirror::VIRTUAL_DISPLAY
            } else if desktop && options.watch.is_some() {
                nectarlink_protocol::messages::media_watch::STREAM
            } else {
                mirror::CAPTURE
            };
            let allowed = match &options.watch {
                // Play on phone: only what this PC offered that phone.
                Some(player) if desktop => crate::media::watch_allowed(shared, &peer, player),
                Some(_) => false,
                // Sound on its own is the phone's (a PC shares its screen).
                None if desktop && options.sound_only => false,
                // The webcam has its own permission, apart from the screen.
                None if desktop && options.camera => pc_camera_allowed(shared, &peer),
                None if desktop => pc_mirror_allowed(shared, &peer),
                None => shared.toggle_on(&peer, TOGGLE),
            };
            let reply = if !options.is_valid() || (!desktop && (options.window.is_some() || options.camera)) {
                Envelope::error(ErrorCode::BadMessage, "invalid mirroring options")
            } else if options.camera && !shared.we_offer(needs) {
                // A PC without a webcam to share says so, without asking its user first.
                Envelope::error(ErrorCode::Unsupported, "this device doesn't share a webcam")
            } else if !allowed {
                if desktop && options.app.is_none() && options.watch.is_none() {
                    shared.emit(NodeEvent::PcMirrorRequested { device: peer, options: options.clone() });
                }
                Envelope::error(ErrorCode::Denied, "mirroring is off for this device")
            } else if !shared.we_offer(needs) {
                Envelope::error(ErrorCode::Unsupported, "this device doesn't share that")
            } else if options.app_user.is_some() && !shared.we_offer(mirror::APP_PROFILES) {
                Envelope::error(ErrorCode::Unsupported, "this device doesn't support app profiles")
            } else if let Some(Err(refusal)) = if desktop {
                None
            } else {
                let what = if options.sound_only {
                    crate::proximity::Trusted::Sound
                } else if options.app.is_some() {
                    crate::proximity::Trusted::AppWindow
                } else {
                    crate::proximity::Trusted::Mirror
                };
                Some(crate::proximity::check(shared, session, what).await)
            } {
                refusal
            } else {
                let requested_session = options.session;
                let camera = options.camera;
                match tokio::task::spawn_blocking(move || platform.mirror_requested(&peer, &options))
                    .await
                    .unwrap_or_else(|e| Err(e.to_string()))
                {
                    Ok(()) => {
                        shared.record_outgoing_mirror_session(peer, requested_session);
                        if desktop && requested_session == mirror::SCREEN {
                            let mut views = shared.pc_camera_views.lock().unwrap_or_else(|e| e.into_inner());
                            if camera {
                                views.insert(peer);
                            } else {
                                views.remove(&peer);
                            }
                        }
                        Envelope::empty(types::OK)
                    }
                    Err(reason) => {
                        tracing::warn!(reason, "can't ask to share the screen");
                        if desktop {
                            Envelope::error(ErrorCode::Denied, reason)
                        } else {
                            Envelope::error(ErrorCode::Internal, "the phone couldn't ask")
                        }
                    }
                }
            };
            session.send(reply.reply_to(env.id)).await?;
        }
        types::MIRROR_STOP => {
            let MirrorStop { session: mirroring, reason } = env.body()?;
            // Why it ended, for the viewer's user; an overlong one is dropped,
            // the stop still counts.
            let reason = reason
                .filter(|r| r.len() <= MirrorStop::MAX_REASON && !r.trim().is_empty())
                .filter(|_| shared.we_offer(mirror::VIEW));
            // The other side ended it (#1113): on a phone, the PC stopped
            // watching; on a PC, the phone stopped sharing.
            tracing::info!(
                peer = %peer.short(),
                session = mirroring,
                with_reason = reason.is_some(),
                "the other device stopped a mirroring"
            );
            if let Some(reason) = reason {
                shared.emit(NodeEvent::MirrorEnded { device: peer, session: mirroring, reason });
            }
            // The PC's side: stop showing; the phone's: stop sharing.
            shared.stop_showing(&peer, mirroring);
            shared.remove_outgoing_mirror_session(&peer, mirroring);
            if mirroring == mirror::SCREEN {
                // A one-time allow ends with its own view: the webcam's or the screen's.
                let camera = shared.pc_camera_views.lock().unwrap_or_else(|e| e.into_inner()).remove(&peer);
                let allowed = if camera { &shared.pc_camera_sessions } else { &shared.pc_mirror_sessions };
                allowed.lock().unwrap_or_else(|e| e.into_inner()).remove(&peer);
                // Watching stopped: the phone may come back to it for a while
                // (the screen rotated, the app went to the background).
                crate::media::renew_watch(shared, &peer);
            }
            shared.emit(NodeEvent::Mirroring { device: peer, session: mirroring, on: false });
            let ordered = mirroring == mirror::SCREEN && platform.ordered_pc_mirror_control();
            let stop = tokio::task::spawn_blocking(move || platform.mirror_stop_requested(&peer, mirroring));
            if ordered {
                // The next start must not be overtaken by this stop.
                let _ = stop.await;
            }
            session.send(Envelope::empty(types::OK).reply_to(env.id)).await?;
        }
        types::MIRROR_NOTICE => {
            let notice: MirrorNotice = env.body()?;
            if notice.is_valid() && shared.we_offer(mirror::VIEW) {
                shared.emit(NodeEvent::MirrorNotice {
                    device: peer,
                    session: notice.session,
                    code: notice.code,
                });
            }
        }
        types::MIRROR_KEYFRAME => {
            let MirrorSession { session: mirroring } = env.body()?;
            tokio::task::spawn_blocking(move || platform.mirror_keyframe_requested(&peer, mirroring));
        }
        types::MIRROR_OPEN_NOTIFICATION => {
            let request: MirrorOpenNotification = env.body()?;
            if request.is_valid()
                && shared.toggle_on(&peer, TOGGLE)
                && shared.we_offer(mirror::NOTIFICATION_LINK)
            {
                let MirrorOpenNotification { session: mirroring, key } = request;
                tokio::task::spawn_blocking(move || {
                    platform.mirror_open_notification(&peer, mirroring, &key)
                });
            }
        }
        types::MIRROR_RESIZE => {
            let resize: MirrorResize = env.body()?;
            let allowed = shared.toggle_on(&peer, TOGGLE) && shared.we_offer(mirror::VIRTUAL_DISPLAY);
            if allowed && resize.is_valid() {
                tokio::task::spawn_blocking(move || {
                    platform.mirror_resize_requested(
                        &peer,
                        resize.session,
                        resize.width,
                        resize.height,
                        resize.zoom,
                    );
                });
            }
        }
        types::MIRROR_SOUND => {
            let MirrorSound { on } = env.body()?;
            if shared.toggle_on(&peer, TOGGLE) && shared.we_offer(mirror::CAPTURE) {
                tokio::task::spawn_blocking(move || platform.mirror_sound_requested(&peer, on));
            }
        }
        types::MIRROR_VOLUME => {
            let volume: MirrorVolume = env.body()?;
            if volume.is_valid() && shared.toggle_on(&peer, TOGGLE) && shared.we_offer(mirror::VOLUME) {
                tokio::task::spawn_blocking(move || platform.mirror_volume_changed(&peer, volume.level));
            }
        }
        types::MIRROR_ROTATE => {
            let MirrorRotate { landscape } = env.body()?;
            if shared.toggle_on(&peer, TOGGLE) && shared.we_offer(mirror::CAPTURE) {
                tokio::task::spawn_blocking(move || platform.mirror_rotate_requested(&peer, landscape));
            }
        }
        types::MIRROR_POWER => {
            let power: MirrorPower = env.body()?;
            let allowed = shared.toggle_on(&peer, TOGGLE) && shared.we_offer(mirror::CAPTURE);
            if allowed {
                tokio::task::spawn_blocking(move || {
                    platform.mirror_power_requested(&peer, power.stay_awake, power.screen_off);
                });
            }
        }
        types::MIRROR_INPUT => {
            let input: MirrorInput = env.body()?;
            let MirrorSession { session: mirroring } = env.body()?;
            // App windows take input as they're Elevated; the screen, with mirror.input.
            let needs = if mirroring == mirror::SCREEN { mirror::INPUT } else { mirror::VIRTUAL_DISPLAY };
            let desktop = is_local_desktop(shared);
            let mirror_on =
                if desktop { pc_mirror_allowed(shared, &peer) } else { shared.toggle_on(&peer, TOGGLE) };
            // A phone takes the PC's taps and keys only while it's near (#862).
            let remote_input_on = if desktop {
                shared.toggle_on(&peer, crate::remote::TOGGLE)
            } else {
                shared.proximity_allows_now(&peer)
            };
            let has_cap = shared.we_offer(needs);
            let allowed = mirror_on && remote_input_on && has_cap;
            if allowed && input.is_valid() {
                let _ =
                    tokio::task::spawn_blocking(move || platform.mirror_input(&peer, mirroring, input)).await;
            } else if mirroring == mirror::SCREEN && mirror_on && input.is_valid() {
                if desktop {
                    if !remote_input_on {
                        let first_time =
                            shared.remote.lock().unwrap_or_else(|e| e.into_inner()).mark_prompted(peer);
                        if first_time {
                            shared.emit(NodeEvent::RemoteInputRequested { device: peer });
                        }
                    }
                } else if !has_cap {
                    shared.emit(NodeEvent::RemoteInputRequested { device: peer });
                }
            }
        }
        types::MIRROR_APP_UNINSTALL => {
            let request: nectarlink_protocol::messages::AppUninstall = env.body()?;
            let reply = if !shared.toggle_on(&peer, TOGGLE) {
                Envelope::error(ErrorCode::Denied, "mirroring is off for this device")
            } else if !shared.we_offer(mirror::APP_UNINSTALL) {
                Envelope::error(ErrorCode::Unsupported, "this phone doesn't uninstall apps for a PC")
            } else if !shared.proximity_allows_now(&peer) {
                Envelope::error(
                    ErrorCode::Other(crate::proximity::PHONE_AWAY.into()),
                    "this phone is away from the PC",
                )
            } else if !request.is_valid() {
                Envelope::error(ErrorCode::BadMessage, "not an app")
            } else {
                let pkg = request.pkg.clone();
                match tokio::task::spawn_blocking(move || platform.app_uninstall_requested(&peer, &pkg))
                    .await
                    .unwrap_or_else(|e| Err(e.to_string()))
                {
                    Ok(()) => Envelope::empty(types::OK),
                    Err(reason) => {
                        tracing::info!(reason, "an app wasn't uninstalled");
                        Envelope::error(ErrorCode::Internal, "the phone couldn't uninstall it")
                    }
                }
            };
            session.send(reply.reply_to(env.id)).await?;
        }
        types::MIRROR_APP_MANAGE => {
            let request: AppManage = env.body()?;
            let reply = if !shared.toggle_on(&peer, TOGGLE) {
                Envelope::error(ErrorCode::Denied, "mirroring is off for this device")
            } else if !shared.we_offer(mirror::APP_MANAGE) {
                Envelope::error(ErrorCode::Unsupported, "this phone doesn't look after its apps for a PC")
            } else if !shared.proximity_allows_now(&peer) {
                Envelope::error(
                    ErrorCode::Other(crate::proximity::PHONE_AWAY.into()),
                    "this phone is away from the PC",
                )
            } else if !request.is_valid() {
                Envelope::error(ErrorCode::BadMessage, "not an app")
            } else if !app_manage::is_action(&request.action)
                || (app_manage::needs_all(&request.action) && !shared.we_offer(mirror::APP_LIST_ALL))
            {
                Envelope::error(ErrorCode::Unsupported, "this phone doesn't do that to its apps")
            } else {
                let AppManage { pkg, action } = request;
                // The action goes in logs; the app never does.
                let logged = action.clone();
                match tokio::task::spawn_blocking(move || platform.app_manage_requested(&peer, &pkg, &action))
                    .await
                    .unwrap_or_else(|e| Err(AppManageRefusal::Failed(e.to_string())))
                {
                    Ok(()) => Envelope::empty(types::OK),
                    Err(AppManageRefusal::SwitchOff) => Envelope::error(
                        ErrorCode::Other(app_manage::SWITCH_OFF.into()),
                        "Manage apps from this PC is off on the phone",
                    ),
                    Err(AppManageRefusal::Protected) => Envelope::error(
                        ErrorCode::Other(app_manage::PROTECTED.into()),
                        "the phone doesn't do this to that app",
                    ),
                    Err(AppManageRefusal::Unsupported) => {
                        Envelope::error(ErrorCode::Unsupported, "the phone can't do this")
                    }
                    Err(AppManageRefusal::Failed(reason)) => {
                        tracing::info!(action = %logged, reason, "a PC's request for an app didn't work");
                        Envelope::error(ErrorCode::Internal, "the phone couldn't do it")
                    }
                }
            };
            session.send(reply.reply_to(env.id)).await?;
        }
        types::POINTER_ENTER => {
            let enter: PointerEnter = env.body()?;
            let reply = if let Err((code, why)) = pointer_taken(shared, &peer, true) {
                Envelope::error(code, why)
            } else if !enter.is_valid() {
                Envelope::error(ErrorCode::BadMessage, "invalid pointer.enter")
            } else {
                let p = platform.clone();
                match tokio::task::spawn_blocking(move || p.pointer_enter(&peer, enter.edge, enter.y))
                    .await
                    .unwrap_or_else(|e| Err(e.to_string()))
                {
                    Ok(screen) if screen.is_valid() => Envelope::new(types::POINTER_ENTER, &screen)?,
                    Ok(_) => Envelope::error(ErrorCode::Internal, "the phone couldn't measure its pointer"),
                    Err(reason) if reason == crate::remote::ACCESSIBILITY_REQUIRED => {
                        tracing::info!(reason, "the PC's mouse can't come over");
                        Envelope::error(
                            ErrorCode::Other(crate::remote::ERR_ACCESSIBILITY_REQUIRED.into()),
                            reason,
                        )
                    }
                    Err(reason) => {
                        tracing::info!(reason, "the PC's mouse can't come over");
                        Envelope::error(ErrorCode::Unsupported, "the phone can't show a pointer right now")
                    }
                }
            };
            session.send(reply.reply_to(env.id)).await?;
        }
        types::POINTER_MOVE => {
            let moved: PointerMove = env.body()?;
            if pointer_taken(shared, &peer, false).is_ok() && moved.is_valid() {
                // Awaited, so moves and clicks keep their order.
                let _ = tokio::task::spawn_blocking(move || platform.pointer_move(&peer, moved)).await;
            }
        }
        types::POINTER_WHERE => {
            let reply = if let Err((code, why)) = pointer_taken(shared, &peer, false) {
                Envelope::error(code, why)
            } else {
                match tokio::task::spawn_blocking(move || platform.pointer_where(&peer)).await.ok().flatten()
                {
                    Some(at) if at.is_valid() => Envelope::new(types::POINTER_WHERE, &at)?,
                    _ => Envelope::error(ErrorCode::NotFound, "the phone's pointer isn't showing"),
                }
            };
            session.send(reply.reply_to(env.id)).await?;
        }
        types::POINTER_LEAVE => {
            // Awaited, so a leave always finishes before a subsequent pointer.enter.
            let _ = tokio::task::spawn_blocking(move || platform.pointer_leave(&peer)).await;
        }
        types::MIRROR_APPS => {
            // A phone that looks after its apps lists them for a PC even
            // where it can't open them in windows (Android Go, #762).
            let manages = shared.we_offer(mirror::APP_MANAGE);
            let reply = if !shared.toggle_on(&peer, TOGGLE) {
                Envelope::error(ErrorCode::Denied, "mirroring is off for this device")
            } else if !shared.we_offer(mirror::VIRTUAL_DISPLAY) && !manages {
                Envelope::error(ErrorCode::Unsupported, "this device doesn't open apps in windows")
            } else {
                let peer_profiles = peer_offers(shared, &peer, mirror::APP_PROFILES);
                let query = env.body::<AppsQuery>().unwrap_or_default();
                // Every app only for a PC that asked, from a phone that lists them (#762).
                let all = query.all && manages && shared.we_offer(mirror::APP_LIST_ALL);
                // Turned-off apps only for a PC that asked: older ones would offer to open them.
                let with_off = manages && query.off;
                let listed = if all {
                    tokio::task::spawn_blocking(move || platform.all_phone_apps().map(fit_all_apps)).await
                } else {
                    tokio::task::spawn_blocking(move || platform.phone_apps(with_off)).await
                };
                match listed.unwrap_or_else(|e| Err(e.to_string())) {
                    Ok(apps) if all => {
                        tracing::info!(apps = apps.len(), "listed every app for a PC");
                        Envelope::new(types::MIRROR_APPS, &PhoneApps { apps })?
                    }
                    Ok(mut apps) => {
                        if !peer_profiles {
                            apps.retain(|a| a.user_id.is_none() || a.user_id == Some(0));
                        }
                        if !with_off {
                            apps.retain(|a| !a.off);
                        }
                        apps.retain(|a| !a.removed && !a.no_launcher);
                        Envelope::new(types::MIRROR_APPS, &PhoneApps { apps: fit_apps(apps) })?
                    }
                    Err(reason) => {
                        tracing::warn!(reason, "can't list the apps");
                        Envelope::error(ErrorCode::Internal, "the phone couldn't list its apps")
                    }
                }
            };
            session.send(reply.reply_to(env.id)).await?;
        }
        _ => return Ok(false),
    }
    Ok(true)
}

/// Whether this device takes `peer`'s mouse: a phone with mirroring on for
/// that PC (#107); a PC, another PC's only with remote input on for it, like
/// a phone's touchpad, asking once when it's off (`ask`, D432).
fn pointer_taken(
    shared: &Shared,
    peer: &DeviceId,
    ask: bool,
) -> std::result::Result<(), (ErrorCode, &'static str)> {
    if !shared.we_offer(mirror::POINTER) {
        return Err((ErrorCode::Unsupported, "this device doesn't take the PC's mouse"));
    }
    // Only a PC taking another PC's mouse. A phone with Elevated offers
    // `input.inject` too, for another phone's touchpad (#651), but a PC's mouse
    // beside it goes by its mirroring switch, as before (#895).
    // A PC advertises `input.inject` only once `remote_input` is on for at least
    // one device, so desktop-to-desktop checks `remote_input` directly whenever
    // `mirror.pointer` is offered.
    if we_are_desktop(shared) {
        if !shared.is_desktop(peer) {
            return Err((ErrorCode::Denied, "only another PC can move its mouse here"));
        }
        return crate::remote::check_toggle(shared, peer, ask);
    }
    if !shared.proximity_allows_now(peer) {
        // The pointer crossing over is control from the PC (#862).
        return Err((
            ErrorCode::Other(crate::proximity::PHONE_AWAY.into()),
            "this phone is away from the PC",
        ));
    }
    if !shared.toggle_on(peer, TOGGLE) {
        return Err((ErrorCode::Denied, "mirroring is off for this device"));
    }
    Ok(())
}

/// Whether this device is a PC (desktop or laptop), not a phone or tablet.
fn we_are_desktop(shared: &Shared) -> bool {
    let local = shared.local.read().unwrap_or_else(|e| e.into_inner());
    crate::features::role_of(&local.device) == Some(crate::features::Role::Desktop)
}

/// Normalizes main user `0` -> `None`, drops invalid packages/users, clears
/// unknown profile kinds, and keeps at most one entry per `(pkg, user_id)`.
fn sanitize_apps(apps: &mut Vec<PhoneApp>) {
    let mut seen = std::collections::HashSet::new();
    apps.retain_mut(|a| {
        if a.user_id == Some(0) {
            a.user_id = None;
        }
        if a.user_id.is_none() || !a.profile_kind.as_deref().is_some_and(mirror::is_profile_kind) {
            a.profile_kind = None;
        }
        // Turned off, removed and the rest are for the main user's apps only (#762).
        if a.user_id.is_some() {
            a.system = false;
            a.no_launcher = false;
        }
        nectarlink_protocol::messages::is_package_name(&a.pkg)
            && a.user_id.is_none_or(|u| (1..=mirror::MAX_APP_USER).contains(&u))
            && !((a.off || a.removed) && a.user_id.is_some())
            && seen.insert((a.pkg.clone(), a.user_id))
    });
}

/// Apps within the limits: at most [`mirror::MAX_APPS`], icons small and
/// within [`ICONS_BUDGET`] all together, and the whole answer inside one
/// frame ([`MAX_FRAME_LEN`]): icons go first, last ones first, then apps.
fn fit_apps(apps: Vec<PhoneApp>) -> Vec<PhoneApp> {
    fit_within(apps, mirror::MAX_APPS)
}

/// Every app of the phone's main user for a PC that asked for them all
/// (#762): no icons (the usual list has those), at most
/// [`mirror::MAX_ALL_APPS`], inside one frame.
fn fit_all_apps(mut apps: Vec<PhoneApp>) -> Vec<PhoneApp> {
    for app in &mut apps {
        if app.user_id == Some(0) {
            app.user_id = None;
        }
        app.icon = None;
    }
    apps.retain(|a| a.user_id.is_none());
    fit_within(apps, mirror::MAX_ALL_APPS)
}

/// At most `max` of `apps`, as [`fit_apps`] says.
fn fit_within(mut apps: Vec<PhoneApp>, max: usize) -> Vec<PhoneApp> {
    sanitize_apps(&mut apps);
    apps.truncate(max);
    let mut budget = ICONS_BUDGET;
    for app in &mut apps {
        app.label = app.label.chars().take(100).collect();
        match app.icon.as_ref().map(Vec::len) {
            Some(len) if len <= mirror::MAX_ICON_BYTES && len <= budget => budget -= len,
            _ => app.icon = None,
        }
    }
    let limit = MAX_FRAME_LEN - APPS_FRAME_MARGIN;
    loop {
        let size = answer_size(&apps);
        if size <= limit || apps.is_empty() {
            return apps;
        }
        let mut over = size - limit;
        let mut dropped = false;
        for app in apps.iter_mut().rev() {
            if over == 0 {
                break;
            }
            if let Some(icon) = app.icon.take() {
                over = over.saturating_sub(icon.len());
                dropped = true;
            }
        }
        if !dropped {
            // No icons left: names alone, fewer of them. Can't happen
            // within MAX_APPS or MAX_ALL_APPS, but the frame's limit holds
            // regardless.
            let keep = apps.len().saturating_mul(limit) / size.max(1);
            apps.truncate(keep.min(apps.len().saturating_sub(1)));
        }
    }
}

/// The bytes a `mirror.apps` answer with `apps` takes on the wire.
fn answer_size(apps: &[PhoneApp]) -> usize {
    #[derive(serde::Serialize)]
    struct Answer<'a> {
        apps: &'a [PhoneApp],
    }
    Envelope::new(types::MIRROR_APPS, &Answer { apps }).map_or(usize::MAX, |env| env.to_cbor().len())
}

/// What became of a packet handed to [`MirrorStream::send`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MirrorSend {
    Queued,
    /// Sound dropped to keep the delay low (the next packet may go).
    Dropped,
    /// Dropped to keep the delay low: send a keyframe next (frames are
    /// dropped until one comes).
    NeedKeyframe,
    /// The PC stopped watching, or the connection is gone: stop sharing.
    Closed,
}

/// Why this side ended a stream ([`MirrorStream::close_because`]), for the
/// log: a fixed code, never a value (#1113).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MirrorEndReason {
    /// Nothing more is known.
    Stopped,
    /// This device's user stopped it.
    StoppedHere,
    /// The viewer asked to stop (`mirror.stop`).
    StoppedByViewer,
    /// Paused for a banking app.
    BankingPause,
    /// What fed the stream (the screen capture, the Elevated helper) ended
    /// by itself.
    CaptureEnded,
    /// What fed the stream failed.
    CaptureFailed,
    /// What fed the stream sent something that can't be right.
    BadPacket,
    /// A new session for the same viewer took its place.
    Replaced,
}

impl MirrorEndReason {
    /// The code the log writes.
    pub fn code(self) -> &'static str {
        match self {
            Self::Stopped => "stopped",
            Self::StoppedHere => "stopped_here",
            Self::StoppedByViewer => "stopped_by_viewer",
            Self::BankingPause => "banking_pause",
            Self::CaptureEnded => "capture_ended",
            Self::CaptureFailed => "capture_failed",
            Self::BadPacket => "bad_packet",
            Self::Replaced => "replaced",
        }
    }
}

/// How a stream's sending task ended.
#[derive(Debug, Clone, PartialEq, Eq)]
enum SendEnd {
    /// This side closed it.
    Here,
    /// The viewer finished its side: it stopped watching.
    ViewerStopped,
    /// The viewer's side failed (the connection went, or it reset).
    ViewerLost(String),
    /// A write didn't finish in time.
    WriteTimeout,
    /// A write failed.
    WriteFailed(String),
    /// The stream was dropped without being closed.
    Dropped,
}

impl SendEnd {
    /// The log's reason code and the error, if any; `here` is what this side
    /// said when it closed the stream.
    fn describe(&self, here: Option<MirrorEndReason>) -> (&'static str, Option<&str>) {
        match self {
            Self::Here => (here.unwrap_or(MirrorEndReason::Stopped).code(), None),
            Self::ViewerStopped => ("viewer_stopped", None),
            Self::ViewerLost(error) => ("viewer_lost", Some(error.as_str())),
            Self::WriteTimeout => ("write_timeout", None),
            Self::WriteFailed(error) => ("write_failed", Some(error.as_str())),
            Self::Dropped => ("dropped", None),
        }
    }
}

/// How this side stopped showing (or playing) a mirroring it received.
#[derive(Debug, Clone, PartialEq, Eq)]
enum ShowEnd {
    /// Stopped here: closed on this device, stopped by the sender's
    /// `mirror.stop`, or replaced by a newer stream.
    Here,
    /// The sender finished its stream.
    SenderEnded,
    /// The stream failed (the connection went, or it reset).
    Failed(String),
    /// The sender changed to a format this side can't use.
    BadFormat,
    /// What arrived couldn't be reported back.
    ReportFailed,
}

impl ShowEnd {
    /// The log's reason code and the error, if any.
    fn describe(&self) -> (&'static str, Option<&str>) {
        match self {
            Self::Here => ("stopped_here", None),
            Self::SenderEnded => ("sender_ended", None),
            Self::Failed(error) => ("stream_failed", Some(error.as_str())),
            Self::BadFormat => ("bad_format", None),
            Self::ReportFailed => ("report_failed", None),
        }
    }

    fn log(&self, peer: &DeviceId, mirroring: u32, kind: &'static str, started: std::time::Instant) {
        let (reason, error) = self.describe();
        tracing::info!(
            peer = %peer.short(),
            session = mirroring,
            kind,
            reason,
            error,
            secs = started.elapsed().as_secs(),
            "a mirroring shown here ended"
        );
    }
}

/// What a stream's end is logged as: the device it went to and what it
/// carried. Streams without one end without a line.
#[derive(Debug, Clone, Copy)]
pub(crate) struct StreamLog {
    pub(crate) peer: DeviceId,
    pub(crate) kind: &'static str,
}

/// A phone's video (or sound) stream to one PC.
#[derive(Debug)]
pub struct MirrorStream {
    queue: mpsc::Sender<(PacketKind, u64, Vec<u8>)>,
    closed: Arc<AtomicBool>,
    /// Wakes the sending task when the stream is closed, so it finishes the
    /// stream even if no more packets come.
    stop: Arc<tokio::sync::Notify>,
    /// Why this side closed it, the first reason given.
    ended_here: Arc<Mutex<Option<MirrorEndReason>>>,
    /// Frames are being dropped until a keyframe.
    resyncing: Mutex<bool>,
    /// Sound: each packet stands alone, so a dropped one needs no keyframe.
    audio: bool,
    /// What the link was last measured to carry, in bits per second; 0 for
    /// nothing new (`link_rate`).
    link_rate: Arc<AtomicU64>,
}

impl MirrorStream {
    /// Queues a packet without waiting. A config packet waits for room:
    /// the PC can't decode without it.
    pub fn send(&self, kind: PacketKind, time_us: u64, data: Vec<u8>) -> MirrorSend {
        if self.closed.load(Ordering::Acquire) {
            return MirrorSend::Closed;
        }
        {
            let resyncing = self.resyncing.lock().unwrap_or_else(|e| e.into_inner());
            if *resyncing && kind == PacketKind::Frame && !self.audio {
                return MirrorSend::NeedKeyframe;
            }
        }
        let sent = if kind == PacketKind::Config {
            self.queue.blocking_send((kind, time_us, data)).map_err(|_| ())
        } else {
            self.queue.try_send((kind, time_us, data)).map_err(|e| match e {
                mpsc::error::TrySendError::Full(_) => (),
                mpsc::error::TrySendError::Closed(_) => self.closed.store(true, Ordering::Release),
            })
        };
        match sent {
            Ok(()) => {
                if kind == PacketKind::Keyframe {
                    *self.resyncing.lock().unwrap_or_else(|e| e.into_inner()) = false;
                }
                MirrorSend::Queued
            }
            Err(()) if self.closed.load(Ordering::Acquire) => MirrorSend::Closed,
            Err(()) if self.audio => MirrorSend::Dropped,
            Err(()) => {
                *self.resyncing.lock().unwrap_or_else(|e| e.into_inner()) = true;
                MirrorSend::NeedKeyframe
            }
        }
    }

    /// Ends the stream (the phone stopped sharing).
    pub fn close(&self) {
        self.closed.store(true, Ordering::Release);
        self.stop.notify_one();
    }

    /// Ends the stream, saying why for the log. The first reason stays: a
    /// later one is only the stop that followed it.
    pub fn close_because(&self, why: MirrorEndReason) {
        self.ended_here.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert(why);
        self.close();
    }

    pub fn is_closed(&self) -> bool {
        self.closed.load(Ordering::Acquire) || self.queue.is_closed()
    }

    /// What the link was last measured to carry, in bits per second, once,
    /// when video got too far ahead of it. Never from a device that doesn't
    /// report what it receives.
    pub fn link_rate(&self) -> Option<u64> {
        Some(self.link_rate.swap(0, Ordering::AcqRel)).filter(|rate| *rate > 0)
    }
}

/// Keeps video from getting ahead of what the other side has received, from
/// its one-byte report per packet. Works at any bitrate and through any queue
/// on the way, a relay's included, which QUIC's own windows can't see.
#[derive(Debug, Default)]
struct Pacer {
    /// Written and not yet reported: when, and how many bytes.
    in_flight: VecDeque<(Instant, usize)>,
    in_flight_bytes: u64,
    /// Recent times from writing a packet to its report, the shortest first:
    /// the shortest is close to a round trip with nothing queued.
    trips: VecDeque<(Instant, Duration)>,
    /// Too far ahead: writes nothing until all of it has arrived. This is also
    /// what keeps `trips` honest, as the next packet finds the way clear.
    draining: Option<Drain>,
}

/// A wait for what's on its way to arrive, which also measures the link: it's
/// been busy with these bytes since the first of them was written.
#[derive(Debug)]
struct Drain {
    since: Instant,
    bytes: u64,
}

impl Pacer {
    fn written(&mut self, now: Instant, bytes: usize) {
        self.in_flight.push_back((now, bytes));
        self.in_flight_bytes += bytes as u64;
    }

    /// `reports` more packets arrived. Returns what the link carries, in bits
    /// per second, if that ended a wait.
    fn reported(&mut self, now: Instant, reports: usize) -> Option<u64> {
        for _ in 0..reports {
            let Some((written, bytes)) = self.in_flight.pop_front() else { break };
            self.in_flight_bytes -= bytes as u64;
            let trip = now.saturating_duration_since(written);
            while self.trips.back().is_some_and(|(_, t)| *t >= trip) {
                self.trips.pop_back();
            }
            self.trips.push_back((now, trip));
        }
        while self.trips.len() > 1
            && self.trips.front().is_some_and(|(at, _)| now.saturating_duration_since(*at) > TRIP_MEMORY)
        {
            self.trips.pop_front();
        }
        if !self.in_flight.is_empty() {
            return None;
        }
        let drain = self.draining.take()?;
        // Less a round trip: the last report took that on top of the link's time.
        let queued = now.saturating_duration_since(drain.since).saturating_sub(self.round_trip());
        Some(drain.bytes * 8 * 1000 / (queued.as_millis() as u64).max(50))
    }

    fn round_trip(&self) -> Duration {
        self.trips.front().map_or(Duration::ZERO, |(_, trip)| *trip)
    }

    /// Whether to hold video back for now. Nothing's known until the first
    /// report, which arrives within a round trip.
    fn hold(&mut self, now: Instant) -> bool {
        if self.draining.is_some() {
            return true;
        }
        let Some((oldest, _)) = self.in_flight.front() else { return false };
        if self.trips.is_empty()
            || now.saturating_duration_since(*oldest).saturating_sub(self.round_trip()) <= MAX_LAG
        {
            return false;
        }
        self.draining = Some(Drain { since: *oldest, bytes: self.in_flight_bytes });
        true
    }

    /// When the wait for the oldest packet will have gone on too long, for a
    /// link with nothing coming back to wake the sender.
    fn next_check(&self) -> Option<Instant> {
        let (oldest, _) = self.in_flight.front()?;
        (self.draining.is_none() && !self.trips.is_empty()).then(|| *oldest + self.round_trip() + MAX_LAG)
    }
}

/// Opens a video stream to a PC that asked for the screen, or (`audio`) a
/// sound stream to one that asked for the sound too.
pub(crate) async fn open(shared: &Arc<Shared>, session: &Session, audio: bool) -> Result<MirrorStream> {
    let allowed = if is_local_desktop(shared) {
        pc_mirror_allowed(shared, &session.peer)
            || pc_camera_allowed(shared, &session.peer)
            || crate::media::watch_open(shared, &session.peer)
    } else {
        shared.toggle_on(&session.peer, TOGGLE)
    };
    if !allowed {
        return Err(Error::Denied);
    }
    let (mut send, recv) = session.open_bi().await?;
    let op = if audio { mirror::OP_AUDIO } else { mirror::OP_VIDEO };
    let header = StreamHeader { svc: mirror::SERVICE.into(), op: op.into(), v: mirror::VERSION };
    write_frame(&mut send, &Envelope::new(types::STREAM, &header)?.to_cbor()).await?;
    let paced = !audio && peer_reports(shared, &session.peer);
    let on_end = if !audio {
        shared
            .record_timeline(crate::timeline::NewTimelineEntry {
                kind: crate::TimelineKind::Session,
                device_id: session.peer,
                device_name: shared.peer_name(&session.peer),
                incoming: false,
                timestamp: crate::now_unix(),
                title: "Screen mirroring".into(),
                detail: String::new(),
                target: "mirror".into(),
                size_bytes: 0,
                duration_secs: 0,
                ref_id: None,
            })
            .map(|id| (shared.clone(), id, std::time::Instant::now()))
    } else {
        None
    };
    let log = StreamLog { peer: session.peer, kind: if audio { "sound" } else { "screen" } };
    Ok(MirrorStream::spawn_stream(send, recv, audio, paced, on_end, Some(log)))
}

/// Removes what a keyframe in `batch` replaces: sending it would only delay the
/// keyframe, and start another wait. A format change stays, as what follows
/// is in that format.
fn skip_to_keyframe(batch: &mut Vec<(PacketKind, u64, Vec<u8>)>) {
    let Some(key) = batch.iter().rposition(|p| p.0 == PacketKind::Keyframe) else { return };
    let mut index = 0;
    batch.retain(|p| {
        index += 1;
        index > key || p.0 == PacketKind::Config
    });
}

/// Whether this device advertises capability `cap`.
fn peer_offers(shared: &Shared, peer: &DeviceId, cap: &str) -> bool {
    shared.store.peer_has_cap(peer, cap).unwrap_or(false)
}

/// Whether this device reports video packets as they arrive. Anything else
/// mustn't be sent reports: it would take them for the end of the stream.
fn peer_reports(shared: &Shared, peer: &DeviceId) -> bool {
    peer_offers(shared, peer, mirror::PACE)
}

/// Send priorities: sound before video, as a gap in it is the more
/// noticeable; both after the control stream (`session::CONTROL_PRIORITY`).
pub(crate) const VIDEO_PRIORITY: i32 = 1;
pub(crate) const AUDIO_PRIORITY: i32 = 2;

impl MirrorStream {
    pub(crate) fn spawn_stream(
        mut send: SendStream,
        mut recv: RecvStream,
        audio: bool,
        paced: bool,
        on_end: Option<(Arc<Shared>, i64, std::time::Instant)>,
        log: Option<StreamLog>,
    ) -> MirrorStream {
        // Sound and video go out as soon as they're written; sound first.
        let _ = send.set_priority(if audio { AUDIO_PRIORITY } else { VIDEO_PRIORITY });
        let depth = match (audio, paced) {
            (true, _) => AUDIO_QUEUE,
            (false, true) => PACED_QUEUE,
            (false, false) => QUEUE,
        };
        let (queue, mut packets) = mpsc::channel::<(PacketKind, u64, Vec<u8>)>(depth);
        let closed = Arc::new(AtomicBool::new(false));
        let done = closed.clone();
        let stop = Arc::new(tokio::sync::Notify::new());
        let stopped = stop.clone();
        let link_rate = Arc::new(AtomicU64::new(0));
        let measured = link_rate.clone();
        let ended_here = Arc::new(Mutex::new(None));
        let said_here = ended_here.clone();
        tokio::spawn(async move {
            let started = Instant::now();
            let mut pacer = paced.then(Pacer::default);
            let mut reports = [0u8; 256];
            let end = 'stream: loop {
                let now = Instant::now();
                let hold = pacer.as_mut().is_some_and(|p| p.hold(now));
                let check = pacer.as_ref().and_then(Pacer::next_check);
                let next = tokio::select! {
                    _ = stopped.notified() => break 'stream SendEnd::Here,
                    // Each byte is a packet received. The other side stops
                    // reading (STOP_SENDING) when it's done watching.
                    read = recv.read(&mut reports) => match read {
                        Ok(Some(count)) => {
                            let rate = pacer.as_mut().and_then(|p| p.reported(Instant::now(), count));
                            if let Some(rate) = rate {
                                measured.store(rate.max(1), Ordering::Release);
                            }
                            continue;
                        }
                        Ok(None) => break 'stream SendEnd::ViewerStopped,
                        Err(e) => break 'stream SendEnd::ViewerLost(e.to_string()),
                    },
                    () = tokio::time::sleep_until(check.unwrap_or(now).into()), if check.is_some() => continue,
                    next = packets.recv(), if !hold => next,
                };
                let Some(first) = next else { break SendEnd::Dropped };
                if done.load(Ordering::Acquire) {
                    break SendEnd::Here;
                }
                let mut batch = vec![first];
                if pacer.is_some() {
                    while let Ok(packet) = packets.try_recv() {
                        batch.push(packet);
                    }
                    skip_to_keyframe(&mut batch);
                }
                for (kind, time, data) in batch {
                    let Ok(header) = video_packet_header(kind, time, data.len()) else { continue };
                    if let Some(pacer) = &mut pacer {
                        pacer.written(Instant::now(), header.len() + data.len());
                    }
                    let written = async {
                        send.write_all(&header).await?;
                        send.write_all(&data).await
                    };
                    // A write that can't finish means megabytes are already waiting: the
                    // viewer is gone or the link is hopeless, and a stop mustn't wait on it.
                    let write_res = tokio::select! {
                        _ = stopped.notified() => break 'stream SendEnd::Here,
                        res = tokio::time::timeout(WRITE_TIMEOUT, written) => res,
                    };
                    match write_res {
                        Ok(Ok(())) => {}
                        Ok(Err(e)) => break 'stream SendEnd::WriteFailed(e.to_string()),
                        Err(_) => break 'stream SendEnd::WriteTimeout,
                    }
                }
            };
            done.store(true, Ordering::Release);
            let _ = send.finish();
            // Which side ended it and why (#1113): nothing said so before.
            if let Some(log) = log {
                let here = *said_here.lock().unwrap_or_else(|e| e.into_inner());
                let (reason, error) = end.describe(here);
                tracing::info!(
                    peer = %log.peer.short(),
                    kind = log.kind,
                    reason,
                    error,
                    secs = started.elapsed().as_secs(),
                    "a mirroring stream from here ended"
                );
            }
            if let Some((shared, row_id, started_at)) = on_end {
                shared.finish_timeline_session(row_id, started_at.elapsed().as_secs().max(1));
            }
        });
        MirrorStream { queue, closed, stop, ended_here, resyncing: Mutex::new(false), audio, link_rate }
    }
}

/// How long a write may take before the stream ends: one that can't finish
/// means megabytes are already waiting.
const WRITE_TIMEOUT: Duration = Duration::from_secs(5);

impl Shared {
    /// A new stop signal for the PC's reader of `peer`'s video or sound
    /// stream (`op`) of a mirroring.
    fn new_mirror_stop(&self, peer: &DeviceId, mirroring: u32, op: &'static str) -> Arc<tokio::sync::Notify> {
        let signal = Arc::new(tokio::sync::Notify::new());
        let replaced = self
            .mirror_stops
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert((*peer, mirroring, op), signal.clone());
        // A stream this one replaces stops: nothing else could reach it now.
        if let Some(replaced) = replaced {
            replaced.notify_one();
        }
        signal
    }

    fn clear_mirror_stop(
        &self,
        peer: &DeviceId,
        mirroring: u32,
        op: &'static str,
        signal: &Arc<tokio::sync::Notify>,
    ) -> bool {
        let mut stops = self.mirror_stops.lock().unwrap_or_else(|e| e.into_inner());
        if stops.get(&(*peer, mirroring, op)).is_some_and(|cur| Arc::ptr_eq(cur, signal)) {
            stops.remove(&(*peer, mirroring, op));
            true
        } else {
            false
        }
    }

    /// Stops showing (and playing) a mirroring of `peer` here (kept until
    /// the readers see it).
    pub(crate) fn stop_showing(&self, peer: &DeviceId, mirroring: u32) {
        let stops = self.mirror_stops.lock().unwrap_or_else(|e| e.into_inner());
        for op in [mirror::OP_VIDEO, mirror::OP_AUDIO] {
            if let Some(signal) = stops.get(&(*peer, mirroring, op)) {
                signal.notify_one();
            }
        }
    }

    /// Stops showing (and playing) all mirror sessions of `peer` here and
    /// returns the session IDs that were active.
    pub(crate) fn stop_showing_all(&self, peer: &DeviceId) -> Vec<u32> {
        let stops = self.mirror_stops.lock().unwrap_or_else(|e| e.into_inner());
        let mut sessions = Vec::new();
        for ((p, mirroring, _), signal) in stops.iter() {
            if p == peer {
                signal.notify_one();
                if !sessions.contains(mirroring) {
                    sessions.push(*mirroring);
                }
            }
        }
        sessions
    }

    pub(crate) fn record_outgoing_mirror_session(&self, peer: DeviceId, session: u32) {
        self.outgoing_mirror_sessions.lock().unwrap_or_else(|e| e.into_inner()).insert((peer, session));
    }

    pub(crate) fn remove_outgoing_mirror_session(&self, peer: &DeviceId, session: u32) {
        self.outgoing_mirror_sessions.lock().unwrap_or_else(|e| e.into_inner()).remove(&(*peer, session));
    }

    pub(crate) fn take_outgoing_mirror_sessions(&self, peer: &DeviceId) -> Vec<u32> {
        let mut set = self.outgoing_mirror_sessions.lock().unwrap_or_else(|e| e.into_inner());
        let sessions: Vec<u32> = set.iter().filter(|(p, _)| p == peer).map(|(_, s)| *s).collect();
        for s in &sessions {
            set.remove(&(*peer, *s));
        }
        sessions
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(feature = "opus")]
    fn opus_config(channels: u8) -> MirrorAudioConfig {
        MirrorAudioConfig { codec: mirror::OPUS.into(), rate: mirror::OPUS_RATE, channels }
    }

    #[cfg(feature = "opus")]
    /// 20 ms of a 440 Hz tone, stereo, encoded the way a phone would send it.
    fn opus_tone_packets(count: usize) -> Vec<Vec<u8>> {
        let mut encoder =
            opus::Encoder::new(48_000, opus::Channels::Stereo, opus::Application::Audio).unwrap();
        (0..count)
            .map(|n| {
                let pcm: Vec<f32> = (0..960)
                    .flat_map(|i| {
                        let t = (n * 960 + i) as f32 / 48_000.0;
                        let v = 0.5 * (2.0 * std::f32::consts::PI * 440.0 * t).sin();
                        [v, v]
                    })
                    .collect();
                let mut packet = vec![0u8; 1500];
                let len = encoder.encode_float(&pcm, &mut packet).unwrap();
                packet.truncate(len);
                packet
            })
            .collect()
    }

    /// The PCM bytes of a packet that played.
    fn played(decoded: Decoded) -> Vec<u8> {
        match decoded {
            Decoded::Play(pcm) => pcm,
            other => panic!("expected sound, got {other:?}"),
        }
    }

    #[test]
    fn pcm_sound_passes_through_as_it_came() {
        let pcm = MirrorAudioConfig { codec: mirror::PCM.into(), rate: 44_100, channels: 1 };
        let (mut decoder, plays) = SoundDecoder::for_config(&pcm, true).unwrap();
        assert_eq!(plays, pcm);
        assert_eq!(decoder.decode(vec![1, 2, 3, 4]), Decoded::Play(vec![1, 2, 3, 4]));
    }

    #[test]
    fn a_decoder_panic_ends_the_sound_instead_of_unwinding() {
        // The receive loop ends the stream with BadFormat on Broken, so the
        // app's audio_ended and the stream's cleanup still run.
        let mut decoder = SoundDecoder::Panics;
        assert_eq!(decoder.decode(vec![1, 2, 3, 4]), Decoded::Broken);
        assert_eq!(decoder.decode(Vec::new()), Decoded::Broken);
    }

    #[cfg(feature = "opus")]
    #[test]
    fn opus_sound_plays_as_pcm_on_a_pc_that_offers_it() {
        let (mut decoder, plays) = SoundDecoder::for_config(&opus_config(2), true).unwrap();
        assert_eq!(plays, MirrorAudioConfig { codec: mirror::PCM.into(), rate: 48_000, channels: 2 });
        let mut loudest = 0i16;
        for packet in opus_tone_packets(10) {
            // Much smaller than the 3,840 bytes of the same 20 ms as PCM.
            assert!(packet.len() < 1_000, "{} bytes", packet.len());
            let pcm = played(decoder.decode(packet));
            assert_eq!(pcm.len(), 960 * 2 * 2);
            let peak = pcm.as_chunks::<2>().0.iter().map(|b| i16::from_le_bytes(*b).saturating_abs()).max();
            loudest = loudest.max(peak.unwrap_or(0));
        }
        // The tone comes through at about its level (half of full scale).
        assert!((8_000..=24_000).contains(&loudest), "peak {loudest}");
    }

    #[cfg(feature = "opus")]
    #[test]
    fn opus_mono_plays_as_mono() {
        let (_, plays) = SoundDecoder::for_config(&opus_config(1), true).unwrap();
        assert_eq!(plays.channels, 1);
        assert_eq!(plays.rate, 48_000);
    }

    #[cfg(feature = "opus")]
    #[test]
    fn opus_is_refused_where_it_isnt_offered() {
        // A PC that doesn't offer mirror.audio.opus ends the stream, as before.
        assert!(SoundDecoder::for_config(&opus_config(2), false).is_none());
        assert!(
            SoundDecoder::for_config(&MirrorAudioConfig { rate: 44_100, ..opus_config(2) }, true).is_none()
        );
        assert!(
            SoundDecoder::for_config(&MirrorAudioConfig { codec: "aac".into(), ..opus_config(2) }, true)
                .is_none()
        );
    }

    #[cfg(feature = "opus")]
    #[test]
    fn a_bad_opus_packet_is_skipped_and_the_next_one_plays() {
        let (mut decoder, _) = SoundDecoder::for_config(&opus_config(2), true).unwrap();
        let packets = opus_tone_packets(2);
        assert!(matches!(decoder.decode(packets[0].clone()), Decoded::Play(_)));
        assert_eq!(decoder.decode(Vec::new()), Decoded::Skip);
        // A code 3 packet that claims frames it doesn't carry.
        assert_eq!(decoder.decode(vec![0xFF]), Decoded::Skip);
        assert_eq!(played(decoder.decode(packets[1].clone())).len(), 960 * 2 * 2);
    }

    #[cfg(feature = "opus")]
    #[test]
    fn only_mono_and_stereo_opus_plays() {
        assert!(SoundDecoder::for_config(&opus_config(0), true).is_none());
        assert!(SoundDecoder::for_config(&opus_config(3), true).is_none());
    }

    const fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    fn screen_view(audio: bool) -> MirrorStart {
        MirrorStart {
            max_size: 1280,
            fps: 30,
            bitrate: 4_000_000,
            audio,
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
        }
    }

    #[test]
    fn a_pcs_sound_comes_with_its_screen_only_where_it_is_sent() {
        assert!(pc_sound_if_offered(screen_view(true), true).audio);
        assert!(!pc_sound_if_offered(screen_view(true), false).audio, "a PC from before it");
        assert!(!pc_sound_if_offered(screen_view(false), true).audio, "not asked for");
        // Play on phone always has its sound; a phone's own sound isn't the PC's.
        let watch = MirrorStart { watch: Some("chrome".into()), ..screen_view(true) };
        assert!(pc_sound_if_offered(watch, false).audio);
        let sound_only = MirrorStart { sound_only: true, ..screen_view(true) };
        assert!(pc_sound_if_offered(sound_only, false).audio);
        let app = MirrorStart { app: Some("com.example".into()), session: 3, ..screen_view(true) };
        assert!(pc_sound_if_offered(app, false).audio);
    }

    #[test]
    fn a_notification_goes_with_its_app_only_to_a_phone_that_opens_it() {
        let app = MirrorStart {
            app: Some("com.example.chat".into()),
            session: 3,
            notification_key: Some("0|com.example.chat|42|null|10123".into()),
            ..screen_view(false)
        };
        assert_eq!(without_unoffered_notification(app.clone(), true), app);
        // A phone from before it opens the app as from its icon.
        let older = without_unoffered_notification(app.clone(), false);
        assert_eq!(older.notification_key, None);
        assert_eq!(MirrorStart { notification_key: app.notification_key.clone(), ..older }, app);
    }

    #[test]
    fn stop_reasons_are_trimmed_and_cut_at_a_character() {
        assert_eq!(
            cap_reason(
                "  Error: no such activity 
"
            ),
            "Error: no such activity"
        );
        let long = "é".repeat(MirrorStop::MAX_REASON);
        let cut = cap_reason(&long);
        assert!(cut.len() <= MirrorStop::MAX_REASON && cut.len() >= MirrorStop::MAX_REASON - 1);
        assert!(cut.chars().all(|c| c == 'é'));
        assert_eq!(cap_reason("   "), "");
    }

    #[test]
    fn video_is_held_only_once_it_is_too_far_ahead() {
        let t = Instant::now();
        let mut pacer = Pacer::default();
        pacer.written(t, 100);
        assert!(!pacer.hold(t + ms(900)), "nothing's known before the first report");
        assert_eq!(pacer.reported(t + ms(100), 1), None);
        assert_eq!(pacer.round_trip(), ms(100));

        pacer.written(t + ms(1000), 1000);
        assert!(!pacer.hold(t + ms(1000 + 100 + 250)), "a round trip plus what's allowed");
        assert_eq!(pacer.next_check(), Some(t + ms(1000 + 100 + 250)));
        assert!(pacer.hold(t + ms(1000 + 100 + 251)));
        assert_eq!(pacer.next_check(), None, "a report ends this wait");
    }

    #[test]
    fn a_wait_lasts_until_everything_arrived_and_measures_the_link() {
        let t = Instant::now();
        let mut pacer = Pacer::default();
        pacer.written(t, 100);
        pacer.reported(t + ms(100), 1);

        // Two 50 kB packets, on a link that takes 1.3 s over them and 100 ms back.
        pacer.written(t + ms(1000), 50_000);
        pacer.written(t + ms(1001), 50_000);
        assert!(pacer.hold(t + ms(1400)));
        assert_eq!(pacer.reported(t + ms(1600), 1), None);
        assert!(pacer.hold(t + ms(1700)), "half of it hasn't arrived");
        let rate = pacer.reported(t + ms(2400), 1).expect("measured");
        assert_eq!(rate, 100_000 * 8 * 1000 / 1300);
        assert!(!pacer.hold(t + ms(2400)));
        assert_eq!(pacer.round_trip(), ms(100), "still the shortest seen");
    }

    #[test]
    fn a_slower_path_replaces_the_round_trip_it_remembers() {
        let t = Instant::now();
        let mut pacer = Pacer::default();
        pacer.written(t, 100);
        pacer.reported(t + ms(5), 1);
        assert_eq!(pacer.round_trip(), ms(5));
        // Wi-Fi went away: everything takes 300 ms now, through a relay.
        let later = t + TRIP_MEMORY + ms(100);
        pacer.written(later, 100);
        pacer.reported(later + ms(300), 1);
        assert_eq!(pacer.round_trip(), ms(300));
    }

    #[test]
    fn a_queued_keyframe_replaces_what_is_ahead_of_it() {
        let kinds = |kinds: &[PacketKind]| -> Vec<PacketKind> {
            let mut batch: Vec<_> = kinds.iter().map(|k| (*k, 0, Vec::new())).collect();
            skip_to_keyframe(&mut batch);
            batch.into_iter().map(|p| p.0).collect()
        };
        use PacketKind::{Config, Frame, Keyframe};
        assert_eq!(kinds(&[Frame, Frame]), [Frame, Frame], "nothing replaces these");
        assert_eq!(kinds(&[Frame, Keyframe, Frame]), [Keyframe, Frame]);
        assert_eq!(kinds(&[Keyframe, Frame, Keyframe]), [Keyframe], "the last one does");
        assert_eq!(kinds(&[Frame, Config, Frame, Keyframe]), [Config, Keyframe], "format changes stay");
    }

    #[test]
    fn reports_of_more_than_was_sent_are_ignored() {
        let t = Instant::now();
        let mut pacer = Pacer::default();
        pacer.written(t, 100);
        assert_eq!(pacer.reported(t + ms(10), 50), None);
        assert_eq!((pacer.in_flight.len(), pacer.in_flight_bytes), (0, 0));
        assert!(!pacer.hold(t + ms(5000)));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_full_queue_drops_frames_until_a_keyframe() {
        let (queue, mut packets) = mpsc::channel(2);
        let stream = MirrorStream {
            queue,
            closed: Arc::default(),
            stop: Arc::default(),
            ended_here: Arc::default(),
            resyncing: Mutex::new(false),
            audio: false,
            link_rate: Arc::default(),
        };
        let send = |kind| tokio::task::block_in_place(|| stream.send(kind, 0, vec![1]));
        assert_eq!(send(PacketKind::Keyframe), MirrorSend::Queued);
        assert_eq!(send(PacketKind::Frame), MirrorSend::Queued);
        assert_eq!(send(PacketKind::Frame), MirrorSend::NeedKeyframe, "full");
        packets.recv().await;
        // Room again, but the decoder needs a fresh start first.
        assert_eq!(send(PacketKind::Frame), MirrorSend::NeedKeyframe);
        assert_eq!(send(PacketKind::Keyframe), MirrorSend::Queued);
        packets.recv().await;
        assert_eq!(send(PacketKind::Frame), MirrorSend::Queued);
        drop(packets);
        assert_eq!(send(PacketKind::Keyframe), MirrorSend::Closed);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn sound_drops_only_what_doesnt_fit() {
        let (queue, mut packets) = mpsc::channel(1);
        let stream = MirrorStream {
            queue,
            closed: Arc::default(),
            stop: Arc::default(),
            ended_here: Arc::default(),
            resyncing: Mutex::new(false),
            audio: true,
            link_rate: Arc::default(),
        };
        let send = |kind| tokio::task::block_in_place(|| stream.send(kind, 0, vec![1]));
        assert_eq!(send(PacketKind::Frame), MirrorSend::Queued);
        assert_eq!(send(PacketKind::Frame), MirrorSend::Dropped, "full");
        packets.recv().await;
        // No keyframe to wait for: the next one goes.
        assert_eq!(send(PacketKind::Frame), MirrorSend::Queued);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn config_packet_wait_does_not_block_resyncing_lock() {
        let (queue, mut packets) = mpsc::channel(1);
        let stream = Arc::new(MirrorStream {
            queue,
            closed: Arc::default(),
            stop: Arc::default(),
            ended_here: Arc::default(),
            resyncing: Mutex::new(false),
            audio: false,
            link_rate: Arc::default(),
        });
        // Fill the 1-slot queue.
        let s1 = stream.clone();
        assert_eq!(
            tokio::task::spawn_blocking(move || s1.send(PacketKind::Keyframe, 0, vec![1])).await.unwrap(),
            MirrorSend::Queued
        );
        // Start a blocking Config send on a background thread while the queue is full.
        let s2 = stream.clone();
        let config_send = tokio::task::spawn_blocking(move || s2.send(PacketKind::Config, 0, vec![2]));
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        // Another caller must still be able to lock `resyncing` and return immediately.
        let s3 = stream.clone();
        let frame_res = tokio::time::timeout(
            std::time::Duration::from_millis(200),
            tokio::task::spawn_blocking(move || s3.send(PacketKind::Frame, 0, vec![3])),
        )
        .await
        .expect("Frame send must not block on resyncing lock")
        .unwrap();
        assert_eq!(frame_res, MirrorSend::NeedKeyframe);
        // Drain the queue so the Config send finishes.
        packets.recv().await;
        assert_eq!(config_send.await.unwrap(), MirrorSend::Queued);
    }

    #[test]
    fn the_first_reason_given_for_closing_is_the_one_kept() {
        let (queue, _packets) = mpsc::channel(1);
        let stream = MirrorStream {
            queue,
            closed: Arc::default(),
            stop: Arc::default(),
            ended_here: Arc::default(),
            resyncing: Mutex::new(false),
            audio: false,
            link_rate: Arc::default(),
        };
        stream.close_because(MirrorEndReason::CaptureEnded);
        // The stop that follows the helper's end mustn't hide it (#1113).
        stream.close_because(MirrorEndReason::StoppedHere);
        stream.close();
        assert!(stream.is_closed());
        assert_eq!(*stream.ended_here.lock().unwrap(), Some(MirrorEndReason::CaptureEnded));
        assert_eq!(stream.send(PacketKind::Frame, 0, vec![1]), MirrorSend::Closed);
    }

    #[test]
    fn a_streams_end_says_which_side_ended_it() {
        // Closed here: what this side said, or a plain stop.
        assert_eq!(SendEnd::Here.describe(Some(MirrorEndReason::CaptureFailed)), ("capture_failed", None));
        assert_eq!(SendEnd::Here.describe(None), ("stopped", None));
        // Ended by the viewer or the link, whatever this side said after.
        assert_eq!(
            SendEnd::ViewerStopped.describe(Some(MirrorEndReason::StoppedHere)),
            ("viewer_stopped", None)
        );
        assert_eq!(
            SendEnd::ViewerLost("timed out".into()).describe(None),
            ("viewer_lost", Some("timed out"))
        );
        assert_eq!(SendEnd::WriteTimeout.describe(None), ("write_timeout", None));
        assert_eq!(SendEnd::WriteFailed("reset".into()).describe(None), ("write_failed", Some("reset")));
        assert_eq!(SendEnd::Dropped.describe(None), ("dropped", None));
        // And on the side that showed it.
        assert_eq!(ShowEnd::Here.describe(), ("stopped_here", None));
        assert_eq!(ShowEnd::SenderEnded.describe(), ("sender_ended", None));
        assert_eq!(ShowEnd::Failed("closed".into()).describe(), ("stream_failed", Some("closed")));
        assert_eq!(ShowEnd::BadFormat.describe(), ("bad_format", None));
        assert_eq!(ShowEnd::ReportFailed.describe(), ("report_failed", None));
    }

    #[test]
    fn end_reasons_are_distinct_codes_the_log_keeps() {
        let codes: Vec<&str> = [
            MirrorEndReason::Stopped,
            MirrorEndReason::StoppedHere,
            MirrorEndReason::StoppedByViewer,
            MirrorEndReason::BankingPause,
            MirrorEndReason::CaptureEnded,
            MirrorEndReason::CaptureFailed,
            MirrorEndReason::BadPacket,
            MirrorEndReason::Replaced,
        ]
        .iter()
        .map(|r| r.code())
        .collect();
        let unique: std::collections::HashSet<&&str> = codes.iter().collect();
        assert_eq!(unique.len(), codes.len());
        // Plain words: the private log writes them as they are.
        assert!(codes.iter().all(|c| c.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')));
        // The fields these lines use are ones the private log writes out.
        for field in ["peer", "kind", "reason", "error", "session"] {
            assert!(crate::diag::layer::SAFE_FIELDS.contains(&field), "{field}");
        }
    }

    fn app(pkg: &str, label: &str, icon: usize) -> PhoneApp {
        PhoneApp {
            pkg: pkg.into(),
            label: label.into(),
            icon: (icon > 0).then(|| vec![7; icon]),
            user_id: None,
            profile_kind: None,
            off: false,
            system: false,
            removed: false,
            no_launcher: false,
        }
    }

    #[test]
    fn the_apps_answer_always_fits_in_a_frame() {
        // As big as an answer gets: every app at the most it may say.
        let label = "\u{1F600}".repeat(100);
        let apps: Vec<PhoneApp> = (0..mirror::MAX_APPS)
            .map(|i| app(&format!("com.{}.a{i}", "x".repeat(240)), &label, mirror::MAX_ICON_BYTES))
            .collect();
        let fitted = fit_apps(apps);
        assert_eq!(fitted.len(), mirror::MAX_APPS, "names stay; icons go");
        let env = Envelope::new(types::MIRROR_APPS, &PhoneApps { apps: fitted.clone() }).unwrap();
        assert!(env.to_cbor().len() <= MAX_FRAME_LEN - APPS_FRAME_MARGIN, "{}", env.to_cbor().len());
        assert!(fitted.iter().any(|a| a.icon.is_some()), "as many icons as fit");
        // The first apps keep theirs; the last ones lose them first.
        let first_without = fitted.iter().position(|a| a.icon.is_none()).unwrap();
        assert!(fitted[first_without..].iter().all(|a| a.icon.is_none()));

        // A usual phone's list goes as it is.
        let usual: Vec<PhoneApp> = (0..120).map(|i| app(&format!("com.example.a{i}"), "App", 4096)).collect();
        assert_eq!(fit_apps(usual.clone()), usual);
    }

    #[test]
    fn only_main_user_apps_can_be_off() {
        let work = |a: PhoneApp| PhoneApp { user_id: Some(10), profile_kind: Some("work".into()), ..a };
        let mut apps = vec![
            PhoneApp { off: true, ..app("com.example.chat", "Chat", 0) },
            work(PhoneApp { off: true, ..app("com.example.chat", "Chat", 0) }),
            work(app("com.example.mail", "Mail", 0)),
        ];
        sanitize_apps(&mut apps);
        let kept: Vec<_> = apps.iter().map(|a| (a.pkg.as_str(), a.user_id, a.off)).collect();
        assert_eq!(kept, [("com.example.chat", None, true), ("com.example.mail", Some(10), false)]);
    }

    #[test]
    fn a_phones_refusals_reach_the_pc_as_themselves() {
        let ok = Envelope::empty(types::OK);
        assert!(AppManageError::from_reply(&ok).is_ok());
        let off = Envelope::error(ErrorCode::Other(app_manage::SWITCH_OFF.into()), "off");
        assert!(matches!(AppManageError::from_reply(&off), Err(AppManageError::SwitchOff)));
        let protected = Envelope::error(ErrorCode::Other(app_manage::PROTECTED.into()), "no");
        assert!(matches!(AppManageError::from_reply(&protected), Err(AppManageError::Protected)));
        let denied = Envelope::error(ErrorCode::Denied, "mirroring is off");
        assert!(matches!(AppManageError::from_reply(&denied), Err(AppManageError::Other(Error::Denied))));
        let unsupported = Envelope::error(ErrorCode::Unsupported, "no");
        assert!(matches!(
            AppManageError::from_reply(&unsupported),
            Err(AppManageError::Other(Error::Unsupported))
        ));
    }
}
