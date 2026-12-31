// SPDX-License-Identifier: MPL-2.0
//! The phone's screen, its sound, its screen as webcam, the PC's screen, its webcam and Play on
//! phone all go as session 0. `tests/mirror-pairs.txt` says for every two of them what a late end
//! of the first does to the second.

use nectarlink_core::{
    MEDIA_STREAM, MEDIA_WATCH, MIRROR_CAMERA, MIRROR_CAPTURE, MIRROR_LISTEN, MIRROR_NOTICE_DECLINED,
    MIRROR_RUN, MIRROR_SCREEN, MIRROR_SOUND, MIRROR_VIEW, MIRROR_VIRTUAL_DISPLAY, MirrorAudioConfig,
    MirrorConfig, MirrorSend, MirrorStart, MirrorStream, PC_CAMERA_TOGGLE, PC_MIRROR_TOGGLE, PacketKind,
};

use super::*;

const TABLE: &str = include_str!("../mirror-pairs.txt");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Screen,
    Sound,
    /// The phone's screen as this PC's webcam: a screen like any other to the phone.
    WebcamSource,
    PcScreen,
    PcWebcam,
    Play,
}

impl Kind {
    const ALL: [Kind; 6] =
        [Kind::Screen, Kind::Sound, Kind::WebcamSource, Kind::PcScreen, Kind::PcWebcam, Kind::Play];

    fn name(self) -> &'static str {
        match self {
            Kind::Screen => "screen",
            Kind::Sound => "sound",
            Kind::WebcamSource => "webcam-source",
            Kind::PcScreen => "pc-screen",
            Kind::PcWebcam => "pc-webcam",
            Kind::Play => "play",
        }
    }

    /// Whether the PC sees it; the phone does otherwise.
    fn on_pc(self) -> bool {
        matches!(self, Kind::Screen | Kind::Sound | Kind::WebcamSource)
    }

    fn options(self) -> MirrorStart {
        let screen = MirrorStart {
            max_size: 1280,
            fps: 30,
            bitrate: 4_000_000,
            audio: false,
            session: MIRROR_SCREEN,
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
        };
        match self {
            Kind::Screen | Kind::PcScreen => screen,
            Kind::Sound => MirrorStart { audio: true, sound_only: true, ..screen },
            Kind::WebcamSource => MirrorStart { stay_awake: true, ..screen },
            Kind::PcWebcam => MirrorStart { camera: true, ..screen },
            Kind::Play => MirrorStart { audio: true, watch: Some("Chrome".into()), ..screen },
        }
    }
}

/// What's on: its stream, and its number where both devices use them.
struct On {
    stream: Arc<MirrorStream>,
    run: Option<u64>,
}

struct Pair {
    pc: TestDevice,
    phone: TestDevice,
}

impl Pair {
    /// Two devices of which the PC (`pc_numbers`) and the phone number their mirrorings.
    async fn new(pc_numbers: bool, phone_numbers: bool) -> Pair {
        let mut pc_offers = vec![MIRROR_CAPTURE, MIRROR_CAMERA, MEDIA_STREAM, MIRROR_VIEW, MIRROR_LISTEN];
        pc_offers.extend(pc_numbers.then_some(MIRROR_RUN));
        let mut phone_offers =
            vec![MIRROR_CAPTURE, MIRROR_SOUND, MEDIA_WATCH, MIRROR_VIEW, MIRROR_VIRTUAL_DISPLAY];
        phone_offers.extend(phone_numbers.then_some(MIRROR_RUN));
        let mut pc = device_with("Desktop", DeviceKind::Desktop, &pc_offers).await;
        let mut phone = device_with("Pixel", DeviceKind::Phone, &phone_offers).await;
        pair_qr(&mut pc, &mut phone).await;
        for device in [&pc, &phone] {
            // The app hears of a stop before the other device has its answer.
            device.platform.ordered_pc_mirror_control.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        Pair { pc, phone }
    }

    fn viewer(&self, kind: Kind) -> &TestDevice {
        if kind.on_pc() { &self.pc } else { &self.phone }
    }

    fn sharer(&self, kind: Kind) -> &TestDevice {
        if kind.on_pc() { &self.phone } else { &self.pc }
    }

    async fn ask(&self, kind: Kind) -> Result<(), Error> {
        let (viewer, sharer) = (self.viewer(kind), self.sharer(kind));
        if kind == Kind::Play {
            let phone = self.phone.node.device_id();
            with_timeout("offer", self.pc.node.offer_watch(phone, "Chrome".into(), None)).await.unwrap();
        }
        with_timeout("start", viewer.node.mirror_start(sharer.node.device_id(), kind.options())).await
    }

    /// Asks for `kind`, and the other side sends its first picture or sound.
    async fn begin(&self, kind: Kind) -> On {
        self.ask(kind).await.unwrap_or_else(|e| panic!("{} doesn't start: {e:?}", kind.name()));
        let (sharer, viewer) = (self.sharer(kind), self.viewer(kind));
        let to = viewer.node.device_id();
        let run = viewer.node.mirror_run(sharer.node.device_id(), MIRROR_SCREEN);
        let sound = kind == Kind::Sound;
        let stream = sharer.node.mirror_open_run(to, MIRROR_SCREEN, sound, run);
        let stream = Arc::new(with_timeout("open", stream).await.unwrap());
        viewer.platform.screen.got.lock().unwrap().clear();
        let sender = stream.clone();
        let format = if sound {
            MirrorAudioConfig { codec: "pcm_s16le".into(), rate: 48_000, channels: 2 }.to_cbor()
        } else {
            let (codec, session) = ("h264".into(), MIRROR_SCREEN);
            MirrorConfig { codec, width: 1280, height: 720, session, display: None }.to_cbor()
        };
        let queued = tokio::task::spawn_blocking(move || sender.send(PacketKind::Config, 0, format));
        assert_eq!(queued.await.unwrap(), MirrorSend::Queued);
        let first = if sound { "sound 48000 Hz x2" } else { "config 1280x720" };
        eventually("it shows", || viewer.platform.screen.got.lock().unwrap().iter().any(|g| g == first))
            .await;
        On { stream, run }
    }

    /// Ends the first one, `kind` with number `run`, from its viewer's side or its sharer's.
    async fn end_late(&self, kind: Kind, run: Option<u64>, by_viewer: bool) {
        let (viewer, sharer) = (self.viewer(kind), self.sharer(kind));
        let (viewer_id, sharer_id) = (viewer.node.device_id(), sharer.node.device_id());
        if by_viewer {
            with_timeout("stop", viewer.node.mirror_stop_run(sharer_id, MIRROR_SCREEN, run)).await;
        } else {
            with_timeout("stop", sharer.node.mirror_end_run(viewer_id, MIRROR_SCREEN, run, None)).await;
        }
    }

    /// Everything ends, and what was heard of it is forgotten.
    async fn clean_up(&self, on: &[On]) {
        let (pc, phone) = (self.pc.node.device_id(), self.phone.node.device_id());
        with_timeout("stop", self.pc.node.mirror_stop(phone, MIRROR_SCREEN)).await;
        with_timeout("stop", self.phone.node.mirror_stop(pc, MIRROR_SCREEN)).await;
        for on in on {
            on.stream.close();
        }
        for device in [&self.pc, &self.phone] {
            device.platform.mirror_asks.lock().unwrap().clear();
        }
    }

    /// What a late end of `first` does to `second`: "ends" or "goes on".
    async fn late_end(&self, first: Kind, second: Kind, by_viewer: bool) -> &'static str {
        let one = self.begin(first).await;
        let two = self.begin(second).await;
        self.end_late(first, one.run, by_viewer).await;
        eventually("the first one is over", || one.stream.is_closed()).await;
        let app = &self.sharer(second).platform;
        let ended = || {
            two.stream.is_closed() || app.mirror_asks.lock().unwrap().iter().any(|asked| asked == "stop 0")
        };
        // Long enough for a stream that was told to end to say so.
        let until = tokio::time::Instant::now() + Duration::from_millis(400);
        while !ended() && tokio::time::Instant::now() < until {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let answer = if ended() { "ends" } else { "goes on" };
        self.clean_up(&[one, two]).await;
        answer
    }

    /// What's still allowed once after `first`, `second` and the late end of `first`.
    async fn left_of_once(&self, first: Kind, second: Kind) -> (bool, bool) {
        let phone = self.phone.node.device_id();
        self.pc.node.set_pc_mirror_session_allowed(phone, true);
        self.pc.node.set_pc_camera_session_allowed(phone, true);
        let streams = [self.begin(first).await, self.begin(second).await];
        self.end_late(first, streams[0].run, true).await;
        // What shows goes first: asking for the other one ends the yes to it.
        let mut left = (false, false);
        let mut asks = [Kind::PcScreen, Kind::PcWebcam];
        if second == Kind::PcWebcam {
            asks.reverse();
        }
        for kind in asks {
            let allowed = match self.ask(kind).await {
                Ok(()) => true,
                Err(Error::Denied) => false,
                Err(e) => panic!("{} answers {e:?}", kind.name()),
            };
            if kind == Kind::PcScreen { left.0 = allowed } else { left.1 = allowed }
        }
        self.pc.node.set_pc_mirror_session_allowed(phone, false);
        self.pc.node.set_pc_camera_session_allowed(phone, false);
        self.clean_up(&streams).await;
        left
    }
}

/// Every line of the table for `runs` holds for `pair`, and none is missing.
async fn check(pair: &Pair, runs: &str) {
    let phone = pair.phone.node.device_id();
    let toggles = |on| {
        for toggle in [PC_MIRROR_TOGGLE, PC_CAMERA_TOGGLE] {
            pair.pc.node.set_device_toggle(phone, toggle, on).unwrap();
        }
    };
    let mut want = TABLE.lines().filter(|line| line.split(' ').next() == Some(runs));
    let mut wrong = Vec::new();
    let mut compare = |is: String| {
        let said = want.next().unwrap_or("nothing");
        if said != is {
            wrong.push(format!("- {said}\n+ {is}"));
        }
    };
    toggles(true);
    for first in Kind::ALL {
        for second in Kind::ALL {
            let viewer = pair.late_end(first, second, true).await;
            let sharer = pair.late_end(first, second, false).await;
            compare(format!("{runs} {} > {}: viewer {viewer}, sharer {sharer}", first.name(), second.name()));
        }
    }
    toggles(false);
    // Turning the switches off stops what's on, a moment later.
    tokio::time::sleep(Duration::from_millis(300)).await;
    pair.clean_up(&[]).await;
    let said = |yes| if yes { "yes" } else { "no" };
    for first in [Kind::PcScreen, Kind::PcWebcam] {
        for second in [Kind::PcScreen, Kind::PcWebcam, Kind::Play] {
            let (screen, webcam) = pair.left_of_once(first, second).await;
            compare(format!(
                "{runs} {} > {}: once screen {}, webcam {}",
                first.name(),
                second.name(),
                said(screen),
                said(webcam)
            ));
        }
    }
    let missing: Vec<&str> = want.collect();
    assert!(missing.is_empty(), "no pair for {missing:?}");
    assert!(wrong.is_empty(), "not as in tests/mirror-pairs.txt:\n{}", wrong.join("\n"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_late_end_of_an_unnumbered_mirroring_ends_the_one_after_it() {
    check(&Pair::new(false, false).await, "none").await;
}

/// The older rules hold as soon as one of the two doesn't know numbers.
#[tokio::test(flavor = "multi_thread")]
async fn with_numbers_on_one_side_its_the_same() {
    check(&Pair::new(true, false).await, "pc").await;
    check(&Pair::new(false, true).await, "phone").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_late_end_of_a_numbered_mirroring_ends_only_that_one() {
    check(&Pair::new(true, true).await, "both").await;
}

/// What a person ends goes without a number, and ends everything between the two devices.
#[tokio::test(flavor = "multi_thread")]
async fn a_stop_by_the_user_always_stops() {
    let pair = Pair::new(true, true).await;
    let phone = pair.phone.node.device_id();
    for toggle in [PC_MIRROR_TOGGLE, PC_CAMERA_TOGGLE] {
        pair.pc.node.set_device_toggle(phone, toggle, true).unwrap();
    }
    for first in Kind::ALL {
        for second in Kind::ALL {
            for on_pc in [true, false] {
                let names = format!("{} > {}, on the PC: {on_pc}", first.name(), second.name());
                let one = pair.begin(first).await;
                let two = pair.begin(second).await;
                let (from, to) = if on_pc { (&pair.pc, &pair.phone) } else { (&pair.phone, &pair.pc) };
                with_timeout("stop", from.node.mirror_stop(to.node.device_id(), MIRROR_SCREEN)).await;
                eventually(&names, || one.stream.is_closed() && two.stream.is_closed()).await;
                // Nor does the app get it going again, though the switches are on.
                for (kind, on) in [(first, &one), (second, &two)] {
                    let viewer = pair.viewer(kind).node.device_id();
                    let again =
                        pair.sharer(kind).node.mirror_open_run(viewer, MIRROR_SCREEN, false, on.run).await;
                    assert!(matches!(again, Err(Error::Denied)), "{names}: {again:?}");
                }
                pair.clean_up(&[one, two]).await;
            }
        }
    }
}

/// A stream or a word about an earlier one changes nothing for the one that's waited for.
#[tokio::test(flavor = "multi_thread")]
async fn what_comes_late_from_an_earlier_mirroring_is_left_out() {
    let mut pair = Pair::new(true, true).await;
    let (pc, phone) = (pair.pc.node.device_id(), pair.phone.node.device_id());
    pair.ask(Kind::Screen).await.unwrap();
    let old = pair.pc.node.mirror_run(phone, MIRROR_SCREEN);
    pair.ask(Kind::Screen).await.unwrap();
    let new = pair.pc.node.mirror_run(phone, MIRROR_SCREEN);
    assert!(old.is_some() && old < new);

    let late = pair.phone.node.mirror_open_run(pc, MIRROR_SCREEN, false, old).await.unwrap();
    let late = Arc::new(late);
    let sender = late.clone();
    let format = MirrorConfig { codec: "h264".into(), width: 640, height: 480, session: 0, display: None };
    tokio::task::spawn_blocking(move || sender.send(PacketKind::Config, 0, format.to_cbor())).await.unwrap();
    eventually("the late stream is refused", || late.is_closed()).await;
    assert!(pair.pc.platform.screen.got.lock().unwrap().is_empty());

    for run in [old, new] {
        let said = pair.phone.node.mirror_notice_run(pc, MIRROR_SCREEN, MIRROR_NOTICE_DECLINED, run);
        with_timeout("notice", said).await.unwrap();
    }
    // One word came through, and it was the newest one's: the next event about it is the end.
    with_timeout("end", pair.phone.node.mirror_end_run(pc, MIRROR_SCREEN, new, None)).await;
    let mut declined = 0;
    wait_for(&mut pair.pc, "the end", |e| match e {
        NodeEvent::MirrorNotice { code, .. } if code == MIRROR_NOTICE_DECLINED => {
            declined += 1;
            None
        }
        NodeEvent::Mirroring { on: false, .. } => Some(()),
        _ => None,
    })
    .await;
    assert_eq!(declined, 1);
}

/// The app hears of a stop also when something newer goes on: its question about the stopped one
/// may still be up beside that.
#[tokio::test(flavor = "multi_thread")]
async fn a_late_stop_reaches_the_app_and_ends_nothing_newer() {
    let pair = Pair::new(true, true).await;
    let phone = pair.phone.node.device_id();
    pair.ask(Kind::Screen).await.unwrap();
    let screen = pair.pc.node.mirror_run(phone, MIRROR_SCREEN).unwrap();
    let sound = pair.begin(Kind::Sound).await;
    with_timeout("stop", pair.pc.node.mirror_stop_run(phone, MIRROR_SCREEN, Some(screen))).await;
    let told = format!("stop 0 up to {screen}");
    let heard = |what: &str| pair.phone.platform.mirror_asks.lock().unwrap().iter().any(|a| a == what);
    eventually("the app hears it", || heard(&told)).await;
    assert!(!heard("stop 0") && !sound.stream.is_closed(), "the sound goes on");
}

/// Leaving a view that the other device has ended already leaves alone what began since.
#[tokio::test(flavor = "multi_thread")]
async fn with_nothing_of_its_own_on_a_device_stops_nothing() {
    let pair = Pair::new(true, true).await;
    let (pc, phone) = (pair.pc.node.device_id(), pair.phone.node.device_id());
    pair.pc.node.set_device_toggle(phone, PC_MIRROR_TOGGLE, true).unwrap();

    let view = pair.begin(Kind::PcScreen).await;
    with_timeout("Stop sharing", pair.pc.node.mirror_stop(phone, MIRROR_SCREEN)).await;
    eventually("the view is over", || view.stream.is_closed()).await;
    let shown = pair.begin(Kind::Screen).await;
    with_timeout("the phone leaves its view", pair.phone.node.mirror_stop_asked(pc, MIRROR_SCREEN)).await;
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert!(!shown.stream.is_closed());
    pair.clean_up(&[view, shown]).await;

    // The other way round: a no for which nobody waits any more.
    let shown = pair.begin(Kind::Screen).await;
    pair.end_late(Kind::Screen, shown.run, true).await;
    let view = pair.begin(Kind::PcScreen).await;
    with_timeout("a late no", pair.phone.node.mirror_end_given(pc, MIRROR_SCREEN)).await;
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert!(!view.stream.is_closed());
}

/// An app window that starts over waits for the phone to have closed the old one, and what the
/// phone does meanwhile holds nothing else up.
#[tokio::test(flavor = "multi_thread")]
async fn a_numbered_stop_is_answered_once_the_window_is_closed() {
    let pair = Pair::new(true, true).await;
    let phone = pair.phone.node.device_id();
    let app = MirrorStart { session: 4, app: Some("com.example.chat".into()), ..Kind::Screen.options() };
    with_timeout("open", pair.pc.node.mirror_start(phone, app.clone())).await.unwrap();
    let run = pair.pc.node.mirror_run(phone, 4);
    let (entered, closing) = tokio::sync::oneshot::channel();
    let (resume, resumed) = std::sync::mpsc::channel();
    *pair.phone.platform.mirror_stop_pause.lock().unwrap() = Some((entered, resumed));
    let mut stop = std::pin::pin!(pair.pc.node.mirror_stop_run(phone, 4, run));
    tokio::select! {
        () = &mut stop => panic!("answered before the phone closed the window"),
        closing = with_timeout("the phone closes it", closing) => closing.unwrap(),
    }
    with_timeout("other requests go on", pair.pc.node.mirror_start(phone, Kind::Screen.options()))
        .await
        .unwrap();
    resume.send(()).unwrap();
    with_timeout("answered", stop).await;
    with_timeout("open again", pair.pc.node.mirror_start(phone, app)).await.unwrap();
    assert!(pair.pc.node.mirror_run(phone, 4) > run);
}
