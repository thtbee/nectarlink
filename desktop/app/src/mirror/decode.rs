// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use std::sync::Weak;

use nectarlink_desktop_logic::{
    decode_place::{make, touches_card},
    decoder_watch::Watch,
};

use super::*;
use crate::decoder_hangs::{self, cards_decode};

/// Where the core puts a phone's video (or the screen's sound, from a
/// stream of its own): only for mirrorings this PC asked for.
pub fn sink(device: &DeviceId, session: u32) -> Option<Arc<dyn MirrorSink>> {
    let window = Window { device: *device, session };
    matches!(phase(&window), Some(Phase::Asking | Phase::Showing))
        .then(|| Arc::new(Sink::new(window)) as Arc<dyn MirrorSink>)
        // No window: phone screen as webcam, if it was asked for.
        .or_else(|| if session == MIRROR_SCREEN { crate::webcam::mirror_sink(device) } else { None })
        // No window: the phone's sound on its own, if it was asked for.
        .or_else(|| if session == MIRROR_SCREEN { crate::phone_sound::sink(device) } else { None })
}

pub(super) enum Item {
    Config(MirrorConfig),
    Packet { keyframe: bool, time_us: u64, data: Vec<u8>, sequence: usize, received: Instant },
    Ended,
}

/// Hands the core's packets to the decoder thread, or its sound to the
/// player; each starts with its stream's first packet (the format).
pub(super) struct Sink {
    pub(super) window: Window,
    /// Another PC's screen: its sound doesn't go by the phones' switches.
    pc: bool,
    video: Arc<Slot>,
    pub(super) sound: Mutex<Option<Player>>,
}

/// Asks the phone for a keyframe, at most every 500 ms per window: a
/// decoder that's behind would otherwise ask on every dropped frame.
fn ask_keyframe(window: Window) {
    static ASKED: Mutex<Option<HashMap<Window, std::time::Instant>>> = Mutex::new(None);
    {
        let mut asked = ASKED.lock().unwrap_or_else(|e| e.into_inner());
        let asked = asked.get_or_insert_with(HashMap::new);
        if asked.get(&window).is_some_and(|at| at.elapsed() < Duration::from_millis(500)) {
            return;
        }
        asked.insert(window, std::time::Instant::now());
    }
    if let Some(node) = core_host::node() {
        core_host::spawn(async move { node.mirror_keyframe(window.device, window.session).await });
    }
}

/// Set when the app quits: decoder threads end instead of waiting for packets.
static STOPPING: AtomicBool = AtomicBool::new(false);
/// The decoder threads, so quitting can wait for them.
static DECODERS: Mutex<Vec<std::thread::JoinHandle<()>>> = Mutex::new(Vec::new());
/// How often an idle decoder looks at [`STOPPING`].
pub(super) const STOP_CHECK: Duration = Duration::from_millis(100);
/// How long quitting waits for a decoder in the middle of a picture.
const STOP_WAIT: Duration = Duration::from_secs(2);

/// Ends every decoder thread and waits for it. Call before the core and Qt go
/// away: a decoder still running while the process exits used the GPU driver
/// after it was unloaded, and the app crashed on quit (Linux, an app window open).
pub fn stop_decoders() {
    STOPPING.store(true, Ordering::Release);
    decoder_hangs::stop();
    let threads = std::mem::take(&mut *DECODERS.lock().unwrap_or_else(|e| e.into_inner()));
    let left = join_by(threads, Instant::now() + STOP_WAIT);
    if left > 0 {
        tracing::warn!(left, "mirror decoders still busy at quit");
    }
}

/// Joins the threads that finish before `deadline`; returns how many didn't.
pub(crate) fn join_by(threads: Vec<std::thread::JoinHandle<()>>, deadline: Instant) -> usize {
    let mut left = 0;
    for thread in threads {
        while !thread.is_finished() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        if thread.is_finished() {
            let _ = thread.join();
        } else {
            left += 1;
        }
    }
    left
}

/// The next item for a decoder, or `None` once the stream ends or the app quits.
pub(super) fn next_item(items: &Receiver<Item>, stopping: &AtomicBool) -> Option<Item> {
    loop {
        if stopping.load(Ordering::Acquire) {
            return None;
        }
        match items.recv_timeout(STOP_CHECK) {
            Ok(item) => return Some(item),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return None,
        }
    }
}

/// The decoder thread's end of a sink.
pub(super) struct Video {
    pub(super) queue: SyncSender<Item>,
    /// Packets waiting for the decoder.
    pub(super) waiting: Arc<AtomicUsize>,
    pub(super) sequence: AtomicUsize,
    watch: Arc<Watch>,
    /// The stream's format, for a decoder that takes over.
    config: MirrorConfig,
    slot: Weak<Slot>,
}

/// A stream's decoder: the stream and who looks for hangs both get at it.
type Slot = Mutex<Option<Video>>;

impl Sink {
    pub(super) fn new(window: Window) -> Sink {
        Sink { window, pc: pc::shows(&window), video: Arc::default(), sound: Mutex::new(None) }
    }
}

impl Video {
    /// Starts the decoder thread for a stream of the format `config`, to go
    /// into `slot`.
    fn start(slot: Weak<Slot>, window: Window, config: MirrorConfig) -> Video {
        let (queue, items) = sync_channel(BACKLOG);
        let waiting = Arc::new(AtomicUsize::new(0));
        let counter = waiting.clone();
        let stream = slot.clone();
        let watch = Arc::new(Watch::new(move |watch| hung(&stream, window, watch)));
        let watched = watch.clone();
        let (codec, size) = (config.codec.clone(), (config.width, config.height));
        let video = Video { queue, waiting, sequence: AtomicUsize::new(0), watch, config, slot };
        if STOPPING.load(Ordering::Acquire) {
            return video;
        }
        decoder_hangs::look_after(&video.watch);
        let number = newest_decoder(window, |newest| {
            *newest += 1;
            *newest
        });
        let started = std::thread::Builder::new().name("mirror-decoder".into()).spawn(move || {
            decode(window, &codec, size, &items, &counter, &watched);
            // Another PC's screen changes streams without a stop: the newer
            // one's pictures stay.
            if newest_decoder(window, |newest| *newest) == number && !pc::is_changing(&window) {
                finished(window);
            }
        });
        match started {
            Ok(thread) => {
                let mut threads = DECODERS.lock().unwrap_or_else(|e| e.into_inner());
                threads.retain(|t| !t.is_finished());
                threads.push(thread);
            }
            Err(e) => tracing::error!(error = %e, "can't start the video decoder"),
        }
        video
    }

    /// Puts another decoder in place of one that hangs; whether it did. The
    /// thread that hangs is left to itself. After one on the processor, which had
    /// a minute to go on, or one made while the cards were off, there's nothing
    /// left to try.
    fn unhang(&mut self, window: Window) -> bool {
        if !self.watch.hangs() {
            return false;
        }
        self.watch.leave();
        if self.watch.another_may_help() {
            *self = Video::start(self.slot.clone(), window, self.config.clone());
            let _ = self.queue.try_send(Item::Config(self.config.clone()));
            // A still screen may send nothing by itself.
            ask_keyframe(window);
        } else {
            give_up(window, &self.config.codec);
            // Nobody takes packets any more.
            self.queue = sync_channel(1).0;
            self.watch = Arc::default();
        }
        true
    }

    /// Tells the decoder the stream's format. That matters: it waits for room
    /// rather than drop it, but not for a decoder that hangs.
    fn configure(&mut self, window: Window, config: MirrorConfig) {
        self.config = config.clone();
        let mut item = Item::Config(config);
        while let Err(TrySendError::Full(back)) = self.queue.try_send(item) {
            if self.unhang(window) {
                return;
            }
            item = back;
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

/// A decoder thread for `window` hangs, as `watch` says. Its stream gets another
/// decoder, or it's just left if the stream ended before that.
fn hung(slot: &Weak<Slot>, window: Window, watch: &Watch) {
    let slot = slot.upgrade();
    let mut video = match slot.as_ref().map(|slot| slot.try_lock()) {
        Some(Ok(video)) => Some(video),
        // The stream is at it, and sees the hang itself; or the next look does.
        Some(Err(_)) => return,
        None => None,
    };
    match video.as_mut().and_then(|video| (**video).as_mut()) {
        Some(video) if std::ptr::eq(&*video.watch, watch) => {
            video.unhang(window);
        }
        _ => watch.leave(),
    }
}

/// The number of `window`'s newest decoder thread.
fn newest_decoder(window: Window, f: impl FnOnce(&mut u64) -> u64) -> u64 {
    static NEWEST: Mutex<Option<HashMap<Window, u64>>> = Mutex::new(None);
    f(NEWEST.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default().entry(window).or_default())
}

/// `window`'s last decoder is done: nothing of its pictures stays.
fn finished(window: Window) {
    if window.session == MIRROR_SCREEN {
        crate::webcam::on_mirror_stream_ended(window.device);
    }
    clear_window_buffers(&window);
    ffi::video_clear(&window.key());
}

/// How long to wait for the window to finish copying the last picture before
/// showing a new one. With more packets queued, a newer picture replaces it
/// soon, so it isn't worth waiting for; the last one queued may be all a still
/// screen sends, so it waits a little rather than leave the window behind.
#[cfg_attr(not(windows), allow(dead_code))]
pub(super) fn publish_wait_ms(waiting: usize) -> u32 {
    if waiting == 0 { 8 } else { 0 }
}

impl Sink {
    fn keyframe_please(&self) {
        ask_keyframe(self.window);
    }
}

impl MirrorSink for Sink {
    fn config(&self, config: MirrorConfig) {
        if self.pc {
            pc::streams(&self.window, config.display);
        }
        // A picture is coming: this quality works on this phone.
        if self.window.session == MIRROR_SCREEN {
            set_unproven(self.window.device, false);
        }
        tracing::info!(
            width = config.width,
            height = config.height,
            session = self.window.session,
            "mirror stream size"
        );
        let previous_size = LAST_CONFIG
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get_or_insert_with(HashMap::new)
            .insert(self.window, (config.width, config.height));
        let codec = VideoCodec::from_name(&config.codec);
        let previous = LAST_CODEC
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get_or_insert_with(HashMap::new)
            .insert(self.window, codec);
        if previous.is_some_and(|c| c != codec)
            && let Some(sps) = LAST_SPS_PPS.lock().unwrap_or_else(|e| e.into_inner()).as_mut()
        {
            sps.remove(&self.window);
        }
        // A file holds one size and codec: the recording goes on in another
        // one when the phone turned, the window resized or the stream started over.
        with_recording(&self.window, |r| {
            if previous_size.is_none() {
                r.new_stream();
            }
            r.set_format(config.width, config.height, codec);
        });
        if !can_record(codec) {
            stop_recording(self.window);
        }
        let mut video = self.video.lock().unwrap_or_else(|e| e.into_inner());
        video
            .get_or_insert_with(|| Video::start(Arc::downgrade(&self.video), self.window, config.clone()))
            .configure(self.window, config);
    }

    fn packet(&self, keyframe: bool, time_us: u64, data: Vec<u8>) {
        let mut parameter_sets = Vec::new();
        if keyframe {
            let codec = codec_of(&self.window);
            let mut sps_map = LAST_SPS_PPS.lock().unwrap_or_else(|e| e.into_inner());
            let entry = sps_map.get_or_insert_with(HashMap::new).entry(self.window).or_default();
            parameter_sets.clone_from(entry);
            merge_sps_pps(codec, entry, &data);
            if *entry != parameter_sets {
                // How the phone's encoder set the stream up (its size, blocks and
                // tiles), for a picture that decodes without errors and still
                // looks broken (#1560). Nothing of what's on the screen.
                tracing::info!(session = self.window.session, format = %hex(entry), "mirror stream parameters");
            }
            parameter_sets.clone_from(entry);
        }
        if with_recording(&self.window, |r| r.picture(keyframe, &parameter_sets, time_us, &data))
            == Some(false)
        {
            self.keyframe_please();
        }
        let mut video = self.video.lock().unwrap_or_else(|e| e.into_inner());
        let Some(video) = video.as_mut() else { return };
        video.unhang(self.window);
        let sequence = video.sequence.fetch_add(1, Ordering::Relaxed);
        // Count before publishing: the decoder can receive immediately.
        video.waiting.fetch_add(1, Ordering::AcqRel);
        match video.queue.try_send(Item::Packet {
            keyframe,
            time_us,
            data,
            sequence,
            received: Instant::now(),
        }) {
            Ok(()) => {}
            Err(TrySendError::Disconnected(_)) => {
                video.waiting.fetch_sub(1, Ordering::AcqRel);
            }
            // The decoder is behind; it starts over at the next keyframe.
            Err(TrySendError::Full(_)) => {
                video.waiting.fetch_sub(1, Ordering::AcqRel);
                if !video.watch.is_slow() {
                    self.keyframe_please();
                }
            }
        }
    }

    fn ended(&self) {
        // A window waiting for its stream to start over (another size or
        // quality) goes on being recorded.
        if !matches!(phase(&self.window), Some(Phase::Asking)) && !pc::is_changing(&self.window) {
            stop_recording(self.window);
        }
        let Some(video) = self.video.lock().unwrap_or_else(|e| e.into_inner()).take() else { return };
        // With no room for it, the decoder ends once it has done what's queued.
        let _ = video.queue.try_send(Item::Ended);
        // One that only seems busy is still looked after.
        if video.watch.hangs() {
            // It doesn't get to that.
            video.watch.leave();
            if !pc::is_changing(&self.window) {
                finished(self.window);
            }
        }
    }

    fn audio_config(&self, config: MirrorAudioConfig) {
        LAST_AUDIO_CONFIG
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get_or_insert_with(HashMap::new)
            .insert(self.window.device, (config.rate, config.channels));
        if self.window.session == MIRROR_SCREEN {
            with_recording(&self.window, |r| r.set_audio(config.rate, config.channels));
        }
        let mut sound = self.sound.lock().unwrap_or_else(|e| e.into_inner());
        // A new format: a new player (the old one ends when dropped).
        *sound = match Player::start(config.rate, u16::from(config.channels)) {
            Ok(player) => Some(player),
            Err(e) => {
                tracing::warn!(error = %e, "can't play the phone's sound");
                None
            }
        };
        if self.pc {
            return;
        }
        set_sound(self.window.device, sound.is_some());
        if sound.is_some() {
            crate::phone_sound::tell_phone(self.window.device);
        }
    }

    fn audio(&self, time_us: u64, mut data: Vec<u8>) {
        // Another PC's sound is off until it's asked for here, whatever that PC sends.
        if self.pc && !super::pc::plays_sound(&self.window.device) {
            return;
        }
        if self.window.session == MIRROR_SCREEN {
            with_recording(&self.window, |r| r.sound(time_us, &data));
        }
        if !self.pc {
            if muted() {
                return;
            }
            // After the recording, which keeps the phone's own level.
            crate::phone_sound::apply_volume(&mut data);
        }
        if let Some(player) = self.sound.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            crate::pc_mute::playing_here(&data);
            player.push(data);
        }
    }

    fn audio_ended(&self) {
        self.sound.lock().unwrap_or_else(|e| e.into_inner()).take();
        if !self.pc {
            set_sound(self.window.device, false);
        }
    }
}

/// Bytes as hex digits, for the log.
fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Why a phone's video in `codec` can't be shown, for the person.
pub(crate) fn cant_decode(codec: &str) -> String {
    // Windows N editions have no decoder until the Media Feature Pack is added (#883).
    #[cfg(windows)]
    if !crate::platform::h264::media_foundation_available() {
        return tr!(
            "Mirror",
            "Showing the phone's video needs Windows' Media Feature Pack. Add it in Settings › System › Optional features."
        );
    }
    match codec {
        "h264" => tr!("Mirror", "This PC can't decode the phone's video."),
        "h265" => tr!("Mirror", "This PC can't decode %1 video.", "H.265"),
        other => tr!("Mirror", "This PC can't decode %1 video.", other.to_uppercase()),
    }
}

/// This PC can't show `window`'s video: says so, and the device stops sending
/// it (and its sound) for nothing.
fn give_up(window: Window, codec: &str) {
    let reason = cant_decode(codec);
    // The stream's end, which follows, has no reason of its own.
    state(|s| s.end_reasons.insert(window, reason.clone()));
    set_phase(window, Phase::Ended(Some(reason)));
    if let Some(node) = core_host::node() {
        let run = run_of(&window);
        core_host::spawn(async move { node.mirror_stop_run(window.device, window.session, run).await });
    }
}

/// A decoder for `stream`'s pictures, on the GPU when the PC has one (falling
/// back to software on its own). On Windows, on the card that draws them. On
/// the processor without `cards`, if it has a decoder.
pub(crate) fn new_decoder(
    codec: &str,
    stream: &str,
    size: (u32, u32),
    cards: bool,
    watch: &Watch,
) -> Result<Decoder, String> {
    let on_card = || {
        watch.makes_decoder(true);
        #[cfg(windows)]
        let made = Decoder::for_stream(codec, stream, size);
        #[cfg(not(windows))]
        let made = {
            let _ = (stream, size);
            Decoder::new_gpu(codec)
        };
        made.map_err(|e| e.to_string())
    };
    make(cards, on_card, || Decoder::new_for_codec(codec).map_err(|e| e.to_string()))
}

/// After `decoder` failed: another card or the processor, which may take a
/// while. It needs a keyframe then.
pub(crate) fn recover(decoder: &mut Decoder, watch: &Watch) {
    let cards = cards_decode();
    watch.makes_decoder(touches_card(cards, decoder.gpu_known()));
    if decoder.recover(cards) {
        watch.last_try(!cards);
    }
}

/// The decoder thread: decodes everything (later pictures depend on
/// earlier ones), shows the newest picture of each batch.
pub(super) fn decode(
    window: Window,
    codec: &str,
    first_size: (u32, u32),
    items: &Receiver<Item>,
    waiting: &AtomicUsize,
    watch: &Watch,
) {
    let stream = window.key();
    // On the GPU, so big phone screens and several app windows stay smooth. In
    // the first config's codec, so an H.265 stream doesn't start an H.264
    // decoder only to replace it at once.
    let cards = cards_decode();
    watch.last_try(!cards);
    let starting = watch.starting(cards);
    let made = new_decoder(codec, &stream, first_size, cards, watch);
    drop(starting);
    if watch.was_left() {
        return;
    }
    let mut decoder = match made {
        Ok(decoder) => decoder,
        Err(e) => {
            tracing::error!(error = %e, %codec, "no decoder for codec");
            give_up(window, codec);
            return;
        }
    };
    // No `gpu` on macOS yet: VideoToolbox starts at the first picture and logs it then (#1156).
    tracing::info!(gpu = decoder.gpu_known(), codec = decoder.codec(), "mirror decoder ready");
    let keyframe_please = || ask_keyframe(window);
    let mut size = (0, 0);
    #[cfg(windows)]
    let mut gpu_publisher = crate::platform::gpu_video::GpuVideoPublisher::new();
    #[cfg(windows)]
    let mut gpu_off = GpuOff::default();
    #[cfg(windows)]
    let mut last_saved_epoch = 0u64;
    // After a gap, pictures are garbage until the next keyframe.
    let mut gate = DecodeGate::new();
    let mut stats = Stats::new();
    let mut last_shown = Instant::now();
    while let Some(item) = next_item(items, &STOPPING) {
        if watch.was_left() {
            return;
        }
        let cards = cards_decode();
        if cards {
            watch.last_try(false);
        }
        let _doing = match item {
            // That can take another decoder.
            Item::Config(_) => watch.starting(touches_card(cards, decoder.gpu_known())),
            // A Mac's says only later whether it's on the GPU.
            _ => watch.doing(touches_card(false, decoder.gpu_known())),
        };
        match item {
            Item::Config(config) => {
                if decoder.codec() != config.codec {
                    let next = (config.width, config.height);
                    match new_decoder(&config.codec, &stream, next, cards, watch) {
                        Ok(next) => {
                            decoder = next;
                            watch.last_try(!cards);
                            #[cfg(windows)]
                            {
                                gpu_off = GpuOff::default();
                            }
                            tracing::info!(
                                gpu = decoder.gpu_known(),
                                codec = decoder.codec(),
                                "mirror decoder ready"
                            );
                        }
                        Err(e) => {
                            tracing::error!(error = %e, codec = %config.codec, "no decoder for codec");
                            give_up(window, &config.codec);
                            return;
                        }
                    }
                } else if size != (0, 0) && size != (config.width, config.height) {
                    decoder.flush();
                }
                size = (config.width, config.height);
                gate.reset();
                // Another size can belong on another card.
                #[cfg(windows)]
                if cards {
                    match decoder.follow(&stream, size) {
                        Ok(true) => gpu_off = GpuOff::default(),
                        Ok(false) => {}
                        Err(error) => {
                            tracing::warn!(%error, "no decoder for the new size; keeping the old one");
                        }
                    }
                }
            }
            Item::Packet { keyframe, time_us, data, sequence, received } => {
                waiting.fetch_sub(1, Ordering::AcqRel);
                // The window drew for the first time, or went to another card.
                #[cfg(windows)]
                if cards && decoder.window_moved(&stream) {
                    watch.makes_decoder(true);
                    match decoder.follow(&stream, size) {
                        Ok(true) => {
                            tracing::info!(gpu = decoder.on_gpu(), "decoding moved with the window");
                            gate.reset();
                        }
                        Ok(false) => {}
                        Err(error) => tracing::warn!(%error, "can't decode where the window is drawn"),
                    }
                    // What the window couldn't show before may work now.
                    if gpu_off.is_off() {
                        gpu_publisher = crate::platform::gpu_video::GpuVideoPublisher::new();
                        gpu_off = GpuOff::default();
                    }
                }
                let age = received.elapsed();
                stats.queue_age(age);
                let (accept, reset) = gate.packet(sequence, keyframe);
                if reset {
                    decoder.flush();
                    keyframe_please();
                }
                if !accept {
                    keyframe_please();
                    stats.skipped(window);
                    continue;
                }
                let started = Instant::now();
                #[cfg(windows)]
                let decoded_frames = decoder.decode_frames(&data, time_us);
                #[cfg(not(windows))]
                let decoded_frames = decoder.decode(&data, time_us);
                if watch.was_left() {
                    return;
                }
                let frames = match decoded_frames {
                    Ok(frames) => frames,
                    Err(e) => {
                        tracing::debug!(error = %e, "a video packet didn't decode");
                        recover(&mut decoder, watch);
                        decoder.flush();
                        gate.reset();
                        keyframe_please();
                        // Counted, so a picture that froze on them says so (#1113).
                        stats.failed(window);
                        continue;
                    }
                };
                let decoded = started.elapsed();
                // Decode every contiguous packet to preserve references. Only
                // convert the newest available picture, unless none has been
                // shown for a while. Always show the last queued picture even
                // if it is old: a static screen may not send another one.
                // Recheck after decoding: more packets may have arrived.
                let show = should_show_frame(waiting.load(Ordering::Acquire), last_shown.elapsed());
                if let (Some(frame), true) = (frames.last(), show) {
                    last_shown = Instant::now();
                    let converted = Instant::now();
                    let (w, h) = if size.0 > 0 { size } else { (frame.width, frame.height) };
                    let (src_w, src_h) = (w.min(frame.width), h.min(frame.height));
                    #[cfg(windows)]
                    if gpu_off.again(Instant::now()) {
                        // A driver that restarted: from scratch, on the device
                        // the decoder uses now.
                        gpu_publisher = crate::platform::gpu_video::GpuVideoPublisher::new();
                    }
                    #[cfg(windows)]
                    let gpu_published = if !gpu_off.is_off()
                        && decoder.shares_with_window()
                        && src_w > 0
                        && src_h > 0
                    {
                        match frame.gpu_surface() {
                            Ok(Some((texture, index))) => {
                                let (dst_w, dst_h) = if w > 0 && h > 0 { (w, h) } else { (src_w, src_h) };
                                gpu_publisher
                                    .set_mutex_wait(publish_wait_ms(waiting.load(Ordering::Acquire)));
                                let published = gpu_publisher.publish(
                                    &texture,
                                    index,
                                    src_w,
                                    src_h,
                                    dst_w,
                                    dst_h,
                                    frame.colors.bt601,
                                    frame.colors.full_range,
                                );
                                // Another decoder shows newer pictures by now.
                                if watch.was_left() {
                                    return;
                                }
                                match published {
                                    Ok(Some(published)) => {
                                        if ffi::video_gpu_frame(
                                            &stream,
                                            published.width,
                                            published.height,
                                            published.epoch,
                                            published.handle,
                                        ) {
                                            if published.epoch != last_saved_epoch {
                                                if let Some(target) = gpu_publisher.screenshot_target() {
                                                    save_latest_gpu_frame(window, target);
                                                }
                                                last_saved_epoch = published.epoch;
                                            }
                                            true
                                        } else {
                                            tracing::info!(
                                                "GPU video presentation unavailable; falling back to CPU frames"
                                            );
                                            gpu_off = GpuOff::ForGood;
                                            false
                                        }
                                    }
                                    Ok(None) => true,
                                    Err(error) => {
                                        tracing::warn!(
                                            %error,
                                            "GPU video conversion unavailable; falling back to CPU frames"
                                        );
                                        gpu_off = GpuOff::Until(Instant::now() + GPU_RETRY);
                                        false
                                    }
                                }
                            }
                            Ok(None) => false,
                            Err(error) => {
                                tracing::warn!(%error, "GPU surface unavailable; falling back to CPU frames");
                                false
                            }
                        }
                    } else {
                        false
                    };
                    #[cfg(not(windows))]
                    let gpu_published = false;

                    if gpu_published {
                        #[cfg(windows)]
                        if window.session == MIRROR_SCREEN
                            && crate::webcam::wants_mirror_frames(window.device)
                        {
                            let read = decoder.read_frame(frame);
                            if watch.was_left() {
                                return;
                            }
                            let cpu_picture = match read {
                                Ok(picture) => picture,
                                Err(error) => {
                                    tracing::warn!(%error, "mirror frame readback for the webcam failed");
                                    recover(&mut decoder, watch);
                                    gate.reset();
                                    keyframe_please();
                                    continue;
                                }
                            };
                            let bgrx = to_bgrx(&cpu_picture, w, h);
                            let tap_fps = crate::settings::mirror_fps().min(60);
                            crate::webcam::feed_mirror_frame(
                                window.device,
                                src_w,
                                src_h,
                                tap_fps,
                                time_us,
                                &bgrx,
                            );
                        }
                        stats.shown(window, decoded, converted.elapsed());
                    } else {
                        #[cfg(windows)]
                        let read = decoder.read_frame(frame);
                        if watch.was_left() {
                            return;
                        }
                        #[cfg(windows)]
                        let cpu_picture = match read {
                            Ok(picture) => picture,
                            Err(error) => {
                                tracing::warn!(%error, "mirror frame readback failed");
                                recover(&mut decoder, watch);
                                decoder.flush();
                                gate.reset();
                                keyframe_please();
                                continue;
                            }
                        };
                        #[cfg(windows)]
                        let picture = &cpu_picture;
                        #[cfg(not(windows))]
                        let picture = frame;
                        let bgrx = to_bgrx(picture, w, h);
                        if watch.was_left() {
                            return;
                        }
                        let tap_webcam = window.session == MIRROR_SCREEN
                            && crate::webcam::wants_mirror_frames(window.device);
                        let tap_fps = if tap_webcam { crate::settings::mirror_fps().min(60) } else { 30 };
                        if (src_w, src_h) == (w, h) || src_w == 0 || src_h == 0 {
                            if tap_webcam {
                                crate::webcam::feed_mirror_frame(
                                    window.device,
                                    src_w,
                                    src_h,
                                    tap_fps,
                                    time_us,
                                    &bgrx,
                                );
                            }
                            ffi::video_frame(&stream, src_w, src_h, &bgrx);
                            save_latest_frame(window, src_w, src_h, bgrx);
                        } else {
                            let scaled = scale_bgrx(&bgrx, src_w, src_h, w, h);
                            if tap_webcam {
                                crate::webcam::feed_mirror_frame(
                                    window.device,
                                    w,
                                    h,
                                    tap_fps,
                                    time_us,
                                    &scaled,
                                );
                            }
                            ffi::video_frame(&stream, w, h, &scaled);
                            save_latest_frame(window, w, h, scaled);
                        }
                        #[cfg(windows)]
                        {
                            last_saved_epoch = 0;
                        }
                        stats.shown(window, decoded, converted.elapsed());
                    }
                } else {
                    stats.skipped(window);
                }
            }
            Item::Ended => break,
        }
    }
}

/// How long after the GPU failed to hand over a picture it's tried again. In
/// between, the pictures go through the CPU, which is slow for large ones.
#[cfg(windows)]
const GPU_RETRY: Duration = Duration::from_secs(10);

/// Whether a window's pictures stay off the GPU path.
#[cfg(any(windows, test))]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum GpuOff {
    #[default]
    On,
    /// It failed: a driver that restarted, for one.
    Until(Instant),
    /// This window can't show such pictures.
    ForGood,
}

#[cfg(any(windows, test))]
impl GpuOff {
    pub(super) fn is_off(self) -> bool {
        self != GpuOff::On
    }

    /// Turns it back on once its time is up; whether it just did.
    pub(super) fn again(&mut self, now: Instant) -> bool {
        let due = matches!(self, GpuOff::Until(at) if now >= *at);
        if due {
            *self = GpuOff::On;
        }
        due
    }
}

pub(crate) fn should_show_frame(queued: usize, since_shown: Duration) -> bool {
    queued == 0 || since_shown >= SHOW_AT_LEAST_EVERY
}

/// A lost packet breaks the reference chain; age alone does not. Resume at
/// a keyframe after a sequence gap, but keep decoding contiguous old packets
/// so that skipping their conversion can catch us up.
pub(crate) struct DecodeGate {
    pub(super) next: Option<usize>,
    needs_keyframe: bool,
}

impl DecodeGate {
    pub(crate) fn new() -> Self {
        Self { next: None, needs_keyframe: true }
    }

    pub(crate) fn reset(&mut self) {
        self.next = None;
        self.needs_keyframe = true;
    }

    pub(crate) fn packet(&mut self, sequence: usize, keyframe: bool) -> (bool, bool) {
        let gap = self.next.is_some_and(|next| next != sequence);
        self.next = Some(sequence.wrapping_add(1));
        let reset = gap && !self.needs_keyframe;
        self.needs_keyframe |= gap;
        if self.needs_keyframe && !keyframe {
            return (false, reset);
        }
        self.needs_keyframe = false;
        (true, reset)
    }
}

fn scale_bgrx(src: &[u8], src_w: u32, src_h: u32, dst_w: u32, dst_h: u32) -> Vec<u8> {
    let mut dst = vec![0u8; (dst_w * dst_h * 4) as usize];
    for y in 0..dst_h {
        let sy = ((u64::from(y) * u64::from(src_h)) / u64::from(dst_h)) as usize;
        let src_row = &src[sy * (src_w as usize * 4)..(sy + 1) * (src_w as usize * 4)];
        let dst_row = &mut dst[(y as usize) * (dst_w as usize * 4)..(y as usize + 1) * (dst_w as usize * 4)];
        for x in 0..dst_w as usize {
            let sx = ((x as u64 * u64::from(src_w)) / u64::from(dst_w)) as usize;
            dst_row[x * 4..x * 4 + 4].copy_from_slice(&src_row[sx * 4..sx * 4 + 4]);
        }
    }
    dst
}

/// Decode and conversion times, logged now and then.
pub(super) struct Stats {
    pub(super) since: Instant,
    pub(super) shown: u32,
    pub(super) skipped: u32,
    /// Packets the decoder refused.
    pub(super) failed: u32,
    pub(super) decode: Duration,
    convert: Duration,
    queue_max: Duration,
    /// The same, over a shorter stretch, for Adaptive quality.
    adapt: adaptive::Window,
}

impl Stats {
    pub(super) fn new() -> Stats {
        Stats {
            since: Instant::now(),
            shown: 0,
            skipped: 0,
            failed: 0,
            decode: Duration::ZERO,
            convert: Duration::ZERO,
            queue_max: Duration::ZERO,
            adapt: adaptive::Window::new(),
        }
    }

    /// Feeds Adaptive quality, and logs now and then.
    pub(super) fn tick(&mut self, window: Window) {
        if let Some(verdict) = self.adapt.verdict() {
            adaptive::report(window, verdict);
        }
        self.maybe_log();
    }

    fn queue_age(&mut self, age: Duration) {
        self.queue_max = self.queue_max.max(age);
    }

    pub(super) fn shown(&mut self, window: Window, decode: Duration, convert: Duration) {
        self.shown += 1;
        self.decode += decode;
        self.convert += convert;
        self.adapt.shown(decode + convert);
        self.tick(window);
    }

    pub(super) fn skipped(&mut self, window: Window) {
        self.skipped += 1;
        self.adapt.skipped();
        self.tick(window);
    }

    /// A packet the decoder refused: counted, not fed to Adaptive quality,
    /// which goes by what's shown and skipped.
    pub(super) fn failed(&mut self, window: Window) {
        self.failed += 1;
        self.tick(window);
    }

    fn maybe_log(&mut self) {
        let elapsed = self.since.elapsed();
        if elapsed < STATS_EVERY {
            return;
        }
        if self.shown == 0 {
            // Decoding but showing nothing: say so rather than go quiet.
            if self.skipped > 0 || self.failed > 0 {
                tracing::warn!(skipped = self.skipped, failed = self.failed, "mirroring: no picture shown");
            }
            self.restart_log();
            return;
        }
        tracing::info!(
            fps = format!("{:.1}", f64::from(self.shown) / elapsed.as_secs_f64()),
            skipped = self.skipped,
            failed = self.failed,
            decode_ms = format!("{:.1}", self.decode.as_secs_f64() * 1000.0 / f64::from(self.shown)),
            convert_ms = format!("{:.1}", self.convert.as_secs_f64() * 1000.0 / f64::from(self.shown)),
            queue_max_ms = self.queue_max.as_millis(),
            "mirroring"
        );
        self.restart_log();
    }

    /// Starts the next logging stretch; Adaptive's runs on its own.
    fn restart_log(&mut self) {
        let adapt = std::mem::replace(&mut self.adapt, adaptive::Window::new());
        *self = Stats { adapt, ..Stats::new() };
    }
}

#[cfg(test)]
mod tests {
    use nectarlink_desktop_logic::decoder_watch::{Hangs, LOOK_EVERY};

    use super::*;

    fn config(width: u32) -> MirrorConfig {
        MirrorConfig { codec: "h264".into(), width, height: 1920, session: 1822, display: None }
    }

    /// A new format waited for room in the queue, for ever with a decoder that
    /// hangs, and the core's thread with it (#1822).
    #[test]
    fn a_decoder_that_hangs_holds_nobody_up() {
        let (done, finished) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let window = Window { device: DeviceId([22; 32]), session: 1822 };
            // Its queue is full, and it's at something for longer than it may.
            let (queue, _items) = sync_channel(1);
            queue.try_send(Item::Ended).unwrap();
            let watch = Arc::new(Watch::default());
            let mut hangs = Hangs::new();
            hangs.add(&watch);
            let _doing = watch.doing(true);
            let start = Instant::now();
            for look in 0..10 {
                hangs.look(start + LOOK_EVERY * look);
            }
            let mut video = Video {
                queue,
                waiting: Arc::default(),
                sequence: AtomicUsize::new(7),
                watch: watch.clone(),
                config: config(864),
                slot: Weak::new(),
            };
            video.configure(window, config(1080));
            assert!(watch.was_left(), "the thread that hangs is given up");
            assert!(!Arc::ptr_eq(&watch, &video.watch) && !video.watch.was_left(), "for another one");
            assert_eq!(video.config.width, 1080, "with the new format");
            assert_eq!(video.sequence.load(Ordering::Relaxed), 0, "and from the beginning");
            assert!(!video.unhang(window));

            // Noticed by who looks for hangs, once the stream is over: only left.
            let late = Watch::default();
            hung(&Weak::new(), window, &late);
            assert!(late.was_left());
            // Or while the stream goes on with a newer decoder: that one stays.
            let slot = Arc::new(Mutex::new(Some(video)));
            let older = Watch::default();
            hung(&Arc::downgrade(&slot), window, &older);
            let video = slot.lock().unwrap().take().unwrap();
            assert!(older.was_left() && !video.watch.was_left());
            done.send(()).unwrap();
        });
        finished.recv_timeout(Duration::from_secs(20)).expect("it waited for a decoder that hangs");
    }
}
