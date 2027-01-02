// SPDX-License-Identifier: MPL-2.0

use super::*;

impl Node {
    // ---- Screen mirroring (docs/protocol/mirror.md) ----

    /// Asks a paired phone for its screen. The phone asks its user; video
    /// then arrives through [`Platform::mirror_sink`](crate::Platform::mirror_sink).
    pub async fn mirror_start(&self, peer: DeviceId, options: crate::MirrorStart) -> Result<()> {
        let session = self.connected(&peer)?;
        crate::mirror::start(&self.shared, &session, options).await
    }

    /// Asks another paired PC for its screen. Its user is asked there unless
    /// this PC may see it already; the answer says which. Video then arrives
    /// as from a phone, and a no as [`NodeEvent::MirrorNotice`](crate::NodeEvent)
    /// `pc_refused`. `Unsupported` for a PC that doesn't offer
    /// `mirror.capture.pc`.
    pub async fn pc_view_start(
        &self,
        peer: DeviceId,
        options: crate::MirrorStart,
    ) -> Result<crate::PcViewAnswer> {
        let session = self.connected(&peer)?;
        crate::mirror::view_pc(&self.shared, &session, options).await
    }

    /// Whether this PC still waits for the screen of the PC `peer`, or shows it: not once
    /// either side stopped it, or the connection it was asked for over is gone.
    pub fn views_pc(&self, peer: &DeviceId) -> bool {
        self.shared.pc_view(peer).is_some()
    }

    /// Stops showing a phone's screen or app window (`mirroring`), and
    /// tells the phone.
    pub async fn mirror_stop(&self, peer: DeviceId, mirroring: u32) {
        self.mirror_end(peer, mirroring, None).await;
    }

    /// [`mirror_stop`](Self::mirror_stop), saying why it ended (a phone's
    /// app window whose app couldn't start), for the PC to show its user.
    /// A reason over 300 bytes is cut short.
    pub async fn mirror_end(&self, peer: DeviceId, mirroring: u32, reason: Option<String>) {
        let reason = reason.map(|r| crate::mirror::cap_reason(&r)).filter(|r| !r.is_empty());
        let shown = self.shared.stop_showing(&peer, mirroring);
        if !shown {
            // The sender (phone or PC) ended what it was sending. Kept as going on, it
            // would confuse reverse-direction PC-to-PC mirror toggles.
            self.shared.remove_outgoing_mirror_session(&peer, mirroring);
        }
        if mirroring == crate::MIRROR_SCREEN {
            lock(&self.shared.pc_camera_views).remove(&peer);
            lock(&self.shared.pc_views).remove(&peer);
        }
        lock(&self.shared.mirror_runs).stop_all(&peer, mirroring);
        if let Ok(session) = self.connected(&peer) {
            let _ = crate::mirror::stop(&session, mirroring, reason).await;
        }
    }

    // Between two devices that number their mirrorings (`MIRROR_RUN`), these name one of them.
    // Everything above is for all that's on as that session, in both directions, whatever its
    // number: what a user here ends, say.

    /// Numbers what's asked of `peer` next as `mirroring`, for
    /// [`MirrorStart::run`](crate::MirrorStart): from now on a stop of an earlier one doesn't
    /// touch it, and stopping it before [`Self::mirror_start`] keeps that from going out.
    /// `None` with a device that doesn't go by numbers. Without this the core numbers it itself.
    pub fn mirror_new_run(&self, peer: DeviceId, mirroring: u32) -> Option<u64> {
        self.shared.numbers_runs(&peer).then(|| lock(&self.shared.mirror_runs).ask(&peer, mirroring))
    }

    /// The number of the newest that was asked of `peer` as `mirroring`, until it's stopped.
    /// Take it before a stop that's sent later, or that may meet the next start.
    pub fn mirror_run(&self, peer: DeviceId, mirroring: u32) -> Option<u64> {
        lock(&self.shared.mirror_runs).asked(&peer, mirroring)
    }

    /// The number of the newest that `peer` asked for as `mirroring` and that this device took,
    /// or asks its user about.
    pub fn mirror_given(&self, peer: DeviceId, mirroring: u32) -> Option<u64> {
        lock(&self.shared.mirror_runs).given(&peer, mirroring)
    }

    /// Whether `peer` has stopped `run`, which it asked for: a question about it is over.
    pub fn mirror_run_is_over(&self, peer: DeviceId, mirroring: u32, run: u64) -> bool {
        lock(&self.shared.mirror_runs).is_over(&peer, mirroring, run)
    }

    /// Stops what this device asked for with number `run`, and what it asked for before that. One
    /// asked for since goes on, and so does what `peer` sees of this device. Without a number it's
    /// [`Self::mirror_stop`]. Returns once a phone has closed its app window.
    pub async fn mirror_stop_run(&self, peer: DeviceId, mirroring: u32, run: Option<u64>) {
        let Some(run) = run else { return self.mirror_stop(peer, mirroring).await };
        self.shared.stop_showing_up_to(&peer, mirroring, Some(run));
        let newest = lock(&self.shared.mirror_runs).stop_asked(&peer, mirroring, run);
        if newest && mirroring == crate::MIRROR_SCREEN {
            lock(&self.shared.pc_views).remove(&peer);
        }
        self.send_stop(peer, mirroring, None, run, false).await;
    }

    /// Stops the newest that this device asked of `peer` as `mirroring`, and with a device that goes
    /// by numbers nothing else. When there's none any more, as after a stop there, `peer` isn't told:
    /// a stop without a number would end what it sees of this device.
    pub async fn mirror_stop_asked(&self, peer: DeviceId, mirroring: u32) {
        let run = self.mirror_run(peer, mirroring);
        if run.is_some() || !self.shared.numbers_runs(&peer) {
            self.mirror_stop_run(peer, mirroring, run).await;
        } else {
            self.shared.stop_showing(&peer, mirroring);
        }
    }

    /// The other way round: `peer` stops waiting for the newest it asked of this device, or seeing
    /// it. When there's none, a device that goes by numbers isn't told anything.
    pub async fn mirror_end_given(&self, peer: DeviceId, mirroring: u32) {
        let run = self.mirror_given(peer, mirroring);
        if run.is_some() || !self.shared.numbers_runs(&peer) {
            self.mirror_end_run(peer, mirroring, run, None).await;
        }
    }

    /// What this device showed `peer` for its number `run` is over, or never began: `peer` stops
    /// waiting for that one, and for no newer one. Without a number it's [`Self::mirror_end`].
    pub async fn mirror_end_run(
        &self,
        peer: DeviceId,
        mirroring: u32,
        run: Option<u64>,
        reason: Option<String>,
    ) {
        let Some(run) = run else { return self.mirror_end(peer, mirroring, reason).await };
        let newest = lock(&self.shared.mirror_runs).stop_given(&peer, mirroring, run);
        if newest {
            self.shared.remove_outgoing_mirror_session(&peer, mirroring);
            if mirroring == crate::MIRROR_SCREEN {
                lock(&self.shared.pc_camera_views).remove(&peer);
            }
        }
        self.send_stop(peer, mirroring, reason, run, true).await;
    }

    async fn send_stop(
        &self,
        peer: DeviceId,
        mirroring: u32,
        reason: Option<String>,
        run: u64,
        shared: bool,
    ) {
        let reason = reason.map(|r| crate::mirror::cap_reason(&r)).filter(|r| !r.is_empty());
        let stop =
            nectarlink_protocol::messages::MirrorStop { session: mirroring, reason, run: Some(run), shared };
        if let Ok(session) = self.connected(&peer) {
            let _ = crate::mirror::send_stop(&session, stop).await;
        }
    }

    /// Asks a phone for a keyframe (the decoder lost its place).
    pub async fn mirror_keyframe(&self, peer: DeviceId, mirroring: u32) {
        if let Ok(session) = self.connected(&peer) {
            crate::mirror::request_keyframe(&session, mirroring).await;
        }
    }

    /// Opens a notification in an existing mirrored app window.
    pub async fn mirror_open_notification(&self, peer: DeviceId, mirroring: u32, key: String) -> Result<()> {
        let session = self.connected(&peer)?;
        crate::mirror::open_notification(&self.shared, &session, mirroring, key).await
    }

    /// Resizes an app window's display (`mirroring` != 0) on a phone; the app
    /// draws at `dpi` when given, or `zoom` percent of its usual size (100: as
    /// it is) when `dpi` is absent.
    pub async fn mirror_resize(
        &self,
        peer: DeviceId,
        mirroring: u32,
        width: u32,
        height: u32,
        zoom: u32,
        dpi: Option<u32>,
    ) -> Result<()> {
        let session = self.connected(&peer)?;
        crate::mirror::resize(&self.shared, &session, mirroring, width, height, zoom, dpi).await
    }

    /// Updates `stay_awake` and `screen_off` while mirroring a phone's screen (`session == 0`).
    pub async fn mirror_power(&self, peer: DeviceId, stay_awake: bool, screen_off: bool) -> Result<()> {
        let session = self.connected(&peer)?;
        crate::mirror::power(&self.shared, &session, stay_awake, screen_off).await
    }

    /// Turns a mirrored phone's screen to landscape or portrait (#473).
    pub async fn mirror_rotate(&self, peer: DeviceId, landscape: bool) -> Result<()> {
        let session = self.connected(&peer)?;
        crate::mirror::rotate(&self.shared, &session, landscape).await
    }

    /// Tells `peer` how loud the phone's sound plays on the PC (`0..=100`,
    /// #577). Only to a device that offers `mirror.volume`.
    pub async fn mirror_volume(&self, peer: DeviceId, level: u8) -> Result<()> {
        let session = self.connected(&peer)?;
        crate::mirror::volume(&self.shared, &session, level).await
    }

    /// Sends a mirrored phone's sound to this PC, or leaves it on the phone.
    pub async fn mirror_sound(&self, peer: DeviceId, on: bool) -> Result<()> {
        let session = self.connected(&peer)?;
        crate::mirror::sound(&self.shared, &session, on).await
    }

    /// The PC's mouse and keyboard on a phone's mirrored screen or app window.
    pub async fn mirror_input(
        &self,
        peer: DeviceId,
        mirroring: u32,
        input: crate::MirrorInput,
    ) -> Result<()> {
        let session = self.connected(&peer)?;
        crate::pointer::before_other_input(&session).await?;
        crate::mirror::input(&self.shared, &session, mirroring, input, None).await
    }

    /// The same for a key or text pressed at `typed` for the phone's own screen: the
    /// phone doesn't type it any more when it comes more than
    /// [`TYPED_TOO_LATE`](crate::TYPED_TOO_LATE) late.
    pub async fn mirror_typed(
        &self,
        peer: DeviceId,
        input: crate::MirrorInput,
        typed: std::time::Instant,
    ) -> Result<()> {
        let session = self.connected(&peer)?;
        crate::pointer::before_other_input(&session).await?;
        crate::mirror::input(&self.shared, &session, crate::MIRROR_SCREEN, input, Some(typed)).await
    }

    /// This PC's mouse on the screen of another PC it sees. Not answered: the
    /// other PC drops it while this one may not control it, and asks its user
    /// once.
    pub async fn mirror_mouse(&self, peer: DeviceId, mouse: crate::MirrorMouse) -> Result<()> {
        let session = self.connected(&peer)?;
        crate::mirror::mouse(&self.shared, &session, mouse).await
    }

    /// Sends this phone's stylus to a paired PC whose screen it views, as
    /// that PC's pen tablet (`docs/protocol/mirror.md` §4.2): `samples` in
    /// order, oldest first. Doesn't wait for the network, so the app can call
    /// it for every pen event; while the pen stays near the screen, the
    /// newest sample is repeated until it goes away. `Unsupported` for a PC
    /// that doesn't offer `mirror.pen`.
    pub fn mirror_pen(&self, peer: DeviceId, samples: &[crate::PenSample]) -> Result<()> {
        let session = self.connected(&peer)?;
        crate::pen::send(&self.shared, &session, samples)
    }

    /// Asks a paired PC to play this phone's sound (#398); only one that
    /// offers `mirror.listen.ask`. The PC then starts it as usual.
    pub async fn ask_pc_for_phone_sound(&self, pc: DeviceId) -> Result<()> {
        let session = self.connected(&pc)?;
        if !self.shared.offers(&pc, nectarlink_protocol::messages::mirror::LISTEN_ASK)? {
            return Err(Error::Unsupported);
        }
        let env = Envelope::empty(types::MIRROR_LISTEN_ASK);
        session.request(env, crate::session::REQUEST_TIMEOUT).await?.expect(types::OK)?;
        Ok(())
    }

    /// Asks a paired PC to show this phone's screen; only one that offers
    /// `mirror.view.ask`. The PC then asks for it as usual, with
    /// [`Platform::mirror_requested`](crate::Platform::mirror_requested) here.
    pub async fn ask_pc_to_show_screen(&self, pc: DeviceId) -> Result<()> {
        let session = self.connected(&pc)?;
        if !self.shared.offers(&pc, nectarlink_protocol::messages::mirror::VIEW_ASK)? {
            return Err(Error::Unsupported);
        }
        let env = Envelope::empty(types::MIRROR_VIEW_ASK);
        session.request(env, crate::session::REQUEST_TIMEOUT).await?.expect(types::OK)?;
        Ok(())
    }

    /// Sends a mirroring status to the viewer, by `code` (`mirror.notice`).
    pub async fn mirror_notice(&self, peer: DeviceId, mirroring: u32, code: &str) -> Result<()> {
        if !self.shared.is_phone() && code == crate::MIRROR_NOTICE_PC_CAPTURE_FAILED {
            self.shared.remove_outgoing_mirror_session(&peer, mirroring);
        }
        let session = self.connected(&peer)?;
        crate::mirror::notice(&session, mirroring, code, None).await
    }

    /// The same about the one `peer` asked for with number `run`: it's dropped there when `peer`
    /// has asked for another since.
    pub async fn mirror_notice_run(
        &self,
        peer: DeviceId,
        mirroring: u32,
        code: &str,
        run: Option<u64>,
    ) -> Result<()> {
        if !self.shared.is_phone() && code == crate::MIRROR_NOTICE_PC_CAPTURE_FAILED {
            self.shared.remove_outgoing_mirror_session(&peer, mirroring);
        }
        let session = self.connected(&peer)?;
        crate::mirror::notice(&session, mirroring, code, run).await
    }

    /// A paired PC's open windows, if that PC allows screen sharing.
    pub async fn mirror_windows(&self, peer: DeviceId) -> Result<Vec<crate::MirrorWindow>> {
        let session = self.connected(&peer)?;
        crate::mirror::windows(&self.shared, &session).await
    }

    /// A PC's screens, to pick the one to view (`MirrorStart::display`);
    /// empty from a PC that only shares its main one.
    pub async fn mirror_displays(&self, peer: DeviceId) -> Result<Vec<crate::MirrorDisplay>> {
        self.mirror_displays_with_previews(peer, false).await
    }

    pub async fn mirror_displays_with_previews(
        &self,
        peer: DeviceId,
        want_previews: bool,
    ) -> Result<Vec<crate::MirrorDisplay>> {
        let session = self.connected(&peer)?;
        crate::mirror::displays(&self.shared, &session, want_previews).await
    }

    /// Asks a phone to uninstall `pkg` (D349); only one that offers
    /// `mirror.apps.uninstall`. `Ok` once the phone says it's gone.
    pub async fn uninstall_phone_app(&self, phone: DeviceId, pkg: String) -> Result<()> {
        let session = self.connected(&phone)?;
        if !self.shared.offers(&phone, nectarlink_protocol::messages::mirror::APP_UNINSTALL)? {
            return Err(Error::Unsupported);
        }
        let body = nectarlink_protocol::messages::AppUninstall { pkg };
        if !body.is_valid() {
            return Err(Error::Protocol("not an app".into()));
        }
        let env = Envelope::new(types::MIRROR_APP_UNINSTALL, &body)?;
        // The phone waits for the app to be gone before it answers.
        session.request(env, Duration::from_secs(20)).await?.expect(types::OK)?;
        Ok(())
    }

    /// The apps a phone can open in windows of their own (Elevated), by name.
    pub async fn mirror_apps(&self, peer: DeviceId) -> Result<Vec<crate::PhoneApp>> {
        let session = self.connected(&peer)?;
        crate::mirror::apps(&self.shared, &session, false).await
    }

    /// Like [`mirror_apps`](Self::mirror_apps), with the apps turned off on
    /// the phone too (`off`), from a phone that looks after its apps for this
    /// PC (#762); from others, the same list.
    pub async fn mirror_apps_with_off(&self, peer: DeviceId) -> Result<Vec<crate::PhoneApp>> {
        let session = self.connected(&peer)?;
        crate::mirror::apps(&self.shared, &session, true).await
    }

    /// Sharper icons (up to [`crate::MIRROR_HD_ICON_PX`] a side) of 1 to
    /// [`crate::MIRROR_MAX_ICON_BATCH`] of a phone's apps. A phone without
    /// `mirror.apps.icons` gives [`Error::Unsupported`]; an entry without a
    /// `png` means it has no icon for that app.
    pub async fn mirror_app_icons(
        &self,
        peer: DeviceId,
        apps: Vec<crate::AppIconKey>,
    ) -> Result<Vec<crate::PhoneAppIcon>> {
        let session = self.connected(&peer)?;
        crate::mirror::app_icons(&self.shared, &session, apps).await
    }

    /// Every app of a phone's main user, without icons (#762): preinstalled
    /// ones and ones without an icon too, turned off and removed ones, each
    /// marked. Only from a phone that offers `mirror.apps.all`; others give
    /// [`Error::Unsupported`].
    pub async fn mirror_all_apps(&self, peer: DeviceId) -> Result<Vec<crate::PhoneApp>> {
        let session = self.connected(&peer)?;
        crate::mirror::all_apps(&self.shared, &session).await
    }

    /// Asks a phone to do `action` (one of [`crate::app_manage::ACTIONS`]) to
    /// one of its apps, `pkg` (#762). `Ok` once the phone checked it's done;
    /// the phone's own refusals come back as themselves.
    pub async fn manage_phone_app(
        &self,
        phone: DeviceId,
        pkg: String,
        action: &str,
    ) -> std::result::Result<(), crate::AppManageError> {
        let session = self.connected(&phone)?;
        if !self.shared.offers(&phone, nectarlink_protocol::messages::mirror::APP_MANAGE)? {
            return Err(Error::Unsupported.into());
        }
        let body = nectarlink_protocol::messages::AppManage { pkg, action: action.to_owned() };
        if !body.is_valid() || !crate::app_manage::is_action(action) {
            return Err(Error::Protocol("not an app or not an action".into()).into());
        }
        // Removing and restoring only go to a phone that takes them.
        if crate::app_manage::needs_all(action)
            && !self.shared.offers(&phone, nectarlink_protocol::messages::mirror::APP_LIST_ALL)?
        {
            return Err(Error::Unsupported.into());
        }
        let env = Envelope::new(types::MIRROR_APP_MANAGE, &body).map_err(Error::from)?;
        let reply = session.request(env, crate::mirror::APP_MANAGE_TIMEOUT).await?;
        crate::AppManageError::from_reply(&reply)
    }

    /// The PC's mouse goes over to `peer` at `edge`, `y` (0 to 1) of the way
    /// along it: the phone's screen as its pointer sees it (#107).
    pub async fn pointer_enter(
        &self,
        peer: DeviceId,
        edge: crate::PointerEdge,
        y: f32,
    ) -> Result<crate::PointerScreen> {
        let session = self.connected(&peer)?;
        crate::mirror::pointer_enter(&self.shared, &session, edge, y).await
    }

    /// Wakes a resting or quiet transport path ahead of a pointer handoff by
    /// sending a lightweight protocol ping.
    pub async fn warm_link(&self, peer: DeviceId) {
        let Ok(session) = self.connected(&peer) else { return };
        if !session.needs_warm() {
            return;
        }
        let Ok(env) = Envelope::new(types::PING, &nectarlink_protocol::messages::Ping { ts: 0 }) else {
            return;
        };
        let _ = session.request(env, std::time::Duration::from_secs(2)).await;
    }

    /// Moves the PC's mouse on `peer` by counts, with buttons held and the wheel turned.
    pub async fn pointer_move(&self, peer: DeviceId, moved: crate::PointerMove) -> Result<()> {
        let session = self.connected(&peer)?;
        crate::mirror::pointer_move(&self.shared, &session, moved).await
    }

    /// Where the PC's mouse is on `peer`, in pixels.
    pub async fn pointer_where(&self, peer: DeviceId) -> Result<crate::PointerAt> {
        let session = self.connected(&peer)?;
        crate::mirror::pointer_where(&self.shared, &session).await
    }

    /// The PC's mouse came back from `peer`.
    pub async fn pointer_leave(&self, peer: DeviceId) -> Result<()> {
        let session = self.connected(&peer)?;
        crate::mirror::pointer_leave(&session).await
    }

    /// Opens this phone's video stream to a PC that asked for the screen
    /// or an app window.
    pub async fn mirror_open(&self, peer: DeviceId) -> Result<crate::MirrorStream> {
        self.open_mirror_stream(peer, false, None).await
    }

    /// Opens this phone's sound stream to a PC that asked for the screen
    /// with its sound.
    pub async fn mirror_open_audio(&self, peer: DeviceId) -> Result<crate::MirrorStream> {
        self.open_mirror_stream(peer, true, None).await
    }

    /// Opens the picture's or (`audio`) the sound's stream for what `peer` asked for as
    /// `mirroring` with number `run`. The stream carries the number, so `peer` never takes it for
    /// another one, and `Denied` when `peer` has stopped that one meanwhile. Without a number it's
    /// [`Self::mirror_open`] or [`Self::mirror_open_audio`].
    pub async fn mirror_open_run(
        &self,
        peer: DeviceId,
        mirroring: u32,
        audio: bool,
        run: Option<u64>,
    ) -> Result<crate::MirrorStream> {
        self.open_mirror_stream(peer, audio, run.map(|run| (mirroring, run))).await
    }

    /// The PC asked for the stream a moment ago, but the connection it asked
    /// over can drop or be replaced (a reconnect, a duplicate connection
    /// resolved) before the stream opens. Waits for the connection to come
    /// back, and retries once on a new one.
    async fn open_mirror_stream(
        &self,
        peer: DeviceId,
        audio: bool,
        of: Option<(u32, u64)>,
    ) -> Result<crate::MirrorStream> {
        if self.shared.both_phones(&peer) {
            return Err(Error::Denied);
        }
        let first = self.connected_soon(&peer).await?;
        match crate::mirror::open(&self.shared, &first, audio, of).await {
            Err(err @ (Error::Offline | Error::Network(_))) => {
                let next = self.connected_soon(&peer).await?;
                if Arc::ptr_eq(&next, &first) {
                    return Err(err);
                }
                crate::mirror::open(&self.shared, &next, audio, of).await
            }
            other => other,
        }
    }

    // ---- One phone's screen on another (docs/protocol/mirror.md §10) ----

    /// Asks a paired phone or tablet for its screen, its longer side at most
    /// `max_size` pixels. `None` once it asks its user: the picture then comes
    /// through [`Platform::mirror_sink`](crate::Platform::mirror_sink) after a
    /// yes. However it ends, [`NodeEvent::PhoneScreenOver`](crate::NodeEvent)
    /// says so once. Otherwise why it isn't even asked there.
    pub async fn phone_screen_ask(
        &self,
        peer: DeviceId,
        max_size: u32,
    ) -> Result<Option<crate::PhoneScreenEnd>> {
        let session = self.connected(&peer)?;
        crate::phone_screen::ask(&self.shared, &session, max_size).await
    }

    /// Stops looking at `peer`'s screen, or waiting for it.
    pub async fn phone_screen_leave(&self, peer: DeviceId) {
        crate::phone_screen::leave(&self.shared, peer).await;
    }

    /// A finger, a key or text for the phone whose screen is shown here.
    pub async fn phone_screen_input(&self, peer: DeviceId, input: crate::MirrorInput) -> Result<()> {
        let session = self.connected(&peer)?;
        crate::phone_screen::input(&self.shared, &session, input).await
    }

    /// Someone on this phone answered question `ask`. True when a yes counts:
    /// ask Android for the capture then. It's still ended with
    /// [`Self::phone_screen_end`] if Android's question gets a no.
    pub async fn phone_screen_answer(&self, ask: u64, yes: bool) -> bool {
        crate::phone_screen::answer(&self.shared, ask, yes).await
    }

    /// Opens this phone's video stream for `ask`, after its yes and Android's.
    pub async fn phone_screen_open(&self, ask: u64) -> Result<crate::MirrorStream> {
        crate::phone_screen::open(&self.shared, ask).await
    }

    /// Ends the question or view `ask` on the phone that's shown, or whichever
    /// there is with `None` (it's being locked). The other side hears why.
    pub fn phone_screen_end(&self, ask: Option<u64>, why: crate::PhoneScreenEnd) {
        self.shared.end_phone_screen(ask, why);
    }

    /// Tests only (`test-support`): the other device counts as reached through
    /// the internet from now on, as after a move to mobile data.
    #[cfg(feature = "test-support")]
    pub fn phone_screen_goes_far(&self, far: bool) {
        lock(&self.shared.phone_screens).far = far;
    }

    /// Tests only (`test-support`): the question or view counts as begun on
    /// another connection than today's, as after one took the other's place.
    #[cfg(feature = "test-support")]
    pub fn phone_screen_on_another_connection(&self) {
        lock(&self.shared.phone_screens).on_another_connection();
    }

    /// Tests only (`test-support`): opens a screen or sound stream to `peer`
    /// that nothing here checks, as a changed app could.
    #[cfg(feature = "test-support")]
    pub async fn unasked_mirror_stream(&self, peer: DeviceId, audio: bool) -> Result<crate::MirrorStream> {
        let session = self.connected(&peer)?;
        crate::mirror::open_unchecked(&session, audio).await
    }

    /// Tests only (`test-support`): asks `peer` with `options` as they are, its number too, as a
    /// changed app or one whose messages changed places could.
    #[cfg(feature = "test-support")]
    pub async fn mirror_start_as(&self, peer: DeviceId, options: crate::MirrorStart) -> Result<()> {
        let session = self.connected(&peer)?;
        let env = Envelope::new(types::MIRROR_START, &options)?;
        session.request(env, crate::session::REQUEST_TIMEOUT).await?.expect(types::OK)?;
        Ok(())
    }

    /// Tests only (`test-support`): stops what `peer` was asked for with any number.
    #[cfg(feature = "test-support")]
    pub async fn mirror_stop_as(&self, peer: DeviceId, mirroring: u32, run: u64) -> Result<()> {
        let session = self.connected(&peer)?;
        let stop = nectarlink_protocol::messages::MirrorStop {
            session: mirroring,
            reason: None,
            run: Some(run),
            shared: false,
        };
        crate::mirror::send_stop(&session, stop).await
    }

    // ---- Webcam (docs/protocol/webcam.md) ----

    /// Webcam codecs accepted by the connected receiver, in preference order.
    /// Older receivers advertise no HEVC capability and always use H.264.
    pub fn webcam_codecs(&self, peer: DeviceId) -> Result<Vec<String>> {
        let _ = self.connected(&peer)?;
        let record = self.shared.store.get_peer(&peer)?.ok_or(Error::NotPaired)?;
        let mut codecs = Vec::new();
        if record.caps.contains(crate::WEBCAM_HEVC) {
            codecs.push(crate::WEBCAM_H265.into());
        }
        codecs.push(crate::WEBCAM_H264.into());
        Ok(codecs)
    }

    /// Screen codecs accepted by the connected receiver, in preference order.
    /// Older receivers do not advertise HEVC and continue to use H.264.
    pub fn mirror_codecs(&self, peer: DeviceId) -> Result<Vec<String>> {
        let _ = self.connected(&peer)?;
        let record = self.shared.store.get_peer(&peer)?.ok_or(Error::NotPaired)?;
        let mut codecs = Vec::new();
        if record.caps.contains(crate::MIRROR_HEVC) {
            codecs.push(crate::MIRROR_H265.into());
        }
        codecs.push(crate::MIRROR_H264.into());
        Ok(codecs)
    }

    /// Asks a paired phone to start streaming its camera as a webcam.
    /// Video then arrives through [`Platform::webcam_sink`](crate::Platform::webcam_sink).
    pub async fn webcam_start(&self, peer: DeviceId, options: crate::WebcamStart) -> Result<()> {
        let session = self.connected(&peer)?;
        crate::webcam::start(&self.shared, &session, options).await
    }

    /// Stops a webcam stream with `peer` (either direction) and tells `peer`.
    pub async fn webcam_stop(&self, peer: DeviceId) {
        self.shared.stop_webcam(&peer);
        if let Ok(session) = self.connected(&peer) {
            let _ = crate::webcam::stop(&session).await;
        }
    }

    /// Asks a phone for a fresh keyframe on the webcam stream.
    pub async fn webcam_keyframe(&self, peer: DeviceId) {
        if let Ok(session) = self.connected(&peer) {
            crate::webcam::request_keyframe(&session).await;
        }
    }

    /// Asks a phone to change how its camera focuses, exposes and balances
    /// white (`webcam.control`); the answer has what the camera can do now and
    /// where its controls are.
    pub async fn webcam_control(
        &self,
        peer: DeviceId,
        control: crate::WebcamControl,
    ) -> Result<crate::WebcamControls> {
        let session = self.connected(&peer)?;
        crate::webcam::control(&self.shared, &session, control).await
    }

    /// Tells a PC what this phone's camera can do and where its controls are
    /// (`webcam.controls`), when the stream starts, the camera changes or the
    /// phone's user changes a control.
    pub async fn webcam_controls_changed(
        &self,
        peer: DeviceId,
        controls: crate::WebcamControls,
    ) -> Result<()> {
        if !self.shared.we_offer(nectarlink_protocol::messages::webcam::CONTROLS) {
            return Err(Error::Unsupported);
        }
        let session = self.connected(&peer)?;
        crate::webcam::report_controls(&session, &controls).await
    }

    /// Opens this phone's camera stream to a paired PC.
    pub async fn webcam_open(&self, peer: DeviceId) -> Result<crate::MirrorStream> {
        let session = self.connected(&peer)?;
        crate::webcam::open(&self.shared, &session).await
    }

    // ---- Phone as microphone (docs/protocol/mic.md) ----

    /// Asks `pc`, which this phone is plugged into over USB, to start this
    /// phone's Elevated helper from `apk` with `token` after running `grants`
    /// (`docs/protocol/elevated-usb.md`). Returns the helper's loopback port.
    pub async fn elevated_usb_start(
        &self,
        pc: DeviceId,
        apk: String,
        token: String,
        grants: Vec<String>,
    ) -> Result<u16> {
        let session = self.connected(&pc)?;
        crate::elevated_usb::start(
            &session,
            nectarlink_protocol::messages::ElevatedUsbStart { apk, token, grants },
        )
        .await
    }

    /// Phone: whether `pc` has debugging access to this phone over adb right now, by asking
    /// it to hand a one-time code back through this phone's shell
    /// (`docs/protocol/elevated-usb.md` §4). `false` for a PC that can't show it.
    /// `wireless_port`: where this phone's own Wireless debugging listens, for a PC whose adb
    /// has reached this phone before and lost it.
    pub async fn has_adb_access(&self, pc: DeviceId, wireless_port: Option<u16>) -> Result<bool> {
        let session = self.connected(&pc)?;
        crate::adb_proof::ask(&self.shared, &session, wireless_port).await
    }

    /// Asks a paired phone to stream its microphone; the phone asks its
    /// user. Sound then arrives through [`Platform::mic_sink`](crate::Platform::mic_sink).
    pub async fn mic_start(&self, peer: DeviceId) -> Result<()> {
        let session = self.connected(&peer)?;
        crate::mic::start(&self.shared, &session).await
    }

    /// Stops a microphone stream with `peer` (either direction) and tells `peer`.
    pub async fn mic_stop(&self, peer: DeviceId) {
        self.shared.stop_mic(&peer);
        if let Ok(session) = self.connected(&peer) {
            let _ = crate::mic::stop(&session).await;
        }
    }

    /// Opens this phone's microphone stream to a paired PC.
    pub async fn mic_open(&self, peer: DeviceId) -> Result<crate::MirrorStream> {
        let session = self.connected(&peer)?;
        crate::mic::open(&self.shared, &session).await
    }

    // ---- A call's sound on a PC (docs/protocol/calls.md §2.6) ----

    /// Asks `phone` to carry call `call_id`'s sound to this PC. The other
    /// party then arrives through [`Platform::call_audio_sink`](crate::Platform::call_audio_sink);
    /// send this PC's microphone with [`Node::call_audio_open`].
    pub async fn call_audio_start(&self, phone: DeviceId, call_id: String) -> Result<()> {
        let session = self.connected(&phone)?;
        crate::call_audio::start(&self.shared, &session, call_id).await
    }

    /// Asks `phone` to carry an app's voice chat to this PC, as
    /// [`Node::call_audio_start`]: the app `package` from
    /// [`Node::call_audio_apps`], or the app call `call_id`.
    pub async fn call_audio_app_start(
        &self,
        phone: DeviceId,
        package: Option<String>,
        call_id: Option<String>,
    ) -> Result<()> {
        let session = self.connected(&phone)?;
        let app = nectarlink_protocol::messages::CallAudioAppStart { package, call: call_id };
        crate::call_audio::start_app(&self.shared, &session, app).await
    }

    /// The apps in a voice chat on `phone` right now.
    pub async fn call_audio_apps(&self, phone: DeviceId) -> Result<crate::CallAudioApps> {
        let session = self.connected(&phone)?;
        crate::call_audio::apps(&self.shared, &session).await
    }

    /// Stops a call's sound with `peer` (either side) and tells `peer`.
    pub async fn call_audio_stop(&self, peer: DeviceId) {
        self.shared.stop_call_audio(&peer);
        self.shared.sound_not_carried(&peer);
        if let Ok(session) = self.connected(&peer) {
            let _ = crate::call_audio::stop(&session).await;
        }
    }

    /// On a phone: stops carrying the call's sound to `pc` because the phone's
    /// system stopped letting it reach the sound while the call went on, and
    /// tells `pc` why (`call.audio.stop` with reason `lost`). The call stays on
    /// the phone: a PC that asks for its sound again is refused (#1343).
    /// `detail`, what the phone saw of it (which way failed and how), goes in
    /// this log and to the PC's (#1429).
    pub async fn call_audio_lost(&self, pc: DeviceId, detail: Option<String>) {
        let body = nectarlink_protocol::messages::CallAudioStop::lost_because(detail);
        tracing::warn!(
            peer = %pc.short(),
            detail = body.detail().unwrap_or("none"),
            "the call's sound stopped reaching the PC while the call went on"
        );
        self.shared.call_audio_lost_now();
        self.shared.stop_call_audio(&pc);
        self.shared.sound_not_carried(&pc);
        if let Ok(session) = self.connected(&pc) {
            let _ = crate::call_audio::lost(&session, &body).await;
        }
    }

    /// Opens this device's side of a call's sound with `peer`: the PC's
    /// microphone (`uplink`) or the phone's other party (`downlink`).
    pub async fn call_audio_open(&self, peer: DeviceId, uplink: bool) -> Result<crate::MirrorStream> {
        let session = self.connected(&peer)?;
        crate::call_audio::open(&self.shared, &session, uplink).await
    }

    /// Asks `phone` for a test of a call's sound with no call: it plays what
    /// this PC sends on its speaker and sends it back. Send this PC's
    /// microphone with [`Node::call_audio_test_open`]; the phone's copy comes
    /// back through [`Platform::call_audio_test_sink`](crate::Platform::call_audio_test_sink).
    pub async fn call_audio_test_start(&self, phone: DeviceId) -> Result<()> {
        let session = self.connected(&phone)?;
        crate::call_audio::test_start(&self.shared, &session).await
    }

    /// Ends the test with `peer` and tells it.
    pub async fn call_audio_test_stop(&self, peer: DeviceId) {
        self.shared.stop_call_audio_test(&peer);
        if let Ok(session) = self.connected(&peer) {
            let _ = crate::call_audio::test_stop(&session).await;
        }
    }

    /// Opens this PC's microphone stream of the test `phone` agreed to.
    pub async fn call_audio_test_open(&self, phone: DeviceId) -> Result<crate::MirrorStream> {
        let session = self.connected(&phone)?;
        crate::call_audio::open_test(&self.shared, &session).await
    }

    // ---- Continuity Camera (docs/protocol/v0.md §Continuity Camera) ----

    /// Asks a paired phone to capture a photo or scan a document and stream the result back.
    pub async fn request_camera_capture(
        &self,
        peer: DeviceId,
        request_id: String,
        mode: crate::CameraCaptureMode,
    ) -> Result<()> {
        crate::continuity_camera::request(&self.shared, peer, request_id, mode).await
    }

    /// Cancels an in-flight Continuity Camera request on either side.
    pub async fn cancel_camera_capture(
        &self,
        peer: DeviceId,
        request_id: String,
        reason: Option<String>,
    ) -> Result<()> {
        crate::continuity_camera::cancel(&self.shared, peer, request_id, reason).await
    }

    /// Sends a captured photo or scanned document from this phone to the requesting PC.
    pub async fn send_camera_capture_result(
        &self,
        peer: DeviceId,
        meta: crate::CameraCaptureResultMeta,
        bytes: Vec<u8>,
    ) -> Result<()> {
        let session = self.connected(&peer)?;
        crate::continuity_camera::send_result(&self.shared, &session, meta, bytes).await
    }
}
