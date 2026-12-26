// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Videos from the phone on macOS: AVPlayer plays them (`cpp/mac_video_player.mm`),
//! asking here for each part of the file, and its pictures go to the viewer's
//! `VideoView`.

#![allow(unsafe_code)]

use std::{
    ffi::c_void,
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
    done: unsafe extern "C" fn(*mut c_void),
}

unsafe extern "C" {
    fn nl_mac_video_open(calls: Calls, size: u64, from_us: i64, volume: f32, main_queue: bool)
    -> *mut c_void;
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
    news: Mutex<Told>,
}

struct Told {
    report: Box<dyn Fn(Report) + Send>,
    slow: Slow,
    /// The file knows how fast it's read.
    paced: bool,
}

/// SAFETY for all four: `context` is the `Context` `nl_mac_video_open` got,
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
    let slow = told.slow.tell(phase, Instant::now());
    (told.report)(Report { phase, position_us: news.position_us, facts, slow });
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
    let mut player = start(file, show, from_us, volume, report, true)?;
    player.stream = Some(stream);
    Ok(Box::new(player))
}

fn start(
    file: VideoFile,
    show: Show,
    from_us: i64,
    volume: f32,
    report: Box<dyn Fn(Report) + Send>,
    main_queue: bool,
) -> std::io::Result<MacPlayer> {
    let news = Mutex::new(Told { report, slow: Slow::default(), paced: false });
    let context = Arc::new(Context { file, show, news });
    let steering = Arc::new(Mutex::new(Steering {
        handle: None,
        context,
        playing: true,
        from_us,
        volume,
        closed: false,
    }));
    let shared = steering.clone();
    let opening =
        std::thread::Builder::new().name("video-opener".into()).spawn(move || open(&shared, main_queue))?;
    Ok(MacPlayer { steering, stream: None, opening: Some(opening) })
}

/// Waits for the phone's first answer, then opens the player.
fn open(steering: &Mutex<Steering>, main_queue: bool) {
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
    let calls = Calls { context: Arc::into_raw(context).cast_mut().cast(), read, picture, news, done };
    // SAFETY: the context stays until `done`.
    unsafe {
        let video = nl_mac_video_open(calls, size, steering.from_us, steering.volume, main_queue);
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
            s.from_us = to_us.max(0);
            if let Some(video) = &s.handle {
                // SAFETY: as above.
                unsafe { nl_mac_video_seek(video.0, s.from_us) };
            }
        });
        let context = self.steering.lock().unwrap_or_else(|e| e.into_inner()).context.clone();
        context.news.lock().unwrap_or_else(|e| e.into_inner()).slow.jumped();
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
    use std::{
        sync::mpsc::{Receiver, channel},
        time::Duration,
    };

    use super::*;
    use crate::video_player::reader::tests::Phone;

    type Picture = (Vec<u8>, u32, u32);

    struct Test {
        player: Option<Box<MacPlayer>>,
        file: VideoFile,
        pictures: Receiver<Picture>,
        reports: Receiver<Report>,
    }

    fn open(bytes: &[u8], from_us: i64) -> Test {
        let (shown, pictures) = channel();
        let (told, reports) = channel();
        let shown = Mutex::new(shown);
        let file = Phone::with(bytes.to_vec()).file();
        let show = Box::new(move |bytes: &[u8], width, height| {
            let _ = shown.lock().unwrap().send((bytes.to_vec(), width, height));
        });
        let report = Box::new(move |report| {
            let _ = told.send(report);
        });
        // No main loop runs in a test: a queue of the player's own.
        let player = start(file.clone(), show, from_us, 0.0, report, false).unwrap();
        Test { player: Some(Box::new(player)), file, pictures, reports }
    }

    impl Test {
        fn wait_for(&self, phase: Phase) -> Report {
            let until = Instant::now() + Duration::from_secs(60);
            let mut last = None;
            while let Ok(report) = self.reports.recv_timeout(until.saturating_duration_since(Instant::now()))
            {
                if report.phase == phase {
                    return report;
                }
                last = Some(report);
            }
            panic!("never {phase:?}, but {last:?}");
        }

        fn picture(&self) -> Picture {
            self.pictures.recv_timeout(Duration::from_secs(60)).unwrap()
        }
    }

    impl Drop for Test {
        fn drop(&mut self) {
            self.file.close();
            if let Some(player) = self.player.take() {
                for thread in player.close() {
                    let _ = thread.join();
                }
            }
        }
    }

    /// The color in the middle of a part of a picture, as red, green, blue.
    fn color((rows, width, height): &Picture, x: f32, y: f32) -> [u8; 3] {
        let at = (y * *height as f32) as usize * *width as usize + (x * *width as f32) as usize;
        [rows[at * 4 + 2], rows[at * 4 + 1], rows[at * 4]]
    }

    fn near(got: [u8; 3], want: [u8; 3], what: &str) {
        assert!(got.iter().zip(want).all(|(a, b)| a.abs_diff(b) <= 24), "{what}: {got:?} for {want:?}");
    }

    #[test]
    fn portrait_videos_play_to_the_end_and_say_how_theyre_turned() {
        for (name, bytes) in [
            ("h264", include_bytes!("../video_player/testdata/portrait-h264.mp4").as_slice()),
            ("hevc", include_bytes!("../video_player/testdata/portrait-hevc.mp4").as_slice()),
        ] {
            let test = open(bytes, 0);
            let picture = test.picture();
            assert_eq!((picture.1, picture.2), (320, 180), "{name}");
            near(color(&picture, 0.25, 0.25), [255, 0, 0], name);
            near(color(&picture, 0.75, 0.25), [0, 128, 0], name);
            near(color(&picture, 0.25, 0.75), [0, 0, 255], name);
            near(color(&picture, 0.75, 0.75), [255, 255, 255], name);
            let end = test.wait_for(Phase::Ended);
            let facts = end.facts.unwrap();
            assert_eq!((facts.turns, facts.size), (1, Some((320, 180))), "{name}");
            assert!((900_000..=1_100_000).contains(&facts.duration_us) && facts.sound.is_some(), "{name}");
        }
    }

    #[test]
    fn hdr_comes_out_as_sdr() {
        for (name, bytes) in [
            ("hlg", include_bytes!("../video_player/testdata/hlg-hevc.mp4").as_slice()),
            ("pq", include_bytes!("../video_player/testdata/pq-hevc.mp4").as_slice()),
        ] {
            let test = open(bytes, 0);
            let picture = test.picture();
            let [black, gray, white, bright] =
                [0.125, 0.375, 0.625, 0.875].map(|x| color(&picture, x, 0.5)[1]);
            let said = format!("{name}: {black} {gray} {white} {bright}");
            assert!(black <= 12 && (50..=170).contains(&gray), "{said}");
            assert!(white >= 170 && bright >= white, "{said}");
        }
    }

    #[test]
    fn a_pause_and_a_jump() {
        let test = open(include_bytes!("../video_player/testdata/portrait-h264.mp4"), 0);
        let player = test.player.as_ref().unwrap();
        player.set_playing(false);
        test.wait_for(Phase::Paused);
        test.pictures.try_iter().count();
        player.seek(500_000);
        test.picture();
        let until = Instant::now() + Duration::from_secs(60);
        while test.wait_for(Phase::Paused).position_us != 500_000 {
            assert!(Instant::now() < until);
        }
        player.set_playing(true);
        test.wait_for(Phase::Ended);
    }

    #[test]
    fn a_broken_file_and_a_phone_that_went_away_say_so() {
        let test = open(&[7; 5000], 0);
        test.wait_for(Phase::Failed(Failure::CantPlay));

        let phone = Phone::with(vec![0; 100]);
        *phone.fails.lock().unwrap() = Some(Failure::Offline);
        let (told, reports) = channel();
        let report = Box::new(move |report: Report| {
            let _ = told.send(report);
        });
        let player = Box::new(start(phone.file(), Box::new(|_, _, _| {}), 0, 0.0, report, false).unwrap());
        let report = reports.recv_timeout(Duration::from_secs(20)).unwrap();
        assert_eq!(report.phase, Phase::Failed(Failure::Offline));
        for thread in player.close() {
            thread.join().unwrap();
        }
    }
}
