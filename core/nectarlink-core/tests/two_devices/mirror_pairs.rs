// SPDX-License-Identifier: MPL-2.0
//! The phone's screen, its sound, its screen as webcam, the PC's screen, its webcam and Play on
//! phone all go as session 0. `tests/mirror-pairs.txt` says for every two of them what a late end
//! of the first does to the second.

use nectarlink_core::{
    MEDIA_STREAM, MEDIA_WATCH, MIRROR_CAMERA, MIRROR_CAPTURE, MIRROR_LISTEN, MIRROR_SCREEN, MIRROR_SOUND,
    MIRROR_VIEW, MirrorAudioConfig, MirrorConfig, MirrorSend, MirrorStart, MirrorStream, PC_CAMERA_TOGGLE,
    PC_MIRROR_TOGGLE, PacketKind,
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

struct Pair {
    pc: TestDevice,
    phone: TestDevice,
}

impl Pair {
    async fn new() -> Pair {
        let mut pc = device_with(
            "Desktop",
            DeviceKind::Desktop,
            &[MIRROR_CAPTURE, MIRROR_CAMERA, MEDIA_STREAM, MIRROR_VIEW, MIRROR_LISTEN],
        )
        .await;
        let mut phone = device_with(
            "Pixel",
            DeviceKind::Phone,
            &[MIRROR_CAPTURE, MIRROR_SOUND, MEDIA_WATCH, MIRROR_VIEW],
        )
        .await;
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
    async fn begin(&self, kind: Kind) -> Arc<MirrorStream> {
        self.ask(kind).await.unwrap_or_else(|e| panic!("{} doesn't start: {e:?}", kind.name()));
        let (sharer, viewer) = (self.sharer(kind), self.viewer(kind));
        let to = viewer.node.device_id();
        let sound = kind == Kind::Sound;
        let stream = if sound { sharer.node.mirror_open_audio(to) } else { sharer.node.mirror_open(to) };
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
        stream
    }

    /// Ends the first one, `kind`, from its viewer's side or its sharer's.
    async fn end_late(&self, kind: Kind, by_viewer: bool) {
        let (viewer, sharer) = (self.viewer(kind), self.sharer(kind));
        let (from, to) = if by_viewer { (viewer, sharer) } else { (sharer, viewer) };
        with_timeout("stop", from.node.mirror_stop(to.node.device_id(), MIRROR_SCREEN)).await;
    }

    /// Everything ends, and what was heard of it is forgotten.
    async fn clean_up(&self, streams: &[Arc<MirrorStream>]) {
        let (pc, phone) = (self.pc.node.device_id(), self.phone.node.device_id());
        with_timeout("stop", self.pc.node.mirror_stop(phone, MIRROR_SCREEN)).await;
        with_timeout("stop", self.phone.node.mirror_stop(pc, MIRROR_SCREEN)).await;
        for stream in streams {
            stream.close();
        }
        for device in [&self.pc, &self.phone] {
            device.platform.mirror_asks.lock().unwrap().clear();
        }
    }

    /// What a late end of `first` does to `second`: "ends" or "goes on".
    async fn late_end(&self, first: Kind, second: Kind, by_viewer: bool) -> &'static str {
        let one = self.begin(first).await;
        let two = self.begin(second).await;
        self.end_late(first, by_viewer).await;
        eventually("the first one is over", || one.is_closed()).await;
        let app = &self.sharer(second).platform;
        let ended =
            || two.is_closed() || app.mirror_asks.lock().unwrap().iter().any(|asked| asked == "stop 0");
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
        self.end_late(first, true).await;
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
    let pair = Pair::new().await;
    check(&pair, "none").await;
}
