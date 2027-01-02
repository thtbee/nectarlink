// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use std::sync::Weak;

use nectarlink_desktop_logic::{decode_place::touches_card, decoder_watch::Watch};

use super::*;
use crate::decoder_hangs::{self, cards_decode};

pub(super) enum Item {
    Config(WebcamConfig),
    /// `sequence` counts every packet of the stream, also those dropped on the way here.
    Packet {
        keyframe: bool,
        time_us: u64,
        data: Vec<u8>,
        sequence: usize,
    },
    Ended,
}

pub(super) struct Video {
    queue: SyncSender<Item>,
    pub(super) waiting: Arc<AtomicUsize>,
    sequence: AtomicUsize,
    asks: Arc<KeyframeAsks>,
    device: DeviceId,
    source: Source,
    watch: Arc<Watch>,
    /// The stream's format, for a decoder that takes over.
    config: WebcamConfig,
    slot: Weak<Slot>,
}

/// A stream's decoder: the stream and who looks for hangs both get at it.
type Slot = Mutex<Option<Video>>;

/// Asks the phone for a keyframe of what it sends for `source`.
fn ask_keyframe(device: DeviceId, source: Source) {
    let Some(node) = core_host::node() else { return };
    core_host::spawn(async move {
        match source {
            Source::PhoneScreen => node.mirror_keyframe(device, MIRROR_SCREEN).await,
            _ => node.webcam_keyframe(device).await,
        }
    });
}

/// A decoder thread hangs, as `watch` says. Its stream gets another decoder, or
/// it's just left if the stream ended before that.
fn hung(slot: &Weak<Slot>, watch: &Watch) {
    let slot = slot.upgrade();
    let mut video = match slot.as_ref().map(|slot| slot.try_lock()) {
        Some(Ok(video)) => Some(video),
        // The stream is at it, and sees the hang itself; or the next look does.
        Some(Err(_)) => return,
        None => None,
    };
    match video.as_mut().and_then(|video| (**video).as_mut()) {
        Some(video) if std::ptr::eq(&*video.watch, watch) => {
            video.unhang();
        }
        _ => watch.leave(),
    }
}

/// Asks the phone for a keyframe at most every 500 ms: a PC that's behind would
/// otherwise ask with every packet it drops, and fall further behind.
#[derive(Default)]
pub(super) struct KeyframeAsks(Mutex<Option<Instant>>);

impl KeyframeAsks {
    /// Whether to ask at `now`; counts it if so.
    pub(super) fn take(&self, now: Instant) -> bool {
        let mut asked = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if asked.is_some_and(|at| now.saturating_duration_since(at) < Duration::from_millis(500)) {
            return false;
        }
        *asked = Some(now);
        true
    }
}

pub(super) struct Sink {
    pub(super) device: DeviceId,
    video: Arc<Slot>,
}

impl Sink {
    pub(super) fn new(device: DeviceId) -> Self {
        Self { device, video: Arc::default() }
    }

    fn keyframe_please(&self) {
        ask_keyframe(self.device, Source::Camera);
    }
}

pub(super) struct PhoneScreenSink {
    pub(super) device: DeviceId,
    video: Arc<Slot>,
}

impl PhoneScreenSink {
    pub(super) fn new(device: DeviceId) -> Self {
        Self { device, video: Arc::default() }
    }

    fn keyframe_please(&self) {
        ask_keyframe(self.device, Source::PhoneScreen);
    }
}

impl Video {
    fn start(slot: Weak<Slot>, device: DeviceId, source: Source, config: WebcamConfig) -> Self {
        let (queue, items) = sync_channel(BACKLOG);
        let waiting = Arc::new(AtomicUsize::new(0));
        let counter = waiting.clone();
        let asks = Arc::new(KeyframeAsks::default());
        let decoder_asks = asks.clone();
        let stream = slot.clone();
        let watch = Arc::new(Watch::new(move |watch| hung(&stream, watch)));
        let watched = watch.clone();
        decoder_hangs::look_after(&watch);
        let first = config.clone();
        let started = std::thread::Builder::new()
            .name("webcam-decoder".into())
            .spawn(move || decode(device, source, &first, &items, &counter, &decoder_asks, &watched));
        if let Err(e) = started {
            tracing::error!(error = %e, "can't start the webcam decoder");
        }
        Self { queue, waiting, sequence: AtomicUsize::new(0), asks, device, source, watch, config, slot }
    }

    /// Puts another decoder in place of one that hangs; whether it did. The
    /// thread that hangs is left to itself. After one on the processor, which had
    /// a minute to go on, or one made while the cards were off, there's nothing
    /// left to try.
    fn unhang(&mut self) -> bool {
        if !self.watch.hangs() {
            return false;
        }
        self.watch.leave();
        if self.watch.another_may_help() {
            *self = Self::start(self.slot.clone(), self.device, self.source, self.config.clone());
            let _ = self.queue.try_send(Item::Config(self.config.clone()));
            // The next keyframe can be a while away.
            if self.asks.take(Instant::now()) {
                ask_keyframe(self.device, self.source);
            }
        } else {
            give_up(self.device, self.source, &self.config.codec);
            // Nobody takes packets any more.
            self.queue = sync_channel(1).0;
            self.watch = Arc::default();
        }
        true
    }

    /// Tells the decoder the stream's format: waits for room rather than drop
    /// it, but not for a decoder that hangs.
    fn configure(&mut self, config: WebcamConfig) {
        self.config = config.clone();
        let mut item = Item::Config(config);
        while let Err(TrySendError::Full(back)) = self.queue.try_send(item) {
            if self.unhang() {
                return;
            }
            item = back;
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// The stream ended. With no room to say so, the decoder ends once it has
    /// done what's queued. One that hangs doesn't get to that.
    fn end(self) {
        let _ = self.queue.try_send(Item::Ended);
        // One that only seems busy is still looked after.
        if self.watch.hangs() {
            self.watch.leave();
            stream_over(self.device, self.source);
        }
    }

    /// Queues a packet for the decoder. False when it had no room for it and the phone
    /// is due to be asked for a keyframe.
    fn push(&mut self, keyframe: bool, time_us: u64, data: Vec<u8>) -> bool {
        self.unhang();
        let sequence = self.sequence.fetch_add(1, Ordering::Relaxed);
        // Count before publishing: the receiver may consume immediately.
        self.waiting.fetch_add(1, Ordering::AcqRel);
        match self.queue.try_send(Item::Packet { keyframe, time_us, data, sequence }) {
            Ok(()) => true,
            Err(e) => {
                self.waiting.fetch_sub(1, Ordering::AcqRel);
                matches!(e, TrySendError::Disconnected(_))
                    || self.watch.is_slow()
                    || !self.asks.take(Instant::now())
            }
        }
    }
}

impl WebcamSink for Sink {
    fn config(&self, config: WebcamConfig) {
        // Another phone took its place, or started at the same moment.
        if state(|s| another_phone_is_on(s, self.device)) {
            second_phone::say_in_use(second_phone::Use::Webcam, self.device);
            spawn_remote_stop(Some(RemoteStop::Camera(self.device)));
            return;
        }
        follow_stream(config.width, config.height);
        UHD.store(config.max_height >= 2160, Ordering::Relaxed);
        let starting = state(|s| {
            !matches!(
                s.phase,
                Phase::Streaming { source: Source::Camera, device: Some(device), .. } if device == self.device
            )
        });
        if starting {
            torch_on_start(self.device);
        }
        let (before, local_stop) = state(|s| {
            s.preferred_phone = Some(self.device);
            let yielded = yield_to_camera(s, self.device);
            s.phase = Phase::Streaming {
                source: Source::Camera,
                device: Some(self.device),
                width: config.width,
                height: config.height,
                fps: config.fps,
            };
            sync_mirror_tap(s);
            yielded
        });
        if let Some(sig) = local_stop {
            sig.stop();
        }
        spawn_yielded(before);
        core_host::host().hub.changed(Changes::WEBCAM);
        let mut video = self.video.lock().unwrap_or_else(|e| e.into_inner());
        video
            .get_or_insert_with(|| {
                Video::start(Arc::downgrade(&self.video), self.device, Source::Camera, config.clone())
            })
            .configure(config);
    }

    fn packet(&self, keyframe: bool, time_us: u64, data: Vec<u8>) {
        let mut video = self.video.lock().unwrap_or_else(|e| e.into_inner());
        let Some(video) = video.as_mut() else { return };
        if !video.push(keyframe, time_us, data) {
            self.keyframe_please();
        }
    }

    fn ended(&self) {
        let video = self.video.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(video) = video {
            video.end();
        }
    }
}

impl MirrorSink for PhoneScreenSink {
    fn config(&self, config: MirrorConfig) {
        let wc = WebcamConfig {
            codec: config.codec,
            width: config.width,
            height: config.height,
            camera: "back".into(),
            fps: 30,
            max_height: 2160,
            picture: None,
        };
        // Only while the webcam still wants this share: a format that comes
        // in after it stopped, or let a mirror window have it, starts nothing.
        let wanted = state(|s| {
            let wanted = s.owns_mirror
                && matches!(
                    s.phase,
                    Phase::Asking { source: Source::PhoneScreen, device: Some(d) }
                        | Phase::Streaming { source: Source::PhoneScreen, device: Some(d), .. }
                        if d == self.device
                );
            if wanted {
                s.phase = Phase::Streaming {
                    source: Source::PhoneScreen,
                    device: Some(self.device),
                    width: wc.width,
                    height: wc.height,
                    fps: wc.fps,
                };
                sync_mirror_tap(s);
            }
            wanted
        });
        if !wanted {
            return;
        }
        core_host::host().hub.changed(Changes::WEBCAM);
        let mut video = self.video.lock().unwrap_or_else(|e| e.into_inner());
        video
            .get_or_insert_with(|| {
                Video::start(Arc::downgrade(&self.video), self.device, Source::PhoneScreen, wc.clone())
            })
            .configure(wc);
    }

    fn packet(&self, keyframe: bool, time_us: u64, data: Vec<u8>) {
        let mut video = self.video.lock().unwrap_or_else(|e| e.into_inner());
        let Some(video) = video.as_mut() else { return };
        if !video.push(keyframe, time_us, data) {
            self.keyframe_please();
        }
    }

    fn ended(&self) {
        let video = self.video.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(video) = video {
            video.end();
        }
    }
}

pub(super) fn mirror_bgrx_in_place(bgrx: &mut [u8], width: u32, height: u32) {
    let row_bytes = (width as usize) * 4;
    for y in 0..height as usize {
        let row = &mut bgrx[y * row_bytes..(y + 1) * row_bytes];
        for x in 0..(width as usize) / 2 {
            let l = x * 4;
            let r = (width as usize - 1 - x) * 4;
            for c in 0..4 {
                row.swap(l + c, r + c);
            }
        }
    }
}

#[cfg(windows)]
static HEVC_SUPPORTED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();

#[cfg(windows)]
pub fn supports_hevc() -> bool {
    HEVC_SUPPORTED.get().copied().unwrap_or(false)
}

#[cfg(windows)]
pub fn probe_hevc() -> bool {
    *HEVC_SUPPORTED.get_or_init(|| {
        let supported = crate::platform::h264::Decoder::supports_hardware("h265");
        tracing::info!(supported, "HEVC decoder probe");
        supported
    })
}

/// This PC can't show `device`'s video: says so, and the phone stops filming
/// (or sharing its screen) for nothing.
fn give_up(device: DeviceId, source: Source, codec: &str) {
    let reason = crate::mirror::cant_decode(codec);
    let remote = state(|s| end_undecodable(s, device, source, reason));
    spawn_remote_stop(remote);
    refresh_idle_frame();
    core_host::host().hub.changed(Changes::WEBCAM);
}

pub(super) fn decode(
    device: DeviceId,
    source: Source,
    first: &WebcamConfig,
    items: &Receiver<Item>,
    waiting: &AtomicUsize,
    asks: &KeyframeAsks,
    watch: &Watch,
) {
    // For the first config, so an H.265 stream doesn't start an H.264
    // decoder only to replace it at once.
    let cards = cards_decode();
    watch.last_try(!cards);
    let starting = watch.starting(cards);
    let made =
        crate::mirror::new_decoder(&first.codec, PREVIEW_STREAM, (first.width, first.height), cards, watch);
    drop(starting);
    if watch.was_left() {
        return;
    }
    let mut decoder = match made {
        Ok(decoder) => decoder,
        Err(e) => {
            tracing::error!(error = %e, codec = %first.codec, "no decoder for the webcam");
            give_up(device, source, &first.codec);
            return;
        }
    };
    tracing::info!(
        gpu = decoder.gpu_known(),
        codec = decoder.codec(),
        source = source.as_str(),
        "webcam decoder ready"
    );
    let keyframe_please = || {
        if asks.take(Instant::now()) {
            ask_keyframe(device, source);
        }
    };
    let phone_name = phone_name_for(Some(device));
    let mut size = (0u32, 0u32);
    // Where the phone put the picture inside its frame, when it fits it between bars.
    #[cfg(target_os = "macos")]
    let mut picture_box: Option<WebcamPicture> = None;
    // After a gap, pictures are garbage until the next keyframe.
    let mut gate = crate::mirror::DecodeGate::new();
    let mut last_shown = Instant::now();
    let mut local_mapping = mapping();
    let mut last_mapping_check = Instant::now();
    let mut scaled_buf = Vec::new();
    #[cfg(windows)]
    let mut gpu_publisher = nectarlink_vcam::gpu::GpuPublisher::new();
    #[cfg(windows)]
    gpu_publisher.set_channel(camera_channel());
    #[cfg(windows)]
    let mut last_channel_check = Instant::now();
    #[cfg(windows)]
    let mut shared_transport = false;

    while let Ok(item) = items.recv() {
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
                    let first = (config.width, config.height);
                    match crate::mirror::new_decoder(&config.codec, PREVIEW_STREAM, first, cards, watch) {
                        Ok(next) => {
                            decoder = next;
                            watch.last_try(!cards);
                            tracing::info!(codec = %config.codec, gpu = decoder.gpu_known(), "webcam decoder changed");
                        }
                        Err(error) => {
                            tracing::error!(codec = %config.codec, %error, "negotiated webcam decoder unavailable");
                            give_up(device, source, &config.codec);
                            break;
                        }
                    }
                }
                if size != (0, 0) && size != (config.width, config.height) {
                    decoder.flush();
                }
                size = (config.width, config.height);
                #[cfg(windows)]
                if cards && let Err(error) = decoder.follow(PREVIEW_STREAM, size) {
                    tracing::warn!(%error, "no webcam decoder for the new size; keeping the old one");
                }
                #[cfg(target_os = "macos")]
                {
                    picture_box = config.picture;
                }
                gate.reset();
            }
            Item::Packet { keyframe, time_us, data, sequence } => {
                waiting.fetch_sub(1, Ordering::AcqRel);
                let (accept, reset) = gate.packet(sequence, keyframe);
                if reset {
                    decoder.flush();
                }
                if !accept {
                    keyframe_please();
                    continue;
                }
                #[cfg(windows)]
                let decoded = decoder.decode_frames(&data, time_us);
                #[cfg(not(windows))]
                let decoded = decoder.decode(&data, time_us);
                if watch.was_left() {
                    return;
                }
                let pictures = match decoded {
                    Ok(pictures) => pictures,
                    Err(e) => {
                        tracing::debug!(error = %e, "webcam packet didn't decode");
                        crate::mirror::recover(&mut decoder, watch);
                        decoder.flush();
                        gate.reset();
                        keyframe_please();
                        continue;
                    }
                };
                // With more waiting, a newer picture replaces this one soon; a PC that's
                // always a little behind still shows one now and then.
                let show =
                    crate::mirror::should_show_frame(waiting.load(Ordering::Acquire), last_shown.elapsed());
                if let (Some(picture), true) = (pictures.last(), show) {
                    last_shown = Instant::now();
                    let (w, h) = if size.0 > 0 { size } else { (picture.width, picture.height) };
                    let (src_w, src_h) = (w.min(picture.width), h.min(picture.height));
                    if src_w == 0 || src_h == 0 {
                        continue;
                    }
                    let flip = mirror();
                    let fits_vcam = src_w <= MAX_WIDTH && src_h <= MAX_HEIGHT;
                    let preview = PREVIEW_ACTIVE.load(Ordering::Relaxed);
                    #[cfg(not(windows))]
                    let published = false;
                    // Follow the camera if it's set up or removed mid-stream.
                    #[cfg(windows)]
                    if last_channel_check.elapsed() >= Duration::from_secs(1) {
                        gpu_publisher.set_channel(camera_channel());
                        last_channel_check = Instant::now();
                    }
                    #[cfg(windows)]
                    let published = if !flip && fits_vcam {
                        match picture.gpu_surface() {
                            Ok(Some((texture, index))) => match gpu_publisher.publish(
                                &texture,
                                index,
                                &picture.sample,
                                (src_w, src_h),
                                picture.colors.bt601,
                                picture.colors.full_range,
                            ) {
                                Ok(published) => published,
                                Err(error) => {
                                    tracing::warn!(%error,"GPU webcam sharing unavailable; using CPU frames");
                                    gpu_publisher.disable();
                                    false
                                }
                            },
                            _ => false,
                        }
                    } else {
                        false
                    };
                    #[cfg(windows)]
                    if shared_transport != published {
                        tracing::info!(shared_textures = published, "webcam transport changed");
                        shared_transport = published;
                    }
                    if published && !preview {
                        continue;
                    }
                    #[cfg(windows)]
                    let read = decoder.read_frame(picture);
                    if watch.was_left() {
                        return;
                    }
                    #[cfg(windows)]
                    let cpu_picture = match read {
                        Ok(picture) => picture,
                        Err(error) => {
                            tracing::warn!(%error,"webcam frame readback failed");
                            crate::mirror::recover(&mut decoder, watch);
                            gate.reset();
                            keyframe_please();
                            continue;
                        }
                    };
                    #[cfg(windows)]
                    let picture = &cpu_picture;
                    let mut bgrx = to_bgrx(picture, w, h);
                    let (out_w, out_h, out_slice): (u32, u32, &[u8]) = if !fits_vcam {
                        let (sw, sh) = webcam_sources::scale_bgrx_fit(
                            &bgrx,
                            src_w,
                            src_h,
                            MAX_WIDTH,
                            MAX_HEIGHT,
                            &mut scaled_buf,
                        );
                        if sw == 0 || sh == 0 {
                            continue;
                        }
                        if flip {
                            mirror_bgrx_in_place(&mut scaled_buf, sw, sh);
                        }
                        (sw, sh, &scaled_buf)
                    } else {
                        if flip {
                            mirror_bgrx_in_place(&mut bgrx, src_w, src_h);
                        }
                        (src_w, src_h, &bgrx)
                    };
                    // Look again each second: the camera's own mapping appears
                    // once an app opens the camera, and a new camera has a new one.
                    if last_mapping_check.elapsed() >= Duration::from_secs(1) {
                        local_mapping = mapping();
                        last_mapping_check = Instant::now();
                    }
                    if !published && let Some(ref map) = local_mapping {
                        // Already flipped in place if `flip` is true, so pass `false` here.
                        map.write_frame(&phone_name, out_w, out_h, time_us, out_slice, false);
                    }
                    #[cfg(target_os = "macos")]
                    if !published {
                        // The frame was mirrored whole, so the picture's box moved with it.
                        // Only the phone's camera is letterboxed by the phone: a
                        // screen is shown whole, and an older phone's camera gets
                        // its bars looked for.
                        let crop = if source != Source::Camera {
                            vcam::Picture::Whole
                        } else {
                            picture_box.filter(|p| fits_vcam && p.fits(out_w, out_h)).map_or(
                                vcam::Picture::FindBars,
                                |p| {
                                    vcam::Picture::Boxed(if flip {
                                        WebcamPicture { x: out_w - p.x - p.width, ..p }
                                    } else {
                                        p
                                    })
                                },
                            )
                        };
                        state(|s| {
                            if let Some(ref handle) = s.vcam_handle {
                                handle.write_frame(
                                    &phone_name,
                                    out_w,
                                    out_h,
                                    time_us,
                                    out_slice,
                                    false,
                                    crop,
                                );
                            }
                        });
                    }
                    // Publish the CPU fallback before deselecting the previous
                    // GPU frame so a transport switch cannot expose an idle gap.
                    #[cfg(windows)]
                    if !published {
                        gpu_publisher.idle();
                    }
                    if preview {
                        ffi::video_frame(PREVIEW_STREAM, out_w, out_h, out_slice);
                    }
                }
            }
            Item::Ended => break,
        }
    }

    #[cfg(windows)]
    drop(gpu_publisher);
    stream_over(device, source);
}

/// `device`'s stream has no decoder any more: the webcam is idle, unless
/// something else feeds it by now.
fn stream_over(device: DeviceId, source: Source) {
    state(|s| {
        // A share of the phone's screen handed to a mirror window goes on
        // with that window's pictures.
        if matches!(
            s.phase,
            Phase::Streaming { source: cur_src, device: Some(d), .. } if cur_src == source && d == device
        ) && (source != Source::PhoneScreen || s.owns_mirror)
        {
            s.phase = Phase::Idle;
            s.owns_mirror = false;
            sync_mirror_tap(s);
        }
    });
    refresh_idle_frame();
    core_host::host().hub.changed(Changes::WEBCAM);
}
