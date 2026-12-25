// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! One recording of a mirror window: a thread of its own writes the packets,
//! so a slow disk holds up neither the stream nor the window.
//!
//! A file holds one size and codec. When the phone is turned, the window is
//! resized or its stream starts over, the file so far is saved and the
//! recording goes on in another one from the next keyframe.

use std::{
    path::PathBuf,
    sync::{
        Mutex,
        mpsc::{Receiver, SyncSender, TrySendError, sync_channel},
    },
    thread::JoinHandle,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use crate::platform::mp4::{MirrorRecorder, VideoCodec};

/// Packets waiting to be written, at most: some ten seconds of picture and sound.
const QUEUE: usize = 1024;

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

/// What a recording came to: its files, in order, and what went wrong with
/// the ones that couldn't be saved.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Outcome {
    pub(super) files: Vec<Saved>,
    pub(super) error: Option<String>,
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
    /// Starts a recording. `open` makes each file, and `done` hears what came
    /// of it, on the writer's thread. None when there's no thread to be had.
    pub(super) fn start<P: Part + 'static>(
        format: Format,
        audio: Option<AudioFormat>,
        open: impl FnMut(Format, Option<AudioFormat>, &[u8]) -> P + Send + 'static,
        done: impl FnOnce(Outcome) + Send + 'static,
    ) -> Option<Recording> {
        let (queue, packets) = sync_channel(QUEUE);
        let writer = nectarlink_core::threads::spawn("mirror-recorder", move || done(write(&packets, open)))?;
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
    failed: bool,
}

impl<P: Part> Open<P> {
    /// Logs a packet that couldn't be written, once a file.
    fn check(&mut self, written: Result<(), String>) {
        if let Err(e) = written
            && !std::mem::replace(&mut self.failed, true)
        {
            tracing::warn!(error = %e, "couldn't write a packet of the recording");
        }
    }

    fn save(self, outcome: &mut Outcome) {
        // Without a picture there's no file.
        if !self.part.started() {
            return;
        }
        let secs = self.since.elapsed().as_secs().max(1);
        match Box::new(self.part).finish() {
            Ok(path) => outcome.files.push(Saved { path, secs }),
            Err(e) => {
                tracing::warn!(error = %e, "couldn't save a recording");
                outcome.error.get_or_insert(e);
            }
        }
    }
}

/// Writes until the recording ends.
fn write<P: Part>(
    packets: &Receiver<Write>,
    mut open: impl FnMut(Format, Option<AudioFormat>, &[u8]) -> P,
) -> Outcome {
    let mut outcome = Outcome::default();
    let mut current: Option<Open<P>> = None;
    for packet in packets {
        match packet {
            Write::Keyframe { format, audio, params, time_us, data } => {
                if let Some(done) = current.take_if(|c| c.format != format) {
                    done.save(&mut outcome);
                }
                let file = current.get_or_insert_with(|| Open {
                    part: open(format, audio, &params),
                    format,
                    audio,
                    since: Instant::now(),
                    failed: false,
                });
                let written = file.part.picture(true, time_us, &data);
                file.check(written);
            }
            Write::Frame { time_us, data } => {
                if let Some(file) = current.as_mut() {
                    let written = file.part.picture(false, time_us, &data);
                    file.check(written);
                }
            }
            Write::Audio { format, time_us, data } => {
                if let Some(file) = current.as_mut().filter(|c| c.audio == Some(format)) {
                    let written = file.part.sound(time_us, &data);
                    file.check(written);
                }
            }
        }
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
    }

    impl Part for Fake {
        fn picture(&mut self, keyframe: bool, time_us: u64, _: &[u8]) -> Result<(), String> {
            self.pictures += 1;
            let kind = if keyframe { "key" } else { "frame" };
            let _ = self.log.send(format!("{} {kind} {time_us}", self.name));
            Ok(())
        }

        fn sound(&mut self, time_us: u64, _: &[u8]) -> Result<(), String> {
            let _ = self.log.send(format!("{} sound {time_us}", self.name));
            Ok(())
        }

        fn started(&self) -> bool {
            self.pictures > 0
        }

        fn finish(self: Box<Self>) -> Result<PathBuf, String> {
            std::thread::sleep(self.slow);
            Ok(self.name.into())
        }
    }

    fn record(slow: Duration) -> (Recording, mpsc::Receiver<String>, mpsc::Receiver<Outcome>) {
        let (log, logged) = mpsc::channel();
        let (tell, outcome) = mpsc::channel();
        let recording = Recording::start(
            Format::new(1080, 2400, VideoCodec::default()),
            Some((48_000, 2)),
            move |format, _, _| Fake {
                name: format!("{}x{}#{}", format.width, format.height, format.stream),
                log: log.clone(),
                slow,
                pictures: 0,
            },
            move |o| {
                let _ = tell.send(o);
            },
        );
        (recording.expect("a thread"), logged, outcome)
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
