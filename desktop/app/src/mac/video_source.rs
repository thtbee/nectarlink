// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Videos from the phone on macOS: AVPlayer plays them (`cpp/mac_video_player.mm`),
//! asking here for each part of the file, and its pictures go to the viewer's
//! `VideoView`.

#![allow(unsafe_code)]

use std::{
    ffi::{CStr, c_char, c_void},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread::JoinHandle,
    time::Instant,
};

use crate::{
    bridge::native::ffi,
    video_player::{Control, Facts, Failure, Phase, Report, reader::VideoFile, slow::Slow},
};

/// `NLVideoNews`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
struct News {
    phase: i32,
    turns: i32,
    width: i32,
    height: i32,
    position_us: i64,
    duration_us: i64,
    has_sound: bool,
}

/// `NLVideoCalls`.
#[repr(C)]
struct Calls {
    context: *mut c_void,
    read: unsafe extern "C" fn(*mut c_void, u64, *mut u8, u64) -> i64,
    picture: unsafe extern "C" fn(*mut c_void, *const u8, u32, u32, u64),
    news: unsafe extern "C" fn(*mut c_void, News),
    said: unsafe extern "C" fn(*mut c_void, *const c_char),
    done: unsafe extern "C" fn(*mut c_void),
}

unsafe extern "C" {
    fn nl_mac_video_open(calls: Calls, size: u64, from_us: i64, volume: f32) -> *mut c_void;
    fn nl_mac_video_play(video: *mut c_void, playing: bool);
    fn nl_mac_video_seek(video: *mut c_void, to_us: i64);
    fn nl_mac_video_volume(video: *mut c_void, volume: f32);
    fn nl_mac_video_close(video: *mut c_void);
}

/// Shows a picture: rows of BGRA without gaps, its width and height.
type Show = Box<dyn Fn(&[u8], u32, u32) + Send + Sync>;

/// What the player's calls find.
struct Context {
    file: VideoFile,
    show: Show,
    /// Told with this held, so nothing called with `video_player`'s own lock may take it.
    news: Mutex<Told>,
    /// The user went to another place since the last news.
    jumped: AtomicBool,
}

struct Told {
    report: Box<dyn Fn(Report) + Send>,
    slow: Slow,
    /// The file knows how fast it's read.
    paced: bool,
}

/// SAFETY for all five: `context` is the `Context` `nl_mac_video_open` got,
/// which `done`, the last call, lets go of.
unsafe extern "C" fn read(context: *mut c_void, offset: u64, to: *mut u8, length: u64) -> i64 {
    // SAFETY: see above; the buffer is `length` bytes, already filled.
    let (context, buf) = unsafe {
        let Ok(length) = usize::try_from(length) else { return -1 };
        (&*context.cast::<Context>(), std::slice::from_raw_parts_mut(to, length))
    };
    context.file.read(offset, buf).map_or(-1, |read| read as i64)
}

unsafe extern "C" fn picture(context: *mut c_void, bgra: *const u8, width: u32, height: u32, stride: u64) {
    let (row, rows, stride) = (width as usize * 4, height as usize, stride as usize);
    if row == 0 || rows == 0 || stride < row {
        return;
    }
    // SAFETY: see above; the picture stays locked during the call.
    let (context, bytes) =
        unsafe { (&*context.cast::<Context>(), std::slice::from_raw_parts(bgra, stride * (rows - 1) + row)) };
    if stride == row {
        (context.show)(bytes, width, height);
    } else {
        let packed: Vec<u8> = bytes.chunks(stride).flat_map(|line| &line[..row]).copied().collect();
        (context.show)(&packed, width, height);
    }
}

unsafe extern "C" fn news(context: *mut c_void, news: News) {
    // SAFETY: see above.
    let context = unsafe { &*context.cast::<Context>() };
    let phase = match news.phase {
        0 => Phase::Opening,
        1 => Phase::Waiting,
        2 => Phase::Playing,
        3 => Phase::Paused,
        4 => Phase::Ended,
        _ => Phase::Failed(context.file.failure().unwrap_or(Failure::CantPlay)),
    };
    let mut told = context.news.lock().unwrap_or_else(|e| e.into_inner());
    if !told.paced && news.duration_us > 0 {
        told.paced = true;
        context.file.set_duration(news.duration_us as f64 / 1_000_000.0);
    }
    let size = (u32::try_from(news.width).unwrap_or(0), u32::try_from(news.height).unwrap_or(0));
    let facts = (news.duration_us > 0).then_some(Facts {
        duration_us: news.duration_us,
        turns: news.turns.rem_euclid(4) as u8,
        size: (size.0 > 0 && size.1 > 0).then_some(size),
        // AVPlayer keeps the numbers to itself.
        sound: news.has_sound.then_some((48_000, 2)),
    });
    if context.jumped.swap(false, Ordering::SeqCst) {
        told.slow.jumped();
    }
    let slow = told.slow.tell(phase, Instant::now());
    (told.report)(Report { phase, position_us: news.position_us, facts, slow });
}

unsafe extern "C" fn said(_: *mut c_void, what: *const c_char) {
    // SAFETY: a string that's there for the call.
    let what = unsafe { CStr::from_ptr(what) }.to_string_lossy();
    tracing::info!(%what, "a phone's video can't be played");
}

unsafe extern "C" fn done(context: *mut c_void) {
    // SAFETY: see above: made by `Arc::into_raw`, given back once.
    drop(unsafe { Arc::from_raw(context.cast::<Context>()) });
}

/// The player, once the file's size is known.
struct Handle(*mut c_void);

// SAFETY: every call hands its work to the player's own queue.
unsafe impl Send for Handle {}

struct Steering {
    handle: Option<Handle>,
    context: Arc<Context>,
    /// What was asked for before there was a player.
    playing: bool,
    from_us: i64,
    volume: f32,
    closed: bool,
}

struct MacPlayer {
    steering: Arc<Mutex<Steering>>,
    stream: Option<String>,
    opening: Option<JoinHandle<()>>,
}

/// Plays `file` from `from_us` in the views of `stream`.
pub(crate) fn play(
    file: VideoFile,
    stream: String,
    from_us: i64,
    volume: f32,
    report: Box<dyn Fn(Report) + Send>,
) -> std::io::Result<Box<dyn Control>> {
    let show = {
        let stream = stream.clone();
        Box::new(move |bytes: &[u8], width, height| ffi::video_frame(&stream, width, height, bytes))
    };
    let mut player = start(file, show, from_us, volume, report)?;
    player.stream = Some(stream);
    Ok(Box::new(player))
}

fn start(
    file: VideoFile,
    show: Show,
    from_us: i64,
    volume: f32,
    report: Box<dyn Fn(Report) + Send>,
) -> std::io::Result<MacPlayer> {
    let news = Mutex::new(Told { report, slow: Slow::default(), paced: false });
    let context = Arc::new(Context { file, show, news, jumped: AtomicBool::new(false) });
    let steering = Arc::new(Mutex::new(Steering {
        handle: None,
        context,
        playing: true,
        from_us,
        volume,
        closed: false,
    }));
    let shared = steering.clone();
    let opening = std::thread::Builder::new().name("video-opener".into()).spawn(move || open(&shared))?;
    Ok(MacPlayer { steering, stream: None, opening: Some(opening) })
}

/// Waits for the phone's first answer, then opens the player.
fn open(steering: &Mutex<Steering>) {
    let context = steering.lock().unwrap_or_else(|e| e.into_inner()).context.clone();
    let size = context.file.size();
    let mut steering = steering.lock().unwrap_or_else(|e| e.into_inner());
    if steering.closed {
        return;
    }
    let size = match size {
        Ok(size) => size,
        Err(failure) => {
            let position_us = steering.from_us;
            drop(steering);
            let told = context.news.lock().unwrap_or_else(|e| e.into_inner());
            (told.report)(Report { phase: Phase::Failed(failure), position_us, facts: None, slow: false });
            return;
        }
    };
    let calls = Calls { context: Arc::into_raw(context).cast_mut().cast(), read, picture, news, said, done };
    // SAFETY: the context stays until `done`.
    unsafe {
        let video = nl_mac_video_open(calls, size, steering.from_us, steering.volume);
        if !steering.playing {
            nl_mac_video_play(video, false);
        }
        steering.handle = Some(Handle(video));
    }
}

impl MacPlayer {
    fn steer(&self, steer: impl FnOnce(&mut Steering)) {
        steer(&mut self.steering.lock().unwrap_or_else(|e| e.into_inner()));
    }
}

impl Control for MacPlayer {
    fn set_playing(&self, playing: bool) {
        self.steer(|s| {
            s.playing = playing;
            if let Some(video) = &s.handle {
                // SAFETY: the handle is live until `close`.
                unsafe { nl_mac_video_play(video.0, playing) };
            }
        });
    }

    fn seek(&self, to_us: i64) {
        self.steer(|s| {
            s.context.jumped.store(true, Ordering::SeqCst);
            s.from_us = to_us.max(0);
            if let Some(video) = &s.handle {
                // SAFETY: as above.
                unsafe { nl_mac_video_seek(video.0, s.from_us) };
            }
        });
    }

    fn set_volume(&self, volume: f32) {
        self.steer(|s| {
            s.volume = volume;
            if let Some(video) = &s.handle {
                // SAFETY: as above.
                unsafe { nl_mac_video_volume(video.0, volume) };
            }
        });
    }

    fn close(mut self: Box<Self>) -> Vec<JoinHandle<()>> {
        let video = {
            let mut steering = self.steering.lock().unwrap_or_else(|e| e.into_inner());
            steering.closed = true;
            steering.handle.take()
        };
        if let Some(video) = video {
            // SAFETY: taken, so given back once. No picture comes after this.
            unsafe { nl_mac_video_close(video.0) };
        }
        if let Some(stream) = &self.stream {
            ffi::video_clear(stream);
        }
        self.opening.take().into_iter().collect()
    }
}

#[cfg(test)]
mod tests {
    use std::{path::PathBuf, process::Command, sync::OnceLock, sync::mpsc::channel, time::Duration};

    use super::*;
    use crate::video_player::reader::tests::Phone;

    /// `tests/mac_video_player_test.mm`, built once: the player in a program
    /// with a main loop, which AVPlayer needs and `cargo test` doesn't have.
    fn program() -> &'static PathBuf {
        static BUILT: OnceLock<PathBuf> = OnceLock::new();
        BUILT.get_or_init(|| {
            let source = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/mac_video_player_test.mm");
            let to = std::env::temp_dir().join(format!("nl-mac-video-{}", std::process::id()));
            let mut clang = Command::new("clang++");
            clang.args(["-fobjc-arc", "-std=c++17", "-O1", source, "-o"]).arg(&to);
            for name in ["AVFoundation", "CoreMedia", "CoreVideo", "Foundation", "QuartzCore"] {
                clang.args(["-framework", name]);
            }
            let built = clang.output().unwrap();
            assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
            to
        })
    }

    /// What the program printed for a test clip.
    fn run(clip: &str, mode: &str) -> String {
        let clip = format!("{}/src/video_player/testdata/{clip}", env!("CARGO_MANIFEST_DIR"));
        let done = Command::new(program()).args([clip.as_str(), mode]).output().unwrap();
        let said = String::from_utf8_lossy(&done.stdout).into_owned();
        assert!(
            done.status.success(),
            "{clip} {mode}: {}\n{said}\n{}",
            done.status,
            String::from_utf8_lossy(&done.stderr)
        );
        said
    }

    /// The numbers of every line of this kind.
    fn lines(said: &str, kind: &str) -> Vec<Vec<i64>> {
        said.lines()
            .filter_map(|line| line.strip_prefix(kind)?.strip_prefix(' '))
            .map(|rest| rest.split(' ').map(|n| n.parse().unwrap()).collect())
            .collect()
    }

    fn near(got: &[i64], want: [i64; 3], what: &str) {
        assert!(got.iter().zip(want).all(|(a, b)| (a - b).abs() <= 24), "{what}: {got:?} for {want:?}");
    }

    #[test]
    fn portrait_videos_play_to_the_end_and_say_how_theyre_turned() {
        for clip in ["portrait-h264.mp4", "portrait-hevc.mp4", "iphone-h264.mov"] {
            let said = run(clip, "play");
            let pictures = lines(&said, "picture");
            assert!(pictures.len() > 5, "{clip}: {} pictures", pictures.len());
            let first = &pictures[0];
            assert_eq!(first[..2], [320, 180], "{clip}");
            // Eight colors, four across and two down: each quarter has two.
            for (at, want) in [(0, [255, 0, 0]), (2, [0, 128, 0]), (4, [0, 0, 255]), (6, [255, 255, 255])] {
                near(&first[2 + at * 3..][..3], want, clip);
            }
            let news = lines(&said, "news");
            let [phase, turns, width, height, position, duration, sound] = news.last().unwrap()[..] else {
                panic!("{said}")
            };
            assert_eq!((phase, turns, width, height, sound), (4, 1, 320, 180, 1), "{clip}");
            assert!((900_000..=1_100_000).contains(&duration) && position > 800_000, "{clip}: {said}");
        }
    }

    /// AVFoundation's own conversion leaves room for highlights above white,
    /// so white is darker than in SDR video. It has to stay easy to see.
    #[test]
    fn hdr_comes_out_as_sdr() {
        let shown = ["hlg-hevc.mp4", "pq-hevc.mp4", "iphone-hlg.mov"].map(|clip| {
            let first = lines(&run(clip, "play"), "picture").remove(0);
            [0, 1, 2, 3].map(|bar| first[2 + bar * 3 + 1])
        });
        for [black, gray, white, bright] in shown {
            assert!(black <= 12 && gray >= 40 && gray < white, "HLG, PQ and an iPhone's: {shown:?}");
            assert!(white >= 120 && bright > white, "HLG, PQ and an iPhone's: {shown:?}");
        }
    }

    #[test]
    fn it_pauses_jumps_and_plays_on() {
        let said = run("portrait-h264.mp4", "jump");
        assert!(said.lines().any(|line| line == "jumped"), "{said}");
        let paused_there =
            lines(&said, "news").iter().any(|news| news[0] == 3 && (news[4] - 500_000).abs() < 40_000);
        assert!(paused_there, "{said}");
    }

    #[test]
    fn opened_after_its_end_it_plays_from_the_start() {
        let said = run("portrait-h264.mp4", "past");
        assert!(lines(&said, "picture").len() > 5, "{said}");
        let playing: Vec<_> = lines(&said, "news").into_iter().filter(|news| news[0] == 2).collect();
        assert!(playing.first().is_some_and(|news| news[4] < 900_000), "{said}");
        // What it opened with isn't told as a place in the video, nor one past its end.
        let all = lines(&said, "news");
        assert!(all.iter().filter(|news| news[0] != 0).all(|news| news[4] <= news[5]), "{said}");
    }

    #[test]
    fn a_file_thats_no_video_fails_with_a_reason() {
        let file = std::env::temp_dir().join(format!("nl-mac-no-video-{}", std::process::id()));
        std::fs::write(&file, [7u8; 5000]).unwrap();
        let done = Command::new(program()).arg(&file).arg("play").output().unwrap();
        let _ = std::fs::remove_file(&file);
        let said = String::from_utf8_lossy(&done.stdout);
        assert_eq!(done.status.code(), Some(4), "{said}");
        assert!(said.lines().any(|line| line.starts_with("said ")), "{said}");
    }

    #[test]
    fn closing_it_lets_go_of_everything() {
        let said = run("portrait-h264.mp4", "close");
        assert!(said.lines().any(|line| line == "done"), "{said}");
    }

    /// What the player's calls find, and the pictures and reports they make.
    #[test]
    fn its_calls_reach_the_viewer() {
        let (shown, pictures) = channel();
        let (told, reports) = channel();
        let shown = Mutex::new(shown);
        let news_of = |phase, position_us| News {
            phase,
            turns: 1,
            width: 2,
            height: 2,
            position_us,
            duration_us: 1_000_000,
            has_sound: true,
        };
        let file = Phone::with((0..100).collect()).file();
        let context = Arc::new(Context {
            file: file.clone(),
            show: Box::new(move |rows, width, height| {
                shown.lock().unwrap().send((rows.to_vec(), width, height)).unwrap();
            }),
            news: Mutex::new(Told {
                report: Box::new(move |report| told.send(report).unwrap()),
                slow: Slow::default(),
                paced: false,
            }),
            jumped: AtomicBool::new(false),
        });
        let raw = Arc::into_raw(context.clone()).cast_mut().cast::<c_void>();
        let mut buf = [0u8; 4];
        // SAFETY: the context lives until `done`; the buffers are as long as
        // they're said to be.
        unsafe {
            assert_eq!(read(raw, 10, buf.as_mut_ptr(), 4), 4);
            assert_eq!(buf, [10, 11, 12, 13]);
            assert_eq!(read(raw, 98, buf.as_mut_ptr(), 4), 2);
            // Two rows of two, with four bytes between them.
            let rows: Vec<u8> = (0..20).collect();
            picture(raw, rows.as_ptr(), 2, 2, 12);
            news(raw, news_of(2, 250_000));
            file.close();
            assert_eq!(read(raw, 0, buf.as_mut_ptr(), 4), -1);
            news(raw, news_of(5, 300_000));
            done(raw);
        }
        assert_eq!(Arc::strong_count(&context), 1, "given back");
        let packed: Vec<u8> = (0..8).chain(12..20).collect();
        assert_eq!(pictures.try_recv().unwrap(), (packed, 2, 2));
        let report = reports.try_recv().unwrap();
        assert_eq!((report.phase, report.position_us), (Phase::Playing, 250_000));
        let facts = report.facts.unwrap();
        assert_eq!((facts.turns, facts.size, facts.duration_us), (1, Some((2, 2)), 1_000_000));
        assert_eq!(reports.try_recv().unwrap().phase, Phase::Failed(Failure::CantPlay));
    }

    #[test]
    fn a_phone_that_went_away_says_so() {
        let phone = Phone::with(vec![0; 100]);
        *phone.fails.lock().unwrap() = Some(Failure::Offline);
        let (told, reports) = channel();
        let report = Box::new(move |report: Report| {
            let _ = told.send(report);
        });
        let player = Box::new(start(phone.file(), Box::new(|_, _, _| {}), 0, 0.0, report).unwrap());
        let report = reports.recv_timeout(Duration::from_secs(20)).unwrap();
        assert_eq!(report.phase, Phase::Failed(Failure::Offline));
        for thread in player.close() {
            thread.join().unwrap();
        }
    }
}
