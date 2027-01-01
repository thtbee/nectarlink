// SPDX-License-Identifier: MPL-2.0

use super::*;

// ---- The PC ----

/// Whether `options` asks for a PC's screen itself: not an app window, a
/// player (Play on phone) or a phone's sound on its own.
pub(super) fn is_screen_view(options: &MirrorStart) -> bool {
    options.session == mirror::SCREEN
        && options.app.is_none()
        && options.watch.is_none()
        && !options.sound_only
        && !options.camera
}

/// A phone's view of a PC's screen asks for the PC's sound only from a PC
/// that sends it ([`mirror::CAPTURE_SOUND`]): any other gets the screen alone.
pub(super) fn pc_sound_if_offered(mut options: MirrorStart, offered: bool) -> MirrorStart {
    // One window comes without: the sound is all of the PC's, calls included.
    if options.audio && (options.window.is_some() || (is_screen_view(&options) && !offered)) {
        options.audio = false;
    }
    options
}

/// The notification that opened an app window goes only to a phone that
/// opens its screen there ([`mirror::NOTIFICATION_LINK`], #879); without it
/// the app opens as it would from its icon.
pub(super) fn without_unoffered_notification(options: MirrorStart, offered: bool) -> MirrorStart {
    if offered { options } else { MirrorStart { notification_key: None, ..options } }
}

/// Going on with what the app has open goes only to a phone that gives it
/// back afterwards ([`mirror::APP_CONTINUE`]); without it the app starts anew.
pub(super) fn without_unoffered_continue(options: MirrorStart, offered: bool) -> MirrorStart {
    if offered { options } else { MirrorStart { continue_open: false, ..options } }
}

/// The size of the viewer's monitor goes only to a PC whose screen can serve
/// as one ([`mirror::MONITOR`]); any other shows its screen as it always did.
pub(super) fn without_unoffered_monitor(options: MirrorStart, offered: bool) -> MirrorStart {
    if offered { options } else { MirrorStart { monitor: None, ..options } }
}

pub(crate) async fn start(shared: &Shared, session: &Session, options: MirrorStart) -> Result<()> {
    // Another phone's screen has its own way (`crate::phone_screen`).
    if shared.both_phones(&session.peer) {
        return Err(Error::Unsupported);
    }
    let desktop = is_local_desktop(shared);
    if desktop && shared.is_desktop(&session.peer) {
        return match view_pc(shared, session, options).await? {
            PcViewAnswer::Starting | PcViewAnswer::Asking => Ok(()),
            PcViewAnswer::ViewsThisPc | PcViewAnswer::Stopped | PcViewAnswer::InUse => Err(Error::Denied),
        };
    }
    let mut options = options;
    if !shared.number(&session.peer, &mut options) {
        // Stopped, or asked for anew, before it went out: there's nothing to ask any more.
        return Ok(());
    }
    let (mirroring, run) = (options.session, options.run);
    let answer = ask(shared, session, options, desktop).await;
    if let (Some(run), Err(error)) = (run, &answer) {
        // A PC that asks its user says no at first, and may still show it.
        let may_come = !desktop && matches!(error, Error::Denied);
        if !may_come {
            shared.mirror_runs().not_taken(&session.peer, mirroring, run);
        }
    }
    answer
}

/// The rest of [`start`]: checks `options` against what the other device offers, and sends them.
async fn ask(shared: &Shared, session: &Session, options: MirrorStart, desktop: bool) -> Result<()> {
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
    let options =
        without_unoffered_continue(options, peer_offers(shared, &session.peer, mirror::APP_CONTINUE));
    // Any other PC would show its own screen instead of a new one. Another PC's went to
    // `view_pc`, and a phone serves nobody as a monitor.
    if !desktop && options.monitor.is_some() && !peer_offers(shared, &session.peer, mirror::MONITOR_PHONE) {
        return Err(Error::Unsupported);
    }
    let options = without_unoffered_monitor(options, !desktop);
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
    // Any other phone would ask its user, and nobody here clicked anything.
    if options.no_prompt && !options.sound_only && !peer_offers(shared, &session.peer, mirror::RESUME) {
        return Err(Error::Unsupported);
    }
    if options.camera && !peer_offers(shared, &session.peer, mirror::CAMERA) {
        return Err(Error::Unsupported);
    }
    if options.app_user.is_some() && !peer_offers(shared, &session.peer, mirror::APP_PROFILES) {
        return Err(Error::Unsupported);
    }
    // Any other phone would look for an app of that name.
    if options.shows_desktop() && !peer_offers(shared, &session.peer, mirror::DESKTOP) {
        return Err(Error::Unsupported);
    }
    let env = Envelope::new(types::MIRROR_START, &options)?;
    session.request(env, crate::session::REQUEST_TIMEOUT).await?.expect(types::OK)?;
    Ok(())
}

/// Asks another PC for its screen ([`Node::pc_view_start`](crate::Node::pc_view_start)).
/// Noted before it's sent: two PCs that ask each other at once both hear
/// that the other one is looking, and neither shows anything.
pub(crate) async fn view_pc(
    shared: &Shared,
    session: &Session,
    mut options: MirrorStart,
) -> Result<PcViewAnswer> {
    if !is_local_desktop(shared)
        || !shared.is_desktop(&session.peer)
        || !shared.we_offer(mirror::VIEW)
        || !peer_offers(shared, &session.peer, mirror::CAPTURE_PC)
    {
        return Err(Error::Unsupported);
    }
    if !options.is_valid() || !is_screen_view(&options) {
        return Err(Error::Protocol("invalid options for another PC's screen".into()));
    }
    let serves = peer_offers(shared, &session.peer, mirror::MONITOR);
    // One from before it would ask its user all the same.
    if options.no_prompt && !serves {
        return Err(Error::Denied);
    }
    if !shared.number(&session.peer, &mut options) {
        return Ok(PcViewAnswer::Starting);
    }
    let run = options.run;
    let options = without_unoffered_monitor(options, serves);
    let view = shared.pc_view_asked(&session.peer);
    let answer = async {
        let env = Envelope::new(types::MIRROR_START, &options)?;
        match session.request(env, crate::session::REQUEST_TIMEOUT).await?.expect(types::OK) {
            Ok(()) => Ok(PcViewAnswer::Starting),
            Err(nectarlink_protocol::ProtocolError::Remote { code: ErrorCode::Other(code), .. })
                if code == mirror::ERR_ASKING =>
            {
                Ok(PcViewAnswer::Asking)
            }
            Err(nectarlink_protocol::ProtocolError::Remote { code: ErrorCode::Other(code), .. })
                if code == mirror::ERR_VIEWS_YOU =>
            {
                Ok(PcViewAnswer::ViewsThisPc)
            }
            Err(nectarlink_protocol::ProtocolError::Remote { code: ErrorCode::Other(code), .. })
                if code == mirror::ERR_STOPPED =>
            {
                Ok(PcViewAnswer::Stopped)
            }
            Err(nectarlink_protocol::ProtocolError::Remote { code: ErrorCode::Other(code), .. })
                if code == mirror::ERR_IN_USE =>
            {
                Ok(PcViewAnswer::InUse)
            }
            Err(e) => Err(Error::from(e)),
        }
    }
    .await;
    if !matches!(answer, Ok(PcViewAnswer::Starting | PcViewAnswer::Asking)) {
        shared.pc_view_ended(&session.peer, Some(view));
        if let Some(run) = run {
            shared.mirror_runs().not_taken(&session.peer, mirror::SCREEN, run);
        }
    }
    answer
}

/// Whether this device shows what `peer` sends of its screen and sound: a
/// phone's by its `mirroring` toggle, a PC's to a phone by `pc_mirror`.
/// Another PC's always: it's shown only in a window opened for it here
/// ([`Platform::mirror_sink`](crate::Platform::mirror_sink)).
fn shows_from(shared: &Shared, peer: &DeviceId) -> bool {
    if !is_local_desktop(shared) {
        shared.store.toggle(peer, PC_MIRROR_TOGGLE).ok().flatten().unwrap_or(true)
    } else {
        shared.is_desktop(peer) || shared.toggle_on(peer, TOGGLE)
    }
}

/// Tells the viewer something about its mirroring (`mirror.notice`), by `code`. `run`: which one
/// it's about, by the viewer's number.
pub(crate) async fn notice(session: &Session, mirroring: u32, code: &str, run: Option<u64>) -> Result<()> {
    let body = MirrorNotice { session: mirroring, code: code.to_owned(), run };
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

/// Ends whatever is on as `mirroring` (`mirror.stop`); a phone may say why (`reason`).
pub(crate) async fn stop(session: &Session, mirroring: u32, reason: Option<String>) -> Result<()> {
    send_stop(session, MirrorStop { session: mirroring, reason, run: None, shared: false }).await
}

/// Ends the mirroring that `body` names.
pub(crate) async fn send_stop(session: &Session, body: MirrorStop) -> Result<()> {
    if !body.is_valid() {
        return Err(Error::Protocol("invalid mirror stop".into()));
    }
    let env = Envelope::new(types::MIRROR_STOP, &body)?;
    session.request(env, crate::session::REQUEST_TIMEOUT).await?.expect(types::OK)?;
    Ok(())
}

/// Mouse and keyboard on a phone's mirrored screen or app window (not
/// answered: input is only worth it right away). `typed`: when it was pressed,
/// for the phone to drop it when that's long ago ([`crate::typed_late`]).
pub(crate) async fn input(
    shared: &Shared,
    session: &Session,
    mirroring: u32,
    input: MirrorInput,
    typed: Option<std::time::Instant>,
) -> Result<()> {
    if shared.both_phones(&session.peer) {
        return Err(Error::Unsupported);
    }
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
    // Nor can one before #1856 read the mouse as a mouse.
    if matches!(input, MirrorInput::Mouse { .. }) && !shared.offers(&session.peer, mirror::INPUT_MOUSE)? {
        return Err(Error::Unsupported);
    }
    let mut env = input_envelope(&input, mirroring)?;
    if let Some(typed) = typed {
        crate::typed_late::stamp(&mut env, typed);
    }
    session.send(env).await
}

/// This PC's mouse on the screen of another PC it sees (`mirror.mouse`).
pub(crate) async fn mouse(shared: &Shared, session: &Session, mouse: MirrorMouse) -> Result<()> {
    if !shared.is_desktop(&session.peer) || !peer_offers(shared, &session.peer, mirror::CAPTURE_PC) {
        return Err(Error::Unsupported);
    }
    if !mouse.is_valid() {
        return Err(Error::Protocol("invalid mouse".into()));
    }
    session.send(Envelope::new(types::MIRROR_MOUSE, &mouse)?).await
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
    dpi: Option<u32>,
) -> Result<()> {
    if !shared.toggle_on(&session.peer, TOGGLE) {
        return Err(Error::Denied);
    }
    let msg = MirrorResize { session: mirroring, width, height, zoom, dpi };
    if !msg.is_valid() {
        return Err(Error::Protocol("invalid resize".into()));
    }
    // A phone from before it drops `dpi` and keeps its own density, so pixels
    // sized for `dpi` would draw its app too big: the caller sends it twice the
    // window's logical size and no `dpi` instead.
    if dpi.is_some() && !peer_offers(shared, &session.peer, mirror::RESIZE_DPI) {
        return Err(Error::Unsupported);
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

/// The PC's mouse goes over to a phone at `edge`, `y` of the way along it: the
/// phone's screen as its pointer sees it. Fails when the phone can't show a
/// pointer of its own right now (no Elevated), or is from before it took the
/// mouse at its top and bottom edges.
pub(crate) async fn pointer_enter(
    shared: &Shared,
    session: &Session,
    edge: PointerEdge,
    y: f32,
) -> Result<PointerScreen> {
    pointer_allowed(shared, session)?;
    let motion = shared.offers(&session.peer, mirror::POINTER_MOTION)?.then(crate::pointer::next_visit);
    let body = PointerEnter { edge, y, motion };
    if !body.is_valid() {
        return Err(Error::Protocol("invalid pointer.enter".into()));
    }
    // One from before these edges can't read the message, and says nothing.
    if edge.is_level() && !shared.offers(&session.peer, mirror::POINTER_EDGES)? {
        return Err(Error::Unsupported);
    }
    let env = Envelope::new(types::POINTER_ENTER, &body)?;
    let screen: PointerScreen =
        session.request(env, POINTER_ENTER_TIMEOUT).await?.expect_body(types::POINTER_ENTER)?;
    if !screen.is_valid() {
        return Err(Error::Protocol("invalid pointer screen".into()));
    }
    crate::pointer::entered(session, motion).await;
    Ok(screen)
}

/// Moves the phone's pointer (not answered: only worth it right away).
pub(crate) async fn pointer_move(shared: &Shared, session: &Arc<Session>, moved: PointerMove) -> Result<()> {
    pointer_allowed(shared, session)?;
    if !moved.is_valid() {
        return Err(Error::Protocol("invalid pointer.move".into()));
    }
    crate::pointer::send(session, moved).await
}

/// Where the phone's pointer is, in pixels of its [`PointerScreen`].
pub(crate) async fn pointer_where(shared: &Shared, session: &Session) -> Result<PointerAt> {
    pointer_allowed(shared, session)?;
    crate::pointer::before_where(session).await?;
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
    crate::pointer::left(session).await;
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
        if app.icon.as_ref().is_some_and(|i| {
            i.len() > mirror::MAX_ICON_BYTES || nectarlink_protocol::messages::is_oversized_picture(i)
        }) {
            app.icon = None;
        }
    }
    apps.sort_by_cached_key(|a| (a.label.to_lowercase(), a.user_id.unwrap_or(0)));
    Ok(apps)
}

/// `mirror.apps.icons`: an entry for each app the phone answered, blank where
/// it has no icon.
pub(crate) async fn app_icons(
    shared: &Shared,
    session: &Session,
    apps: Vec<AppIconKey>,
) -> Result<Vec<PhoneAppIcon>> {
    if !shared.toggle_on(&session.peer, TOGGLE) {
        return Err(Error::Denied);
    }
    if !peer_offers(shared, &session.peer, mirror::APP_ICONS) {
        return Err(Error::Unsupported);
    }
    let request = AppIconsGet { apps };
    if !request.is_valid() {
        return Err(Error::Protocol("invalid app icon request".into()));
    }
    let request = AppIconsGet { apps: unique_icon_keys(request.apps) };
    let env = Envelope::new(types::MIRROR_APP_ICONS, &request)?;
    let AppIconsList { mut icons } = session
        .request(env, crate::session::REQUEST_TIMEOUT)
        .await?
        .expect_body(types::MIRROR_APP_ICONS_LIST)?;
    keep_asked_icons(&request.apps, &mut icons);
    Ok(icons)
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
        app.icon_rev = None;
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
        // A PC offers its list only while it shares or a screen switch is on there, for
        // any device. To another PC that's a no like the one it gives with the list on
        // offer: it lists them once its user said yes.
        if is_local_desktop(shared) && shared.is_desktop(&session.peer) {
            return Err(Error::Denied);
        }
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
    // Another phone's only as the answer to a question of this one's.
    let mut from_phone = None;
    if shared.both_phones(&peer) {
        from_phone = shared.phone_screen_arrives(&peer);
        if from_phone.is_none() {
            return refuse(send, recv);
        }
    } else if !shared.we_offer(mirror::VIEW) || !shows_from(&shared, &peer) {
        return refuse(send, recv);
    }
    let mut recv = tokio::io::BufReader::with_capacity(64 * 1024, recv);
    // Which one it is, by this device's number.
    let mut run = None;
    let first = match read_video_packet(&mut recv).await {
        Ok(Some(p)) if p.kind == PacketKind::Config => {
            let config = MirrorConfig::from_cbor(&p.data).ok().filter(|c| c.is_valid());
            run = MirrorRun::of(&p.data);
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
    if from_phone.is_some() && mirroring != mirror::SCREEN {
        return refuse(send, recv.into_inner());
    }
    let run = run.filter(|_| from_phone.is_none() && shared.numbers_runs(&peer));
    if !shared.mirror_runs().waits_for(&peer, mirroring, run) {
        tracing::info!(peer = %peer.short(), session = mirroring, "a stream came for a mirroring that's over");
        return refuse(send, recv.into_inner());
    }
    let Some(sink) = shared.platform.mirror_sink(&peer, mirroring) else {
        return refuse(send, recv.into_inner());
    };
    // Another PC's screen: which ask of ours this answers.
    let view = shared.pc_view(&peer).filter(|_| mirroring == mirror::SCREEN);
    // Ready to be stopped before anyone hears it's showing: a stop sent the
    // moment it appears must not be lost.
    let stopped = shared.new_mirror_stop(&peer, mirroring, mirror::OP_VIDEO, run);
    let started_at = std::time::Instant::now();
    let (title, target) = if from_phone.is_some() {
        (crate::phone_screen::SEEN_TITLE.to_owned(), crate::phone_screen::TIMELINE_TARGET)
    } else if mirroring == mirror::SCREEN {
        ("Screen mirroring".to_owned(), "mirror")
    } else {
        (format!("App window #{mirroring}"), "mirror")
    };
    let tl_row = shared.record_timeline(crate::timeline::NewTimelineEntry {
        kind: crate::TimelineKind::Session,
        device_id: peer,
        device_name: shared.peer_name(&peer),
        incoming: true,
        timestamp: crate::now_unix(),
        title,
        detail: format!("{}×{}", config.width, config.height),
        target: target.into(),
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
            Err(e) => break ShowEnd::failed(&e),
        }
        if reports && let Err(e) = send.write_all(&[1]).await {
            break match e {
                iroh::endpoint::WriteError::ConnectionLost(e) => ShowEnd::ConnectionLost(e.to_string()),
                _ => ShowEnd::ReportFailed,
            };
        }
    };
    // A session's end stops its streams too, and can get here before the stream's own
    // error does: still the connection's doing, not a stop.
    let end = match end {
        ShowEnd::Here
            if shared.session(&peer).is_none() && shared.store.is_paired(&peer).unwrap_or(false) =>
        {
            ShowEnd::ConnectionLost("the session ended".into())
        }
        end => end,
    };
    if let Some(from_phone) = &mut from_phone {
        from_phone.lost = matches!(end, ShowEnd::ConnectionLost(_));
    }
    // Which side ended it and why (#1113).
    end.log(&peer, mirroring, "video", started_at);
    let _ = recv.into_inner().stop(VarInt::from_u32(mirror::STOPPED));
    let _ = send.finish();
    if let Some(row_id) = tl_row {
        shared.finish_timeline_session(row_id, started_at.elapsed().as_secs().max(1));
    }
    if shared.clear_mirror_stop(&peer, mirroring, mirror::OP_VIDEO, &stopped) {
        shared.pc_view_ended(&peer, view);
        sink.ended();
        if matches!(end, ShowEnd::ConnectionLost(_)) {
            let code = if shared.sleeps(&peer) { PHONE_ASLEEP } else { CONNECTION_LOST }.to_owned();
            shared.emit(NodeEvent::MirrorNotice { device: peer, session: mirroring, code });
        }
        // Asked for anew meanwhile: that one isn't over because this one is. A lost
        // connection ends both.
        let lost = matches!(end, ShowEnd::ConnectionLost(_));
        if lost || !shared.mirror_runs().asked_since(&peer, mirroring, run) {
            shared.emit(NodeEvent::Mirroring { device: peer, session: mirroring, on: false });
        }
    }
}

/// A phone opened a sound stream (its header already read).
pub(crate) async fn receive_audio(
    shared: Arc<Shared>,
    peer: DeviceId,
    mut send: SendStream,
    recv: RecvStream,
) {
    // Sound comes with the screen, or on its own (`MirrorStart::sound_only`);
    // the app gives a sink for either.
    let listens = shared.we_offer(mirror::LISTEN) && !shared.both_phones(&peer);
    let listens = listens && shows_from(&shared, &peer);
    let refuse = |mut send: SendStream, mut recv: RecvStream| {
        let _ = send.reset(VarInt::from_u32(mirror::STOPPED));
        let _ = recv.stop(VarInt::from_u32(mirror::STOPPED));
    };
    let mut recv = tokio::io::BufReader::with_capacity(16 * 1024, recv);
    // The app gives a sink for what it plays now, so which mirroring this is of comes first.
    let (mut first, mut run) = (None, None);
    if listens && shared.numbers_runs(&peer) {
        first = read_sound_packet(&mut recv).await.ok().flatten();
        run = first.as_ref().filter(|p| p.kind == PacketKind::Config).and_then(|p| MirrorRun::of(&p.data));
        if first.is_none() || !shared.mirror_runs().waits_for(&peer, mirror::SCREEN, run) {
            return refuse(send, recv.into_inner());
        }
    }
    let sink = listens.then(|| shared.platform.mirror_sink(&peer, mirror::SCREEN)).flatten();
    let Some(sink) = sink else {
        return refuse(send, recv.into_inner());
    };
    let stopped = shared.new_mirror_stop(&peer, mirror::SCREEN, mirror::OP_AUDIO, run);
    let started_at = std::time::Instant::now();
    let mut decoder = SoundDecoder::Pcm;
    let end = loop {
        let packet = match first.take() {
            Some(packet) => Ok(Some(packet)),
            None => tokio::select! {
                _ = stopped.notified() => break ShowEnd::Here,
                packet = read_sound_packet(&mut recv) => packet,
            },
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
            Err(e) => break ShowEnd::failed(&e),
        }
    };
    end.log(&peer, mirror::SCREEN, "sound", started_at);
    let _ = recv.into_inner().stop(VarInt::from_u32(mirror::STOPPED));
    let _ = send.finish();
    if shared.clear_mirror_stop(&peer, mirror::SCREEN, mirror::OP_AUDIO, &stopped) {
        sink.audio_ended();
    }
}
