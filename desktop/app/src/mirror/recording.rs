// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! One recording of a mirror window: a thread of its own writes the packets,
//! so a slow disk holds up neither the stream nor the window.
//!
//! A file holds one size and codec. When the phone is turned, the window is
//! resized or its stream starts over, the file so far is saved and the
//! recording goes on in another one from the next keyframe.
//!
//! What was recorded is never deleted. A file is called unfinished until it's
//! complete, so one that a crash, a power cut or an unplugged drive cut off
//! says so by its name. A drive that fills up ends the recording while there's
//! still room to finish the file.

use std::{
    path::{Path, PathBuf},
    sync::{
        Mutex,
        mpsc::{Receiver, SyncSender, TrySendError, sync_channel},
    },
    thread::JoinHandle,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use crate::platform::mp4::{MirrorRecorder, VideoCodec, sound_path};

/// Packets waiting to be written, at most: some ten seconds of picture and sound.
const QUEUE: usize = 1024;

/// What a recording leaves free on its drive: the file's end has to fit still.
const ROOM: u64 = 256 * 1024 * 1024;
/// How often the drive's free space is looked at.
const LOOK_EVERY: Duration = Duration::from_secs(2);

/// In a recording's name until its file is complete.
const UNFINISHED: &str = " (unfinished)";

/// `Mirror 1.mp4` while it's being written: `Mirror 1 (unfinished).mp4`.
pub(super) fn unfinished_name(name: &str) -> String {
    match name.rsplit_once('.') {
        Some((stem, ext)) => format!("{stem}{UNFINISHED}.{ext}"),
        None => format!("{name}{UNFINISHED}"),
    }
}

/// Gives a complete file its own name. It keeps the one it has when that
/// doesn't work: it's the same file.
fn name_finished(path: PathBuf) -> PathBuf {
    let (Some(dir), Some(name)) = (path.parent(), path.file_name().and_then(|n| n.to_str())) else {
        return path;
    };
    if !name.contains(UNFINISHED) {
        return path;
    }
    let to = crate::photos::free_path(dir, &name.replacen(UNFINISHED, "", 1));
    // Something may just be looking at the new file, such as an antivirus.
    for wait in [0, 100, 400, 1_000] {
        std::thread::sleep(Duration::from_millis(wait));
        match std::fs::rename(&path, &to) {
            Ok(()) => return to,
            Err(e) => tracing::debug!(error = %e, "a finished recording can't be renamed yet"),
        }
    }
    tracing::warn!("a finished recording keeps its unfinished name");
    path
}

/// What one file holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Format {
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) codec: VideoCodec,
    /// Counts the stream's starts: a new one's times start over.
    stream: u32,
}

impl Format {
    pub(super) fn new(width: u32, height: u32, codec: VideoCodec) -> Format {
        Format { width, height, codec, stream: 0 }
    }
}

/// The sound's rate and channels.
type AudioFormat = (u32, u8);

enum Write {
    /// A picture a file can start with, and the parameter sets for it.
    Keyframe {
        format: Format,
        audio: Option<AudioFormat>,
        params: Vec<u8>,
        time_us: u64,
        data: Vec<u8>,
    },
    Frame {
        time_us: u64,
        data: Vec<u8>,
    },
    Audio {
        format: AudioFormat,
        time_us: u64,
        data: Vec<u8>,
    },
}

/// One file being written.
pub(super) trait Part {
    fn picture(&mut self, keyframe: bool, time_us: u64, data: &[u8]) -> Result<(), String>;
    fn sound(&mut self, time_us: u64, pcm: &[u8]) -> Result<(), String>;
    /// Whether there's a picture in it.
    fn started(&self) -> bool;
    fn path(&self) -> &Path;
    fn finish(self: Box<Self>) -> Result<PathBuf, String>;
}

impl Part for MirrorRecorder {
    fn picture(&mut self, keyframe: bool, time_us: u64, data: &[u8]) -> Result<(), String> {
        self.on_packet(keyframe, time_us, data)
    }

    fn sound(&mut self, time_us: u64, pcm: &[u8]) -> Result<(), String> {
        self.on_audio(time_us, pcm)
    }

    fn started(&self) -> bool {
        self.is_writing()
    }

    fn path(&self) -> &Path {
        MirrorRecorder::path(self)
    }

    fn finish(self: Box<Self>) -> Result<PathBuf, String> {
        MirrorRecorder::finish(*self)
    }
}

/// A file that was written, and how many seconds it holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Saved {
    pub(super) path: PathBuf,
    pub(super) secs: u64,
}

/// Why a recording ended by itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Stopped {
    /// Its drive has no more room.
    DriveFull,
    /// Its file can't be written: the drive was unplugged, for one.
    CantWrite,
}

/// What a recording came to.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Outcome {
    /// Its files, in order.
    pub(super) files: Vec<Saved>,
    /// Files that couldn't be finished, with what was recorded still in them.
    pub(super) unfinished: Vec<PathBuf>,
    /// Sound that couldn't go in its file, in one of its own.
    pub(super) sound: Vec<PathBuf>,
    /// A file couldn't be saved.
    pub(super) failed: bool,
    pub(super) stopped: Option<Stopped>,
}

/// The stream's end of a recording. Dropping it ends the recording.
#[derive(Debug)]
pub(super) struct Recording {
    queue: SyncSender<Write>,
    format: Format,
    audio: Option<AudioFormat>,
    /// Pictures are left out until a keyframe comes: none was written yet, the
    /// format changed, or the disk is too slow to keep up.
    needs_keyframe: bool,
    started_epoch_ms: i64,
}

/// The threads that still write, so quitting can wait for them.
static WRITERS: Mutex<Vec<JoinHandle<()>>> = Mutex::new(Vec::new());

/// Waits up to `most` for every ended recording to be on disk; how many aren't.
pub(super) fn wait_for_writers(most: Duration) -> usize {
    let writers = std::mem::take(&mut *WRITERS.lock().unwrap_or_else(|e| e.into_inner()));
    super::join_by(writers, Instant::now() + most)
}

impl Recording {
    /// Starts a recording. `free` says how much room its drive has, `open`
    /// makes each file, `stopped` hears at once when it ends by itself, and
    /// `done` what came of it, all on the writer's thread. None when there's
    /// no thread to be had.
    pub(super) fn start<P: Part + 'static>(
        format: Format,
        audio: Option<AudioFormat>,
        free: impl FnMut() -> Option<u64> + Send + 'static,
        open: impl FnMut(Format, Option<AudioFormat>, &[u8]) -> P + Send + 'static,
        stopped: impl FnOnce(Stopped) + Send + 'static,
        done: impl FnOnce(Outcome) + Send + 'static,
    ) -> Option<Recording> {
        let (queue, packets) = sync_channel(QUEUE);
        let writer = nectarlink_core::threads::spawn("mirror-recorder", move || {
            done(write(&packets, free, open, stopped));
        })?;
        let mut writers = WRITERS.lock().unwrap_or_else(|e| e.into_inner());
        writers.retain(|w| !w.is_finished());
        writers.push(writer);
        let started_epoch_ms =
            SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
        Some(Recording { queue, format, audio, needs_keyframe: true, started_epoch_ms })
    }

    pub(super) fn started_epoch_ms(&self) -> i64 {
        self.started_epoch_ms
    }

    /// The stream comes in this size and codec from its next keyframe on.
    pub(super) fn set_format(&mut self, width: u32, height: u32, codec: VideoCodec) {
        let format = Format { width, height, codec, ..self.format };
        if format != self.format {
            self.format = format;
            self.needs_keyframe = true;
        }
    }

    /// The stream starts over.
    pub(super) fn new_stream(&mut self) {
        self.format.stream += 1;
        self.needs_keyframe = true;
    }

    /// The sound comes like this from now on; a file has it from its start.
    pub(super) fn set_audio(&mut self, rate: u32, channels: u8) {
        self.audio = Some((rate, channels));
    }

    /// Takes a packet of the picture. False when it had to be left out, and
    /// the phone should send a keyframe to go on with.
    pub(super) fn picture(&mut self, keyframe: bool, params: &[u8], time_us: u64, data: &[u8]) -> bool {
        if data.is_empty() || (self.needs_keyframe && !keyframe) || self.format.width == 0 {
            return true;
        }
        let data = data.to_vec();
        let write = if keyframe {
            let (format, audio, params) = (self.format, self.audio, params.to_vec());
            Write::Keyframe { format, audio, params, time_us, data }
        } else {
            Write::Frame { time_us, data }
        };
        match self.queue.try_send(write) {
            Ok(()) => {
                self.needs_keyframe &= !keyframe;
                true
            }
            Err(TrySendError::Full(_)) => {
                tracing::warn!("the disk is too slow for the recording; leaving some of it out");
                self.needs_keyframe = true;
                false
            }
            // It's saying why already.
            Err(TrySendError::Disconnected(_)) => true,
        }
    }

    pub(super) fn sound(&self, time_us: u64, data: &[u8]) {
        if let Some(format) = self.audio
            && !self.needs_keyframe
        {
            let _ = self.queue.try_send(Write::Audio { format, time_us, data: data.to_vec() });
        }
    }
}

/// The file being written now.
struct Open<P> {
    part: P,
    format: Format,
    audio: Option<AudioFormat>,
    since: Instant,
    sound_failed: bool,
}

impl<P: Part> Open<P> {
    /// Logs sound that couldn't be written, once a file: the picture goes on without it.
    fn sound_failed(&mut self, error: &str) {
        if !std::mem::replace(&mut self.sound_failed, true) {
            tracing::warn!(%error, "couldn't write a recording's sound");
        }
    }

    fn save(self, outcome: &mut Outcome) {
        // Without a picture there's no file.
        if !self.part.started() {
            return;
        }
        let secs = self.since.elapsed().as_secs().max(1);
        let path = self.part.path().to_owned();
        let saved = Box::new(self.part).finish();
        let sound = sound_path(&path);
        if sound.exists() {
            outcome.sound.push(name_finished(sound));
        }
        match saved {
            Ok(path) => outcome.files.push(Saved { path: name_finished(path), secs }),
            Err(e) => {
                tracing::warn!(error = %e, "couldn't save a recording");
                outcome.failed = true;
                if std::fs::metadata(&path).is_ok_and(|m| m.len() > 0) {
                    outcome.unfinished.push(path);
                }
            }
        }
    }
}

/// Writes until the recording ends, or can't go on.
fn write<P: Part>(
    packets: &Receiver<Write>,
    mut free: impl FnMut() -> Option<u64>,
    mut open: impl FnMut(Format, Option<AudioFormat>, &[u8]) -> P,
    stopped: impl FnOnce(Stopped),
) -> Outcome {
    let mut outcome = Outcome::default();
    let mut current: Option<Open<P>> = None;
    let mut full = || free().is_some_and(|bytes| bytes < ROOM);
    let mut looked: Option<Instant> = None;
    for packet in packets {
        // Also before the first file: there's no use in starting one.
        if looked.is_none_or(|at| at.elapsed() >= LOOK_EVERY) {
            looked = Some(Instant::now());
            if full() {
                outcome.stopped = Some(Stopped::DriveFull);
                break;
            }
        }
        let written = match packet {
            Write::Keyframe { format, audio, params, time_us, data } => {
                if let Some(done) = current.take_if(|c| c.format != format) {
                    done.save(&mut outcome);
                }
                let file = current.get_or_insert_with(|| Open {
                    part: open(format, audio, &params),
                    format,
                    audio,
                    since: Instant::now(),
                    sound_failed: false,
                });
                file.part.picture(true, time_us, &data)
            }
            Write::Frame { time_us, data } => {
                current.as_mut().map_or(Ok(()), |file| file.part.picture(false, time_us, &data))
            }
            Write::Audio { format, time_us, data } => {
                match current.as_mut().filter(|c| c.audio == Some(format)) {
                    Some(file) => match file.part.sound(time_us, &data) {
                        Err(e) if !full() => {
                            file.sound_failed(&e);
                            Ok(())
                        }
                        written => written,
                    },
                    None => Ok(()),
                }
            }
        };
        if let Err(e) = written {
            tracing::warn!(error = %e, "a recording can't go on");
            outcome.stopped = Some(if full() { Stopped::DriveFull } else { Stopped::CantWrite });
            break;
        }
    }
    if let Some(why) = outcome.stopped {
        // Before the file is finished, which can take a while.
        stopped(why);
    }
    if let Some(last) = current {
        last.save(&mut outcome);
    }
    outcome
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use super::*;

    /// Writes what it gets into a list, named after its size.
    struct Fake {
        name: String,
        log: mpsc::Sender<String>,
        slow: Duration,
        pictures: u32,
        /// The picture that can't be written any more, from 1.
        fails_at: u32,
        path: PathBuf,
    }

    impl Part for Fake {
        fn picture(&mut self, keyframe: bool, time_us: u64, _: &[u8]) -> Result<(), String> {
            self.pictures += 1;
            let kind = if keyframe { "key" } else { "frame" };
            let _ = self.log.send(format!("{} {kind} {time_us}", self.name));
            if self.pictures == self.fails_at { Err("gone".into()) } else { Ok(()) }
        }

        fn sound(&mut self, time_us: u64, _: &[u8]) -> Result<(), String> {
            let _ = self.log.send(format!("{} sound {time_us}", self.name));
            Ok(())
        }

        fn started(&self) -> bool {
            self.pictures > 0
        }

        fn path(&self) -> &Path {
            &self.path
        }

        fn finish(self: Box<Self>) -> Result<PathBuf, String> {
            std::thread::sleep(self.slow);
            if self.fails_at > 0 { Err("still gone".into()) } else { Ok(self.path) }
        }
    }

    fn record(slow: Duration) -> (Recording, mpsc::Receiver<String>, mpsc::Receiver<Outcome>) {
        let (log, logged) = mpsc::channel();
        let (tell, outcome) = mpsc::channel();
        let recording = Recording::start(
            Format::new(1080, 2400, VideoCodec::default()),
            Some((48_000, 2)),
            || None,
            move |format, _, _| {
                let name = format!("{}x{}#{}", format.width, format.height, format.stream);
                let path = PathBuf::from(&name);
                Fake { name, log: log.clone(), slow, pictures: 0, fails_at: 0, path }
            },
            |why| panic!("stopped by itself: {why:?}"),
            move |o| {
                let _ = tell.send(o);
            },
        );
        (recording.expect("a thread"), logged, outcome)
    }

    /// What a recording of five pictures comes to in a file at `path`, on a
    /// drive with `free` room, whose picture `fails_at` can't be written; and
    /// how many pictures it got.
    fn five_pictures(path: &Path, free: Option<u64>, fails_at: u32) -> (Outcome, usize, Option<Stopped>) {
        let (queue, packets) = sync_channel(QUEUE);
        let mut r = Recording {
            queue,
            format: Format::new(1080, 2400, VideoCodec::default()),
            audio: None,
            needs_keyframe: true,
            started_epoch_ms: 0,
        };
        for i in 0..5 {
            assert!(r.picture(i == 0, b"", i, b"p"));
        }
        drop(r);
        let (log, logged) = mpsc::channel();
        let mut told = None;
        let outcome = write(
            &packets,
            || free,
            |_, _, _| Fake {
                name: "file".into(),
                log: log.clone(),
                slow: Duration::ZERO,
                pictures: 0,
                fails_at,
                path: path.to_owned(),
            },
            |why| told = Some(why),
        );
        drop(log);
        (outcome, logged.iter().count(), told)
    }

    #[test]
    fn a_file_that_cant_be_written_ends_the_recording_and_stays() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Mirror (unfinished).mp4");
        std::fs::write(&path, b"what there is").unwrap();
        let (outcome, pictures, told) = five_pictures(&path, Some(ROOM * 2), 3);
        assert_eq!(pictures, 3, "none after the one that failed");
        assert_eq!(told, Some(Stopped::CantWrite));
        assert_eq!(outcome.stopped, told);
        assert!(outcome.failed && outcome.files.is_empty());
        assert_eq!(outcome.unfinished, std::slice::from_ref(&path));
        assert_eq!(std::fs::read(&path).unwrap(), b"what there is");
    }

    #[test]
    fn a_full_drive_ends_the_recording() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Mirror (unfinished).mp4");
        let (outcome, pictures, told) = five_pictures(&path, Some(ROOM - 1), 0);
        assert_eq!((pictures, told), (0, Some(Stopped::DriveFull)));
        assert_eq!(outcome, Outcome { stopped: told, ..Outcome::default() });
    }

    #[test]
    fn a_file_gets_its_own_name_once_it_is_complete() {
        assert_eq!(unfinished_name("Mirror 1.02.03.mp4"), "Mirror 1.02.03 (unfinished).mp4");
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("Mirror 1.mp4"), b"another").unwrap();
        let path = dir.path().join(unfinished_name("Mirror 1.mp4"));
        std::fs::write(&path, b"new").unwrap();
        let (outcome, pictures, told) = five_pictures(&path, Some(ROOM), 0);
        assert_eq!((pictures, told), (5, None));
        // Never over another file.
        assert_eq!(outcome.files[0].path, dir.path().join("Mirror 1 (2).mp4"));
        assert_eq!(std::fs::read(&outcome.files[0].path).unwrap(), b"new");
        assert!(!path.exists());
    }

    fn names(outcome: &Outcome) -> Vec<String> {
        outcome.files.iter().map(|f| f.path.display().to_string()).collect()
    }

    #[test]
    fn turning_the_phone_goes_on_in_another_file() {
        let (mut r, logged, outcome) = record(Duration::ZERO);
        // Nothing before the first keyframe.
        assert!(r.picture(false, b"", 1, b"p"));
        r.sound(1, b"s");
        assert!(r.picture(true, b"", 2, b"p"));
        r.sound(3, b"s");
        assert!(r.picture(false, b"", 4, b"p"));
        // The same format again changes nothing.
        r.set_format(1080, 2400, VideoCodec::default());
        assert!(r.picture(false, b"", 5, b"p"));
        r.set_format(2400, 1080, VideoCodec::default());
        // Not into the old file, nor before a keyframe into the new one.
        assert!(r.picture(false, b"", 6, b"p"));
        assert!(r.picture(true, b"", 7, b"p"));
        // The stream starts over at the same size.
        r.new_stream();
        assert!(r.picture(false, b"", 8, b"p"));
        assert!(r.picture(true, b"", 1, b"p"));
        drop(r);
        let outcome = outcome.recv_timeout(Duration::from_secs(10)).unwrap();
        assert_eq!(names(&outcome), ["1080x2400#0", "2400x1080#0", "2400x1080#1"]);
        assert_eq!(
            logged.iter().collect::<Vec<_>>(),
            [
                "1080x2400#0 key 2",
                "1080x2400#0 sound 3",
                "1080x2400#0 frame 4",
                "1080x2400#0 frame 5",
                "2400x1080#0 key 7",
                "2400x1080#1 key 1",
            ]
        );
    }

    #[test]
    fn a_recording_without_a_picture_saves_nothing() {
        let (mut r, _logged, outcome) = record(Duration::ZERO);
        assert!(r.picture(false, b"", 1, b"p"));
        drop(r);
        assert_eq!(outcome.recv_timeout(Duration::from_secs(10)).unwrap(), Outcome::default());
    }

    #[test]
    fn quitting_waits_until_the_file_is_saved() {
        let (mut r, _logged, outcome) = record(Duration::from_millis(300));
        assert!(r.picture(true, b"", 1, b"p"));
        drop(r);
        // Other tests' writers may be in the list too, all of them short.
        assert_eq!(wait_for_writers(Duration::from_secs(20)), 0);
        // Either waited for here or by another test that ran this at the same time.
        assert_eq!(names(&outcome.recv_timeout(Duration::from_secs(20)).unwrap()), ["1080x2400#0"]);
    }

    #[test]
    fn a_disk_that_cant_keep_up_asks_for_a_keyframe_once_there_is_room() {
        let (queue, packets) = sync_channel(1);
        let mut r = Recording {
            queue,
            format: Format::new(1080, 2400, VideoCodec::default()),
            audio: None,
            needs_keyframe: true,
            started_epoch_ms: 0,
        };
        assert!(r.picture(true, b"", 1, b"p"));
        assert!(!r.picture(false, b"", 2, b"p"), "no room");
        drop(packets.recv());
        // What came after the gap can't be decoded without what was left out.
        assert!(r.picture(false, b"", 3, b"p"));
        assert!(packets.try_recv().is_err());
        assert!(r.picture(true, b"", 4, b"p"));
        assert!(matches!(packets.try_recv(), Ok(Write::Keyframe { time_us: 4, .. })));
    }
}
