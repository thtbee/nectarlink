// SPDX-License-Identifier: MPL-2.0
//! The phone's screen on the PC while a big file goes one way or the other, on
//! the same Wi-Fi in software as `bench_wifi`: 60 frames a second and sound
//! from the phone, touches from the PC, all through the app's own mirroring.
//! What the encoder would make is random bytes of the sizes it makes; the rest
//! of what a person waits for (encoding, decoding, the screens) isn't here.
//!
//! `NECTARLINK_WIFI_AIR`, `NECTARLINK_WIFI_WITH` and `NECTARLINK_WIFI_RUNS` as there;
//! `NECTARLINK_MIRROR_SECS` is how long each part lasts (8).

use std::sync::{Mutex, atomic::AtomicU32};

use nectarlink_core::{
    MirrorAudioConfig, MirrorConfig, MirrorInput, MirrorSend, MirrorSink, MirrorStart, PacketKind,
    TouchAction,
};

use super::*;

/// What came of a stream or of the touches: when it left and when it arrived, in
/// microseconds since `Clock::start`.
#[derive(Default)]
struct Arrivals(Mutex<Vec<(u64, u64)>>);

#[derive(Clone, Copy)]
struct Clock(Instant);

impl Clock {
    fn now(self) -> u64 {
        self.0.elapsed().as_micros() as u64
    }
}

impl Arrivals {
    fn add(&self, sent: u64, now: u64) {
        self.0.lock().unwrap().push((sent, now));
    }

    /// Those that left in this time.
    fn between(&self, from: u64, to: u64) -> Vec<(u64, u64)> {
        self.0.lock().unwrap().iter().copied().filter(|(sent, _)| (from..to).contains(sent)).collect()
    }
}

struct Screen {
    clock: Clock,
    frames: Arrivals,
    sound: Arrivals,
}

impl MirrorSink for Screen {
    fn config(&self, _: MirrorConfig) {}
    fn packet(&self, _keyframe: bool, time_us: u64, _data: Vec<u8>) {
        self.frames.add(time_us, self.clock.now());
    }
    fn ended(&self) {}
    fn audio(&self, time_us: u64, _data: Vec<u8>) {
        self.sound.add(time_us, self.clock.now());
    }
}

struct Pc(Arc<Screen>);

impl Platform for Pc {
    fn set_clipboard(&self, _text: &str) -> Result<(), String> {
        Ok(())
    }
    fn mirror_sink(&self, _: &nectarlink_core::DeviceId, _: u32) -> Option<Arc<dyn MirrorSink>> {
        Some(self.0.clone())
    }
}

struct Phone {
    clock: Clock,
    /// When touch `n` was sent; its place on the screen says which it is.
    sent: Mutex<Vec<u64>>,
    touches: Arrivals,
}

/// Touches are told apart by their place: this many a row.
const ACROSS: usize = 1000;

impl Platform for Phone {
    fn set_clipboard(&self, _text: &str) -> Result<(), String> {
        Ok(())
    }
    fn mirror_requested(&self, _: &nectarlink_core::DeviceId, _: &MirrorStart) -> Result<(), String> {
        Ok(())
    }
    fn mirror_input(&self, _: &nectarlink_core::DeviceId, _: u32, input: MirrorInput) {
        let now = self.clock.now();
        if let MirrorInput::Touch { x, y, .. } = input {
            let n = (y * ACROSS as f32).round() as usize * ACROSS + (x * ACROSS as f32).round() as usize;
            let sent = self.sent.lock().unwrap()[n];
            self.touches.add(sent, now);
        }
    }
}

/// Every `each`, calls `f` with the time it was due.
fn every(clock: Clock, each: Duration, stop: &AtomicBool, mut f: impl FnMut(u64)) {
    let mut due = Instant::now();
    while !stop.load(Ordering::Relaxed) {
        std::thread::sleep(due.saturating_duration_since(Instant::now()));
        f(clock.now());
        due += each;
    }
}

const FRAME: Duration = Duration::from_micros(16_667);

/// As the phone's app does it: 60 frames a second at 8 Mbit/s, dropped while the link
/// is behind, then a keyframe.
fn film(clock: Clock, video: &nectarlink_core::MirrorStream, stop: &AtomicBool, dropped: &AtomicU32) {
    let config = MirrorConfig { codec: "h264".into(), width: 1080, height: 1920, session: 0, display: None };
    video.send(PacketKind::Config, 0, config.to_cbor());
    let (mut n, mut key) = (0usize, true);
    every(clock, FRAME, stop, |now| {
        n += 1;
        // Scrolling, then little happening, then a lot.
        let size = if key { 120_000 } else { [9_000, 14_000, 26_000, 12_000, 22_000][n % 5] };
        let kind = if key { PacketKind::Keyframe } else { PacketKind::Frame };
        key = video.send(kind, now, vec![0xa5; size]) == MirrorSend::NeedKeyframe;
        dropped.fetch_add(u32::from(key), Ordering::Relaxed);
    });
}

#[derive(Default)]
struct Seen {
    gaps: Vec<f64>,
    late: Vec<f64>,
    touch: Vec<f64>,
    sound: Vec<f64>,
    /// Frames the phone made, and those that didn't get through.
    made: u32,
    dropped: u32,
    /// Screen refreshes at 60 Hz, and those with no new frame to show.
    refreshes: u32,
    empty: u32,
    /// The file's speed.
    file: Vec<f64>,
}

impl Seen {
    fn add(&mut self, from: u64, to: u64, screen: &Screen, phone: &Phone, dropped: u32) {
        let took = |v: &[(u64, u64)]| v.iter().map(|(s, a)| (a - s) as f64 / 1e3).collect::<Vec<_>>();
        let frames = screen.frames.between(from, to);
        self.gaps.extend(frames.windows(2).map(|w| (w[1].1 - w[0].1) as f64 / 1e3));
        self.late.extend(took(&frames));
        self.touch.extend(took(&phone.touches.between(from, to)));
        self.sound.extend(took(&screen.sound.between(from, to)));
        self.dropped += dropped;
        self.made += frames.len() as u32 + dropped;
        let mut arrived = frames.iter().map(|f| f.1).peekable();
        let mut at = frames.first().map_or(to, |f| f.1) + FRAME.as_micros() as u64 / 2;
        while at < to {
            let mut new = false;
            while arrived.next_if(|a| *a <= at).is_some() {
                new = true;
            }
            self.refreshes += 1;
            self.empty += u32::from(!new);
            at += FRAME.as_micros() as u64;
        }
    }

    fn line(&mut self) -> String {
        let q = |v: &mut Vec<f64>, at_: &[f64]| {
            at_.iter().map(|q| format!("{:.0}", at(v, *q))).collect::<Vec<_>>().join("/")
        };
        let all = [0.5, 0.95, 0.99, 1.0];
        format!(
            "{} | {} | {:.2} | {:.1} | {} | {} | {:.1}",
            q(&mut self.gaps, &all),
            q(&mut self.late, &all),
            f64::from(self.dropped) * 100.0 / f64::from(self.made.max(1)),
            f64::from(self.empty) * 100.0 / f64::from(self.refreshes.max(1)),
            q(&mut self.touch, &all),
            q(&mut self.sound, &all),
            self.file.iter().sum::<f64>() / self.file.len().max(1) as f64,
        )
    }
}

/// Sends `file` for `secs`, then calls it off; how fast it went in MB/s.
fn send_for(sides: &Sides, two: &Two, up: bool, file: &std::path::Path, secs: Duration) -> f64 {
    let (from, to) = if up { (&two.phone, &two.pc) } else { (&two.pc, &two.phone) };
    let (rt, node, peer) = (sides.rt(!up), from.clone(), to.device_id());
    let files = nectarlink_core::outgoing_paths(&[file.to_path_buf()]).unwrap();
    let mut events = to.events();
    let start = Instant::now();
    let id = rt.block_on(rt.spawn(async move { node.send_files(peer, files).await.unwrap() })).unwrap();
    let mut moved = 0;
    let done = |e: &NodeEvent, moved: &mut u64| {
        let NodeEvent::Transfer(t) = e else { return false };
        *moved = (*moved).max(t.done);
        matches!(t.state, TransferState::Done { .. } | TransferState::Cancelled | TransferState::Failed(_))
    };
    let mut ended = false;
    while start.elapsed() < secs && !ended {
        while let Ok(event) = events.try_recv() {
            ended |= done(&event, &mut moved);
        }
        std::thread::sleep(ms(5));
    }
    assert!(!ended, "the file is too small to last");
    let speed = moved as f64 / 1e6 / start.elapsed().as_secs_f64();
    from.cancel_transfer(&id);
    let give_up = Instant::now() + Duration::from_secs(10);
    while !ended && Instant::now() < give_up {
        while let Ok(event) = events.try_recv() {
            ended |= done(&event, &mut moved);
        }
        std::thread::sleep(ms(5));
    }
    speed
}

#[ignore = "benchmark; needs root on Linux or Android, see the top of the file"]
#[test]
fn bench_mirror() {
    log_to_stderr();
    if !air::allowed() {
        println!("[BENCH] mirror: skipped, needs root");
        return;
    }
    let hosts = [air::host(1), air::host(2)];
    let sides = Sides { pc: hosts[0].runtime("pc", 6), phone: hosts[1].runtime("phone", 6) };
    let all = airs();
    let number = |var: &str, or| std::env::var(var).ok().and_then(|r| r.parse().ok()).unwrap_or(or);
    let secs = Duration::from_secs(number("NECTARLINK_MIRROR_SECS", 8));
    let src = TempDir::new().unwrap();
    let file = src.path().join("big.bin");
    write_file(&file, 950 << 20, 1);
    println!(
        "air | with | file | frame gaps ms p50/p95/p99/longest | frame delay ms | dropped % | refreshes without a new frame % | touch delay ms | sound delay ms | file MB/s"
    );
    let relay = Relay::start(&hosts[0], &hosts[1], Air::default());
    for name in list("NECTARLINK_WIFI_AIR", "home,far", ',') {
        let air = *all.iter().find(|a| a.name == name).unwrap_or_else(|| panic!("no air {name}"));
        for with in list("NECTARLINK_WIFI_WITH", "newreno;default", ';') {
            relay.set(Air::default());
            let clock = Clock(Instant::now());
            let screen = Arc::new(Screen { clock, frames: Arrivals::default(), sound: Arrivals::default() });
            let phone = Arc::new(Phone { clock, sent: Mutex::default(), touches: Arrivals::default() });
            let two = sides.start_as(
                Some(settings(&with)),
                [
                    (
                        &[nectarlink_core::MIRROR_VIEW, nectarlink_core::MIRROR_LISTEN],
                        Arc::new(Pc(screen.clone())),
                    ),
                    (
                        &[
                            nectarlink_core::MIRROR_CAPTURE,
                            nectarlink_core::MIRROR_INPUT,
                            nectarlink_core::MIRROR_AUDIO_PLAYBACK,
                        ],
                        phone.clone(),
                    ),
                ],
            );
            sides.pair(&two);
            let (pc_id, phone_id) = (two.pc.device_id(), two.phone.device_id());
            let ask = MirrorStart {
                max_size: 1920,
                fps: 60,
                bitrate: 8_000_000,
                audio: true,
                session: 0,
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
            let node = two.pc.clone();
            sides
                .pc
                .block_on(sides.pc.spawn(async move { node.mirror_start(phone_id, ask).await.unwrap() }))
                .unwrap();
            let node = two.phone.clone();
            let (video, sound) = sides
                .phone
                .block_on(sides.phone.spawn(async move {
                    (node.mirror_open(pc_id).await.unwrap(), node.mirror_open_audio(pc_id).await.unwrap())
                }))
                .unwrap();
            relay.set(air);
            let (stop, dropped) = (AtomicBool::new(false), AtomicU32::new(0));
            let mut seen = [Seen::default(), Seen::default(), Seen::default()];
            std::thread::scope(|s| {
                s.spawn(|| film(clock, &video, &stop, &dropped));
                s.spawn(|| {
                    let pcm = MirrorAudioConfig { codec: "pcm_s16le".into(), rate: 48_000, channels: 2 };
                    sound.send(PacketKind::Config, 0, pcm.to_cbor());
                    every(clock, ms(10), &stop, |now| {
                        sound.send(PacketKind::Frame, now, vec![0; 1920]);
                    });
                });
                // A finger that moves, as a mouse sends it: 125 times a second.
                s.spawn(|| {
                    every(clock, ms(8), &stop, |now| {
                        let n = {
                            let mut sent = phone.sent.lock().unwrap();
                            sent.push(now);
                            sent.len() - 1
                        };
                        let part = |n: usize| n as f32 / ACROSS as f32;
                        let (x, y) = (part(n % ACROSS), part(n / ACROSS));
                        let touch = MirrorInput::Touch { action: TouchAction::Move, x, y, pointer: 0 };
                        let node = two.pc.clone();
                        let _ = sides.pc.block_on(
                            sides.pc.spawn(async move { node.mirror_input(phone_id, 0, touch).await }),
                        );
                    });
                });
                std::thread::sleep(ms(1000));
                for _ in 0..number("NECTARLINK_WIFI_RUNS", 3) {
                    for (i, up) in [None, Some(true), Some(false)].into_iter().enumerate() {
                        let (from, before) = (clock.now(), dropped.load(Ordering::Relaxed));
                        match up {
                            None => std::thread::sleep(secs / 2),
                            Some(up) => seen[i].file.push(send_for(&sides, &two, up, &file, secs)),
                        }
                        // The time the file was moving, its start included.
                        let to = if up.is_some() { from + secs.as_micros() as u64 } else { clock.now() };
                        std::thread::sleep(ms(1500));
                        seen[i].add(from, to, &screen, &phone, dropped.load(Ordering::Relaxed) - before);
                    }
                }
                stop.store(true, Ordering::Relaxed);
            });
            for (seen, file) in seen.iter_mut().zip(["none", "with the video", "against it"]) {
                println!("{name} | {with} | {file} | {}", seen.line());
            }
            relay.set(Air::default());
            for (rt, node) in [(&sides.pc, &two.pc), (&sides.phone, &two.phone)] {
                let node = node.clone();
                rt.block_on(rt.spawn(async move { node.shutdown().await })).unwrap();
            }
        }
    }
}
