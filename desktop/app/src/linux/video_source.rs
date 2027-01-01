// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Videos from the phone on Linux: the app reads the file itself
//! (`video_tracks`), the FFmpeg that mirroring uses decodes it, and the
//! pictures go to the viewer's `VideoView`.

#![allow(unsafe_code)]
// Built without FFmpeg's headers nothing here is ever asked for.
#![cfg_attr(not(linux_ffmpeg_video), allow(dead_code))]

use std::{sync::mpsc::channel, time::Duration};

use nectarlink_desktop_logic::{
    video_colors::{Converter, PictureColors, Planes, fitted},
    video_file::{Codec, Problem, Transfer},
    video_tracks::{Pictures, Sample, Sound, tracks},
};

use super::audio_out;
use crate::{
    bridge::native::ffi,
    video_player::{
        Control, Facts, Failure, Report,
        engine::{Engine, Outside, Screen, Source, Speaker},
        reader::VideoFile,
    },
};

/// The longest side of a picture: each goes through memory to the window.
const LONGEST_SIDE: u32 = 1920;
/// Garbled samples in a row before it's given up on.
const MOST_BROKEN: u32 = 30;

/// Plays `file` from `from_us` in the views of `stream`.
pub(crate) fn play(
    file: VideoFile,
    stream: String,
    from_us: i64,
    volume: f32,
    report: Box<dyn Fn(Report) + Send>,
) -> std::io::Result<Box<dyn Control>> {
    let outside = Outside {
        speaker: Box::new(|rate, channels| match audio_out::Player::start(rate, channels) {
            Ok(player) => Some(Box::new(Speakers(player))),
            Err(e) => {
                tracing::warn!(error = %e, "a video plays without sound");
                None
            }
        }),
        // What the player gathers first, and the sound server's own buffer.
        sound_delay: Duration::from_millis(u64::from(crate::settings::phone_sound_buffer_ms()) + 40),
        has_enough: Box::new({
            let file = file.clone();
            move || file.has_enough()
        }),
        keep_awake: keep_awake(),
        report,
    };
    let engine = Engine::start(
        move || VideoSource::open(file),
        move || Viewer::new(stream),
        outside,
        from_us,
        volume,
    )?;
    Ok(Box::new(engine))
}

struct Speakers(audio_out::Player);

impl Speaker for Speakers {
    fn play(&self, pcm: Vec<u8>) {
        self.0.push(pcm);
    }
}

/// Asks the desktop to leave the screen on while a video plays. On a thread of
/// its own, which ends with the player: a desktop may take its time to answer.
fn keep_awake() -> Box<dyn Fn(bool) + Send> {
    let (ask, asked) = channel::<bool>();
    let started = std::thread::Builder::new().name("video-awake".into()).spawn(move || {
        let mut keep = screen_keeper("Playing a video");
        for awake in asked {
            keep(awake);
        }
    });
    if let Err(e) = started {
        tracing::debug!(error = %e, "the screen may go dark while a video plays");
    }
    Box::new(move |awake| {
        let _ = ask.send(awake);
    })
}

/// Asks the desktop to leave the screen on, and tells it when it needn't any
/// more. `why` is what a desktop may show its user. The connection goes with it,
/// and what it asked for with that.
pub fn screen_keeper(why: &'static str) -> impl FnMut(bool) {
    const NAME: &str = "org.freedesktop.ScreenSaver";
    const PATH: &str = "/org/freedesktop/ScreenSaver";
    let mut bus = None;
    let mut cookie: Option<u32> = None;
    move |on| {
        if on == cookie.is_some() {
            return;
        }
        if bus.is_none() {
            bus = super::session_bus().ok();
        }
        let Some(open) = &bus else { return };
        let done = match cookie.take() {
            None => open
                .call_method(Some(NAME), PATH, Some(NAME), "Inhibit", &("NectarLink", why))
                .and_then(|reply| reply.body().deserialize::<u32>())
                .map(|new| cookie = Some(new)),
            Some(old) => open.call_method(Some(NAME), PATH, Some(NAME), "UnInhibit", &(old,)).map(|_| ()),
        };
        if let Err(e) = done {
            tracing::debug!(error = %e, "the desktop doesn't say whether the screen stays on");
            // The desktop lets go of what a connection asked for once that's closed.
            bus = None;
        }
    }
}

// ---- FFmpeg ----

/// A decoded picture in memory.
pub(crate) struct Picture {
    width: usize,
    height: usize,
    /// Bytes from one row to the next, in both planes.
    stride: usize,
    luma: Vec<u8>,
    chroma: Vec<u8>,
    wide: bool,
    colors: PictureColors,
    /// The stream doesn't name its colors: the file may.
    unnamed: bool,
}

enum Received {
    Picture(i64, Picture),
    /// It wants the next sample first.
    Hungry,
    End,
}

#[cfg(linux_ffmpeg_video)]
mod decoders {
    use std::{
        ffi::{CStr, c_char, c_int, c_void},
        io::{Error, Result},
        ptr::NonNull,
    };

    use super::*;

    /// `NectarlinkPlayedPicture`.
    #[repr(C)]
    struct Played {
        y: *const u8,
        uv: *const u8,
        width: c_int,
        height: c_int,
        stride_y: c_int,
        stride_uv: c_int,
        wide: bool,
        full_range: bool,
        matrix: c_int,
        transfer: c_int,
        time_us: i64,
    }

    unsafe extern "C" {
        fn nectarlink_video_player_create(
            codec: *const c_char,
            error: *mut c_char,
            capacity: usize,
        ) -> *mut c_void;
        fn nectarlink_video_player_send(
            player: *mut c_void,
            bytes: *const u8,
            length: usize,
            time_us: i64,
            error: *mut c_char,
            capacity: usize,
        ) -> c_int;
        fn nectarlink_video_player_receive(
            player: *mut c_void,
            picture: *mut Played,
            error: *mut c_char,
            capacity: usize,
        ) -> c_int;
        fn nectarlink_video_decoder_destroy(decoder: *mut c_void);
        fn nectarlink_video_decoder_next_device(
            decoder: *mut c_void,
            error: *mut c_char,
            capacity: usize,
        ) -> bool;
        fn nectarlink_video_decoder_backend(decoder: *const c_void) -> *const c_char;
        fn nectarlink_video_decoder_flush(decoder: *mut c_void);

        fn nectarlink_video_aac_decoder_create(error: *mut c_char, capacity: usize) -> *mut c_void;
        fn nectarlink_video_aac_decoder_destroy(decoder: *mut c_void);
        fn nectarlink_video_aac_decoder_send(
            decoder: *mut c_void,
            bytes: *const u8,
            length: usize,
            error: *mut c_char,
            capacity: usize,
        ) -> c_int;
        fn nectarlink_video_aac_decoder_receive(
            decoder: *mut c_void,
            pcm: *mut *const i16,
            frames: *mut usize,
            sample_rate: *mut c_int,
            channels: *mut c_int,
            error: *mut c_char,
            capacity: usize,
        ) -> c_int;
    }

    /// Where the decoders write what went wrong.
    struct Said([c_char; 256]);

    impl Said {
        fn new() -> Self {
            Said([0; 256])
        }

        fn error(&self) -> Error {
            // SAFETY: zero-filled, and written as a string that ends within it.
            Error::other(unsafe { CStr::from_ptr(self.0.as_ptr()) }.to_string_lossy().into_owned())
        }
    }

    pub(super) struct VideoDecoder(NonNull<c_void>);

    impl VideoDecoder {
        pub(super) fn new(codec: &CStr) -> Result<Self> {
            let mut said = Said::new();
            // SAFETY: writes only within the buffer given.
            let decoder =
                unsafe { nectarlink_video_player_create(codec.as_ptr(), said.0.as_mut_ptr(), said.0.len()) };
            NonNull::new(decoder).map(Self).ok_or_else(|| said.error())
        }

        pub(super) fn backend(&self) -> String {
            // SAFETY: a live decoder gives a string that's always there.
            unsafe { CStr::from_ptr(nectarlink_video_decoder_backend(self.0.as_ptr())) }
                .to_string_lossy()
                .into_owned()
        }

        /// The next way to decode, after this one failed: from a key sample.
        pub(super) fn next_device(&mut self) -> bool {
            let mut said = Said::new();
            // SAFETY: this owns the decoder; the buffer is as long as it says.
            unsafe {
                nectarlink_video_decoder_next_device(self.0.as_ptr(), said.0.as_mut_ptr(), said.0.len())
            }
        }

        /// False when it's full: pictures have to come out first. Nothing to
        /// send means there's no more.
        pub(super) fn send(&mut self, bytes: &[u8], time_us: i64) -> Result<bool> {
            let mut said = Said::new();
            // SAFETY: the bytes are copied before this returns.
            match unsafe {
                nectarlink_video_player_send(
                    self.0.as_ptr(),
                    bytes.as_ptr(),
                    bytes.len(),
                    time_us,
                    said.0.as_mut_ptr(),
                    said.0.len(),
                )
            } {
                0 => Ok(true),
                1 => Ok(false),
                _ => Err(said.error()),
            }
        }

        pub(super) fn receive(&mut self) -> Result<Received> {
            let mut said = Said::new();
            let mut played = Played {
                y: std::ptr::null(),
                uv: std::ptr::null(),
                width: 0,
                height: 0,
                stride_y: 0,
                stride_uv: 0,
                wide: false,
                full_range: false,
                matrix: 0,
                transfer: 0,
                time_us: 0,
            };
            // SAFETY: both are written within their size.
            let result = unsafe {
                nectarlink_video_player_receive(
                    self.0.as_ptr(),
                    &mut played,
                    said.0.as_mut_ptr(),
                    said.0.len(),
                )
            };
            match result {
                0 => Ok(Received::Hungry),
                1 => {
                    // SAFETY: the decoder checked the planes against the size
                    // and keeps them until it's called again.
                    let picture =
                        unsafe { copy(&played) }.ok_or_else(|| Error::other("a picture of no size"))?;
                    Ok(Received::Picture(played.time_us, picture))
                }
                2 => Ok(Received::End),
                _ => Err(said.error()),
            }
        }

        pub(super) fn flush(&mut self) {
            // SAFETY: nothing of the last picture is in use.
            unsafe { nectarlink_video_decoder_flush(self.0.as_ptr()) };
        }
    }

    impl Drop for VideoDecoder {
        fn drop(&mut self) {
            // SAFETY: this is its only owner.
            unsafe { nectarlink_video_decoder_destroy(self.0.as_ptr()) };
        }
    }

    /// The picture without the decoder's padding.
    ///
    /// SAFETY: the planes hold their rows of the picture.
    unsafe fn copy(played: &Played) -> Option<Picture> {
        let width = usize::try_from(played.width).ok().filter(|width| *width > 0)?;
        let height = usize::try_from(played.height).ok().filter(|height| *height > 0)?;
        let stride = width.checked_mul(if played.wide { 2 } else { 1 })?;
        let plane = |from: *const u8, step: c_int, rows: usize| {
            let mut out = Vec::with_capacity(stride * rows);
            for row in 0..rows {
                // SAFETY: the caller's.
                let row =
                    unsafe { std::slice::from_raw_parts(from.offset(row as isize * step as isize), stride) };
                out.extend_from_slice(row);
            }
            out
        };
        // The numbers are H.273's.
        let transfer = match played.transfer {
            16 => Transfer::Pq,
            18 => Transfer::Hlg,
            _ => Transfer::Sdr,
        };
        Some(Picture {
            width,
            height,
            stride,
            luma: plane(played.y, played.stride_y, height),
            chroma: plane(played.uv, played.stride_uv, height / 2),
            wide: played.wide,
            colors: PictureColors {
                transfer,
                bt601: matches!(played.matrix, 5 | 6),
                bt2020: matches!(played.matrix, 9 | 10),
                full_range: played.full_range,
            },
            unnamed: matches!(played.transfer, 0 | 2) && matches!(played.matrix, 2 | 3),
        })
    }

    pub(super) struct SoundDecoder(NonNull<c_void>);

    impl SoundDecoder {
        pub(super) fn new() -> Result<Self> {
            let mut said = Said::new();
            // SAFETY: writes only within the buffer given.
            let decoder = unsafe { nectarlink_video_aac_decoder_create(said.0.as_mut_ptr(), said.0.len()) };
            NonNull::new(decoder).map(Self).ok_or_else(|| said.error())
        }

        /// The sound of one sample with its header, its rate and channels.
        pub(super) fn decode(&mut self, bytes: &[u8]) -> Result<(Vec<i16>, u32, u16)> {
            let mut said = Said::new();
            let mut out = (Vec::new(), 0, 0);
            // SAFETY: the bytes are copied before this returns; what comes out
            // is copied before the decoder is called again.
            unsafe {
                if nectarlink_video_aac_decoder_send(
                    self.0.as_ptr(),
                    bytes.as_ptr(),
                    bytes.len(),
                    said.0.as_mut_ptr(),
                    said.0.len(),
                ) < 0
                {
                    return Err(said.error());
                }
                loop {
                    let (mut pcm, mut frames) = (std::ptr::null(), 0usize);
                    let (mut rate, mut channels) = (0, 0);
                    match nectarlink_video_aac_decoder_receive(
                        self.0.as_ptr(),
                        &mut pcm,
                        &mut frames,
                        &mut rate,
                        &mut channels,
                        said.0.as_mut_ptr(),
                        said.0.len(),
                    ) {
                        0 => return Ok(out),
                        1 if !pcm.is_null() && (1..=2).contains(&channels) && rate > 0 => {
                            let samples = frames * channels as usize;
                            out.0.extend_from_slice(std::slice::from_raw_parts(pcm, samples));
                            (out.1, out.2) = (rate as u32, channels as u16);
                        }
                        1 => {}
                        _ => return Err(said.error()),
                    }
                }
            }
        }
    }

    impl Drop for SoundDecoder {
        fn drop(&mut self) {
            // SAFETY: this is its only owner.
            unsafe { nectarlink_video_aac_decoder_destroy(self.0.as_ptr()) };
        }
    }
}

/// An app built without FFmpeg's headers has no decoders for files.
#[cfg(not(linux_ffmpeg_video))]
mod decoders {
    use std::{
        ffi::CStr,
        io::{ErrorKind, Result},
    };

    use super::*;

    pub(super) enum VideoDecoder {}

    impl VideoDecoder {
        pub(super) fn new(_: &CStr) -> Result<Self> {
            Err(ErrorKind::Unsupported.into())
        }

        pub(super) fn backend(&self) -> String {
            match *self {}
        }

        pub(super) fn next_device(&mut self) -> bool {
            match *self {}
        }

        pub(super) fn send(&mut self, _: &[u8], _: i64) -> Result<bool> {
            match *self {}
        }

        pub(super) fn receive(&mut self) -> Result<Received> {
            match *self {}
        }

        pub(super) fn flush(&mut self) {
            match *self {}
        }
    }

    pub(super) enum SoundDecoder {}

    impl SoundDecoder {
        pub(super) fn new() -> Result<Self> {
            Err(ErrorKind::Unsupported.into())
        }

        pub(super) fn decode(&mut self, _: &[u8]) -> Result<(Vec<i16>, u32, u16)> {
            match *self {}
        }
    }
}

use decoders::{SoundDecoder, VideoDecoder};

// ---- The file ----

struct PictureTrack {
    pictures: Pictures,
    decoder: VideoDecoder,
    /// The next sample to decode.
    next: usize,
    /// The decoder was told there are no more.
    ended: bool,
    /// Pictures up to here were given out before another decoder took over.
    after_us: i64,
    /// Where the last jump went: another decoder starts no earlier.
    from_us: i64,
    broken: u32,
}

struct SoundTrack {
    sound: Sound,
    decoder: SoundDecoder,
    next: usize,
    rate: u32,
    channels: u16,
}

pub(crate) struct VideoSource {
    file: VideoFile,
    duration_us: i64,
    pictures: Option<PictureTrack>,
    sound: Option<SoundTrack>,
}

impl VideoSource {
    fn open(file: VideoFile) -> Result<VideoSource, Failure> {
        // So a phone that's away isn't taken for an empty file.
        file.size()?;
        let tracks = tracks(&mut file.clone()).map_err(|e| {
            if !matches!(e, Problem::Io(_)) {
                tracing::info!(error = %e, "a video can't be opened here");
            }
            file.failure().unwrap_or(Failure::CantPlay)
        })?;
        if tracks.other_sound && tracks.sound.is_none() {
            tracing::info!("a video's sound isn't AAC: the default player may know it");
            return Err(Failure::CantPlay);
        }
        let mut source = VideoSource { file, duration_us: tracks.duration_us, pictures: None, sound: None };
        if let Some(pictures) = tracks.pictures {
            let name = match pictures.look.codec {
                Codec::H264 => c"h264",
                Codec::Hevc => c"hevc",
                Codec::Av1 => c"av1",
                Codec::Other(_) => return Err(Failure::NoDecoder),
            };
            let decoder = VideoDecoder::new(name).map_err(|e| {
                tracing::info!(error = %e, codec = ?name, "no decoder for a video");
                Failure::NoDecoder
            })?;
            tracing::info!(look = ?pictures.look, backend = decoder.backend(), "playing a phone's video");
            source.pictures = Some(PictureTrack {
                pictures,
                decoder,
                next: 0,
                ended: false,
                after_us: i64::MIN,
                from_us: 0,
                broken: 0,
            });
        }
        if let Some(sound) = tracks.sound {
            source.sound = Some(source.open_sound(sound)?);
        }
        if source.pictures.is_none() && source.sound.is_none() {
            return Err(Failure::CantPlay);
        }
        source.file.set_duration(source.duration_us as f64 / 1_000_000.0);
        Ok(source)
    }

    /// Decodes the first bit of the sound, which says what it is.
    fn open_sound(&self, sound: Sound) -> Result<SoundTrack, Failure> {
        let cant = |what: &str| {
            tracing::info!(what, "a video's sound can't be played here");
            self.file.failure().unwrap_or(Failure::CantPlay)
        };
        // More channels would lose the one with the voices.
        if !(1..=2).contains(&sound.channels()) {
            return Err(cant("channels"));
        }
        let mut decoder = SoundDecoder::new().map_err(|_| cant("decoder"))?;
        for sample in sound.samples.iter().take(8) {
            let bytes = self.sound_sample(&sound, *sample)?;
            if let Ok((pcm, rate, channels)) = decoder.decode(&bytes)
                && !pcm.is_empty()
            {
                let decoder = SoundDecoder::new().map_err(|_| cant("decoder"))?;
                return Ok(SoundTrack { sound, decoder, next: 0, rate, channels });
            }
        }
        Err(cant("nothing in it"))
    }

    fn stored(&self, sample: Sample) -> Result<Vec<u8>, Failure> {
        let mut bytes = vec![0; sample.size as usize];
        match self.file.read(sample.offset, &mut bytes)? {
            read if read == bytes.len() => Ok(bytes),
            _ => Err(Failure::CantPlay),
        }
    }

    fn sound_sample(&self, sound: &Sound, sample: Sample) -> Result<Vec<u8>, Failure> {
        let stored = self.stored(sample)?;
        let mut bytes = sound.header(stored.len()).ok_or(Failure::CantPlay)?.to_vec();
        bytes.extend(stored);
        Ok(bytes)
    }
}

impl PictureTrack {
    /// Another way to decode, from the last place it can start at.
    fn take_over(&mut self) -> Result<(), Failure> {
        if !self.decoder.next_device() {
            return Err(Failure::NoDecoder);
        }
        tracing::info!(backend = self.decoder.backend(), "a video's decoder failed; another one goes on");
        self.next = self.pictures.start_for(self.after_us.max(self.from_us));
        self.ended = false;
        Ok(())
    }

    fn failed(&mut self, e: &std::io::Error) -> Result<(), Failure> {
        tracing::debug!(error = %e, backend = self.decoder.backend(), "a sample of a video didn't decode");
        if self.decoder.backend() != "software" {
            return self.take_over();
        }
        self.broken += 1;
        if self.broken > MOST_BROKEN { Err(Failure::CantPlay) } else { Ok(()) }
    }
}

impl Source for VideoSource {
    type Picture = Picture;

    fn facts(&self) -> Facts {
        let look = self.pictures.as_ref().map(|track| track.pictures.look);
        Facts {
            duration_us: self.duration_us,
            turns: look.map_or(0, |look| look.turns),
            size: look.map(|look| (look.width, look.height)),
            sound: self.sound.as_ref().map(|track| (track.rate, track.channels)),
        }
    }

    fn picture(&mut self) -> Result<Option<(i64, Picture)>, Failure> {
        loop {
            let Some(track) = &mut self.pictures else { return Ok(None) };
            match track.decoder.receive() {
                Ok(Received::Picture(at, mut picture)) => {
                    track.broken = 0;
                    if at <= track.after_us {
                        continue;
                    }
                    track.after_us = at;
                    if picture.unnamed
                        && let Some(named) = track.pictures.look.colors
                    {
                        picture.colors = PictureColors {
                            transfer: named.transfer,
                            bt601: named.bt601,
                            bt2020: named.bt2020,
                            full_range: named.full_range || picture.colors.full_range,
                        };
                    }
                    return Ok(Some((at, picture)));
                }
                Ok(Received::End) => return Ok(None),
                Ok(Received::Hungry) if track.ended => return Ok(None),
                Ok(Received::Hungry) => {}
                Err(e) => {
                    track.failed(&e)?;
                    continue;
                }
            }
            let Some(sample) = track.pictures.samples.get(track.next).copied() else {
                track.ended = true;
                if let Err(e) = track.decoder.send(&[], 0) {
                    track.failed(&e)?;
                }
                continue;
            };
            let stored = self.stored(sample)?;
            let Some(track) = &mut self.pictures else { return Ok(None) };
            track.next += 1;
            // A picture that was dropped. Sent on, it would mean there are no more.
            if stored.is_empty() {
                continue;
            }
            let Some(bytes) = track.pictures.for_decoder(&stored, sample.key) else {
                track.failed(&std::io::ErrorKind::InvalidData.into())?;
                continue;
            };
            match track.decoder.send(&bytes, sample.at_us) {
                Ok(true) => {}
                // Not taken: after a picture came out it's sent again.
                Ok(false) => track.next -= 1,
                Err(e) => track.failed(&e)?,
            }
        }
    }

    fn sound(&mut self) -> Result<Option<(i64, Vec<i16>)>, Failure> {
        loop {
            let Some(track) = &self.sound else { return Ok(None) };
            let Some(sample) = track.sound.samples.get(track.next).copied() else { return Ok(None) };
            let bytes = self.sound_sample(&track.sound, sample)?;
            let Some(track) = &mut self.sound else { return Ok(None) };
            track.next += 1;
            // One garbled piece is a short silence.
            match track.decoder.decode(&bytes) {
                Ok((pcm, rate, channels)) if (rate, channels) == (track.rate, track.channels) => {
                    return Ok(Some((sample.at_us, pcm)));
                }
                Ok(_) => {}
                Err(e) => tracing::debug!(error = %e, "a piece of a video's sound didn't decode"),
            }
        }
    }

    fn seek(&mut self, to_us: i64) -> Result<(), Failure> {
        if let Some(track) = &mut self.pictures {
            track.decoder.flush();
            track.next = track.pictures.start_for(to_us);
            track.ended = false;
            track.after_us = i64::MIN;
            track.from_us = to_us;
        }
        if let Some(track) = &mut self.sound {
            track.next = track.sound.start_for(to_us);
            track.decoder = SoundDecoder::new().map_err(|_| Failure::CantPlay)?;
        }
        Ok(())
    }
}

// ---- The viewer ----

/// Puts pictures in the `VideoView`s of a stream.
struct Viewer {
    stream: String,
    converter: Converter,
}

impl Viewer {
    fn new(stream: String) -> Viewer {
        Viewer { stream, converter: Converter::default() }
    }
}

/// The picture as rows of BGRX, at the size it's shown.
fn converted(converter: &mut Converter, picture: &Picture) -> Option<(u32, u32, Vec<u8>)> {
    let (width, height) = fitted((picture.width as u32, picture.height as u32), LONGEST_SIDE);
    let planes = Planes {
        width: picture.width,
        height: picture.height,
        stride: picture.stride,
        luma: &picture.luma,
        chroma: &picture.chroma,
        wide: picture.wide,
    };
    let rows = converter.bgrx(&planes, picture.colors, (width as usize, height as usize))?;
    Some((width, height, rows))
}

impl Screen<Picture> for Viewer {
    fn show(&mut self, picture: &Picture) {
        if let Some((width, height, rows)) = converted(&mut self.converter, picture) {
            ffi::video_frame(&self.stream, width, height, &rows);
        }
    }
}

impl Drop for Viewer {
    fn drop(&mut self) {
        ffi::video_clear(&self.stream);
    }
}

#[cfg(all(test, linux_ffmpeg_video))]
mod tests {
    use nectarlink_desktop_logic::video_colors::to_rgb;

    use super::*;
    use crate::video_player::reader::tests::Phone;

    macro_rules! clip {
        ($name:literal) => {
            include_bytes!(concat!("../video_player/testdata/", $name)).to_vec()
        };
    }

    /// `None` on a machine whose FFmpeg has no decoder for it. CI's has them
    /// all: nothing is skipped there.
    fn open(name: &str, bytes: Vec<u8>) -> Option<VideoSource> {
        match VideoSource::open(Phone::with(bytes).file()) {
            Ok(source) => Some(source),
            Err(Failure::NoDecoder) if std::env::var_os("CI").is_none() => {
                eprintln!("{name}: this machine's FFmpeg can't decode it");
                None
            }
            Err(failure) => panic!("{name}: {failure:?}"),
        }
    }

    fn color((width, height, rows): &(u32, u32, Vec<u8>), x: f32, y: f32) -> [u8; 3] {
        let at = (y * *height as f32) as usize * *width as usize + (x * *width as f32) as usize;
        [rows[at * 4 + 2], rows[at * 4 + 1], rows[at * 4]]
    }

    fn near(got: [u8; 3], want: [u8; 3], what: &str) {
        assert!(got.iter().zip(want).all(|(a, b)| a.abs_diff(b) <= 12), "{what}: {got:?} for {want:?}");
    }

    fn all(source: &mut VideoSource) -> Vec<(i64, Picture)> {
        std::iter::from_fn(|| source.picture().unwrap()).collect()
    }

    #[test]
    fn portrait_videos_decode_in_order_with_their_sound() {
        for (name, bytes) in [
            ("h264", clip!("portrait-h264.mp4")),
            ("hevc", clip!("portrait-hevc.mp4")),
            ("an iPhone's", clip!("iphone-h264.mov")),
        ] {
            let Some(mut source) = open(name, bytes) else { continue };
            let facts = source.facts();
            assert_eq!((facts.turns, facts.size, facts.sound), (1, Some((320, 180)), Some((48_000, 2))));
            let pictures = all(&mut source);
            assert_eq!(pictures.len(), 30, "{name}");
            assert!(pictures.windows(2).all(|two| two[0].0 < two[1].0), "{name}");
            for (_, picture) in [&pictures[0], &pictures[29]] {
                let shown = converted(&mut Converter::default(), picture).unwrap();
                near(color(&shown, 0.25, 0.25), [255, 0, 0], name);
                near(color(&shown, 0.75, 0.25), [0, 128, 0], name);
                near(color(&shown, 0.25, 0.75), [0, 0, 255], name);
                near(color(&shown, 0.75, 0.75), [255, 255, 255], name);
            }
            let sound: usize = std::iter::from_fn(|| source.sound().unwrap()).map(|(_, pcm)| pcm.len()).sum();
            assert!((90_000..=102_000).contains(&sound), "{name}: {sound}");
        }
    }

    #[test]
    fn hdr_shows_as_sdr() {
        for (name, bytes, transfer, white) in [
            ("hlg", clip!("hlg-hevc.mp4"), Transfer::Hlg, 721.0),
            ("pq", clip!("pq-hevc.mp4"), Transfer::Pq, 573.0),
            ("an iPhone's", clip!("iphone-hlg.mov"), Transfer::Hlg, 721.0),
        ] {
            let Some(mut source) = open(name, bytes) else { continue };
            let (_, picture) = source.picture().unwrap().unwrap();
            assert_eq!(
                (picture.colors.transfer, picture.colors.bt2020, picture.wide),
                (transfer, true, true)
            );
            let shown = converted(&mut Converter::default(), &picture).unwrap();
            for (x, code) in [(0.125, 64.0), (0.375, 397.0), (0.625, white), (0.875, 940.0)] {
                let want = to_rgb(code, 512.0, 512.0, picture.colors).map(|v| (v * 255.0).round() as u8);
                near(color(&shown, x, 0.5), want, name);
            }
        }
    }

    #[test]
    fn it_goes_to_another_place_and_back_after_the_end() {
        let Some(mut source) = open("h264", clip!("portrait-h264.mp4")) else { return };
        for to in [700_000, 0, 400_000] {
            source.seek(to).unwrap();
            let (at, _) = source.picture().unwrap().unwrap();
            assert!(at <= to && to - at < 400_000, "asked for {to}, got {at}");
            let (at, _) = source.sound().unwrap().unwrap();
            assert!(at <= to, "sound from {at} for {to}");
        }
        assert!(!all(&mut source).is_empty());
        source.seek(0).unwrap();
        assert_eq!(source.picture().unwrap().unwrap().0, 0);
    }

    #[test]
    fn files_that_arent_videos_or_are_garbled_end_well() {
        let whole = clip!("portrait-h264.mp4");
        for bytes in [vec![7; 5000], whole[..whole.len() / 2].to_vec(), Vec::new()] {
            let failure = VideoSource::open(Phone::with(bytes).file()).err();
            assert_eq!(failure, Some(Failure::CantPlay));
        }
        // Pictures and sound full of noise: whatever comes, it comes to an end.
        let mut noise = whole.clone();
        let index = noise.windows(4).position(|four| four == b"moov").unwrap();
        for (i, byte) in noise[100..index - 8].iter_mut().enumerate() {
            *byte = ((i * 7919) >> 3) as u8;
        }
        if let Ok(mut source) = VideoSource::open(Phone::with(noise).file()) {
            for _ in 0..200 {
                if !matches!(source.picture(), Ok(Some(_))) {
                    break;
                }
            }
        }
    }

    #[test]
    fn a_phone_that_went_away_isnt_taken_for_a_broken_file() {
        let phone = Phone::with(clip!("portrait-h264.mp4"));
        *phone.fails.lock().unwrap() = Some(Failure::Away);
        assert_eq!(VideoSource::open(phone.file()).err(), Some(Failure::Away));
    }
}
