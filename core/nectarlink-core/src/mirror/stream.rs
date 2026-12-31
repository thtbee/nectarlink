// SPDX-License-Identifier: MPL-2.0

use super::*;

/// What a stream's end is logged as: the device it went to and what it
/// carried. Streams without one end without a line.
#[derive(Debug, Clone, Copy)]
pub(crate) struct StreamLog {
    pub(crate) peer: DeviceId,
    pub(crate) kind: &'static str,
}

/// A phone's video (or sound) stream to one PC.
#[derive(Debug)]
pub struct MirrorStream {
    pub(super) queue: mpsc::Sender<(PacketKind, u64, Vec<u8>)>,
    pub(super) closed: Arc<AtomicBool>,
    /// Wakes the sending task when the stream is closed, so it finishes the
    /// stream even if no more packets come.
    pub(super) stop: Arc<tokio::sync::Notify>,
    /// Why this side closed it, the first reason given.
    pub(super) ended_here: Arc<Mutex<Option<MirrorEndReason>>>,
    /// Frames are being dropped until a keyframe.
    pub(super) resyncing: Mutex<bool>,
    /// Sound: each packet stands alone, so a dropped one needs no keyframe.
    pub(super) audio: bool,
    /// What the link was last measured to carry, in bits per second; 0 for
    /// nothing new (`link_rate`).
    pub(super) link_rate: Arc<AtomicU64>,
    /// Which mirroring it belongs to, by the other side's number: said in each config packet.
    pub(super) run: Option<u64>,
}

impl MirrorStream {
    /// Queues a packet without waiting. A config packet waits for room:
    /// the PC can't decode without it.
    pub fn send(&self, kind: PacketKind, time_us: u64, data: Vec<u8>) -> MirrorSend {
        if self.closed.load(Ordering::Acquire) {
            return MirrorSend::Closed;
        }
        let data = match self.run {
            Some(run) if kind == PacketKind::Config => MirrorRun::put(data, run),
            _ => data,
        };
        {
            let resyncing = self.resyncing.lock().unwrap_or_else(|e| e.into_inner());
            if *resyncing && kind == PacketKind::Frame && !self.audio {
                return MirrorSend::NeedKeyframe;
            }
        }
        let sent = if kind == PacketKind::Config {
            self.queue.blocking_send((kind, time_us, data)).map_err(|_| ())
        } else {
            self.queue.try_send((kind, time_us, data)).map_err(|e| match e {
                mpsc::error::TrySendError::Full(_) => (),
                mpsc::error::TrySendError::Closed(_) => self.closed.store(true, Ordering::Release),
            })
        };
        match sent {
            Ok(()) => {
                if kind == PacketKind::Keyframe {
                    *self.resyncing.lock().unwrap_or_else(|e| e.into_inner()) = false;
                }
                MirrorSend::Queued
            }
            Err(()) if self.closed.load(Ordering::Acquire) => MirrorSend::Closed,
            Err(()) if self.audio => MirrorSend::Dropped,
            Err(()) => {
                *self.resyncing.lock().unwrap_or_else(|e| e.into_inner()) = true;
                MirrorSend::NeedKeyframe
            }
        }
    }

    /// Ends the stream (the phone stopped sharing).
    pub fn close(&self) {
        self.closed.store(true, Ordering::Release);
        self.stop.notify_one();
    }

    /// Ends the stream, saying why for the log. The first reason stays: a
    /// later one is only the stop that followed it.
    pub fn close_because(&self, why: MirrorEndReason) {
        self.ended_here.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert(why);
        self.close();
    }

    /// Ends it like [`close_because`](Self::close_because), without the stream itself.
    fn stopper(&self) -> StreamStop {
        StreamStop {
            closed: self.closed.clone(),
            stop: self.stop.clone(),
            ended_here: self.ended_here.clone(),
        }
    }

    pub fn is_closed(&self) -> bool {
        self.closed.load(Ordering::Acquire) || self.queue.is_closed()
    }

    /// What the link was last measured to carry, in bits per second, once,
    /// when video got too far ahead of it. Never from a device that doesn't
    /// report what it receives.
    pub fn link_rate(&self) -> Option<u64> {
        Some(self.link_rate.swap(0, Ordering::AcqRel)).filter(|rate| *rate > 0)
    }
}

/// Keeps video from getting ahead of what the other side has received, from
/// its one-byte report per packet. Works at any bitrate and through any queue
/// on the way, a relay's included, which QUIC's own windows can't see.
#[derive(Debug, Default)]
pub(super) struct Pacer {
    /// Written and not yet reported: when, and how many bytes.
    pub(super) in_flight: VecDeque<(Instant, usize)>,
    pub(super) in_flight_bytes: u64,
    /// Recent times from writing a packet to its report, the shortest first:
    /// the shortest is close to a round trip with nothing queued.
    trips: VecDeque<(Instant, Duration)>,
    /// Too far ahead: writes nothing until all of it has arrived. This is also
    /// what keeps `trips` honest, as the next packet finds the way clear.
    draining: Option<Drain>,
}

/// A wait for what's on its way to arrive, which also measures the link: it's
/// been busy with these bytes since the first of them was written.
#[derive(Debug)]
pub(super) struct Drain {
    since: Instant,
    bytes: u64,
}

impl Pacer {
    pub(super) fn written(&mut self, now: Instant, bytes: usize) {
        self.in_flight.push_back((now, bytes));
        self.in_flight_bytes += bytes as u64;
    }

    /// `reports` more packets arrived. Returns what the link carries, in bits
    /// per second, if that ended a wait.
    pub(super) fn reported(&mut self, now: Instant, reports: usize) -> Option<u64> {
        for _ in 0..reports {
            let Some((written, bytes)) = self.in_flight.pop_front() else { break };
            self.in_flight_bytes -= bytes as u64;
            let trip = now.saturating_duration_since(written);
            while self.trips.back().is_some_and(|(_, t)| *t >= trip) {
                self.trips.pop_back();
            }
            self.trips.push_back((now, trip));
        }
        while self.trips.len() > 1
            && self.trips.front().is_some_and(|(at, _)| now.saturating_duration_since(*at) > TRIP_MEMORY)
        {
            self.trips.pop_front();
        }
        if !self.in_flight.is_empty() {
            return None;
        }
        let drain = self.draining.take()?;
        // Less a round trip: the last report took that on top of the link's time.
        let queued = now.saturating_duration_since(drain.since).saturating_sub(self.round_trip());
        Some(drain.bytes * 8 * 1000 / (queued.as_millis() as u64).max(50))
    }

    pub(super) fn round_trip(&self) -> Duration {
        self.trips.front().map_or(Duration::ZERO, |(_, trip)| *trip)
    }

    /// Whether to hold video back for now. Nothing's known until the first
    /// report, which arrives within a round trip.
    pub(super) fn hold(&mut self, now: Instant) -> bool {
        if self.draining.is_some() {
            return true;
        }
        let Some((oldest, _)) = self.in_flight.front() else { return false };
        if self.trips.is_empty()
            || now.saturating_duration_since(*oldest).saturating_sub(self.round_trip()) <= MAX_LAG
        {
            return false;
        }
        self.draining = Some(Drain { since: *oldest, bytes: self.in_flight_bytes });
        true
    }

    /// When the wait for the oldest packet will have gone on too long, for a
    /// link with nothing coming back to wake the sender.
    pub(super) fn next_check(&self) -> Option<Instant> {
        let (oldest, _) = self.in_flight.front()?;
        (self.draining.is_none() && !self.trips.is_empty()).then(|| *oldest + self.round_trip() + MAX_LAG)
    }
}

/// Opens a video stream to a PC that asked for the screen, or (`audio`) a
/// sound stream to one that asked for the sound too. `of` is the session and number of what
/// it asked for: one that was stopped meanwhile doesn't open any more.
pub(crate) async fn open(
    shared: &Arc<Shared>,
    session: &Session,
    audio: bool,
    of: Option<(u32, u64)>,
) -> Result<MirrorStream> {
    let of = of.filter(|_| shared.numbers_runs(&session.peer));
    let run = of.map(|(_, run)| run);
    let allowed = || {
        if of.is_some_and(|(mirroring, run)| shared.mirror_runs().is_over(&session.peer, mirroring, run)) {
            false
        } else if shared.both_phones(&session.peer) {
            !audio && shared.phone_screen_may_send(&session.peer)
        } else if is_local_desktop(shared) {
            pc_mirror_allowed(shared, &session.peer)
                || pc_camera_allowed(shared, &session.peer)
                || crate::media::watch_open(shared, &session.peer)
        } else {
            shared.toggle_on(&session.peer, TOGGLE)
        }
    };
    if !allowed() {
        return Err(Error::Denied);
    }
    let (mut send, recv) = session.open_bi().await?;
    let op = if audio { mirror::OP_AUDIO } else { mirror::OP_VIDEO };
    let header = StreamHeader { svc: mirror::SERVICE.into(), op: op.into(), v: mirror::VERSION };
    write_frame(&mut send, &Envelope::new(types::STREAM, &header)?.to_cbor()).await?;
    let paced = !audio && peer_reports(shared, &session.peer);
    let on_end = if !audio {
        // A phone's screen on another phone is told apart from one on a PC.
        let (title, target) = if shared.both_phones(&session.peer) {
            (crate::phone_screen::SHOWN_TITLE, crate::phone_screen::TIMELINE_TARGET)
        } else {
            ("Screen mirroring", "mirror")
        };
        shared
            .record_timeline(crate::timeline::NewTimelineEntry {
                kind: crate::TimelineKind::Session,
                device_id: session.peer,
                device_name: shared.peer_name(&session.peer),
                incoming: false,
                timestamp: crate::now_unix(),
                title: title.into(),
                detail: String::new(),
                target: target.into(),
                size_bytes: 0,
                duration_secs: 0,
                ref_id: None,
            })
            .map(|id| (shared.clone(), id, std::time::Instant::now()))
    } else {
        None
    };
    let token = (!audio && is_local_desktop(shared))
        .then(|| shared.record_outgoing_mirror_session(session.peer, mirror::SCREEN));
    let outgoing = OpenStream::new(shared, session.peer, token, audio);
    let id = outgoing.id;
    let log = StreamLog { peer: session.peer, kind: if audio { "sound" } else { "screen" } };
    let mut stream =
        MirrorStream::spawn_stream_inner(send, recv, audio, paced, on_end, Some(log), Some(outgoing));
    stream.run = run;
    shared.mirror_send_opened(&session.peer, id, stream.stopper());
    // Turned off while it opened, too late for whoever ended the others.
    if !allowed() {
        stream.close();
        return Err(Error::Denied);
    }
    if let Some(run) = run
        && is_local_desktop(shared)
    {
        shared.run_begins(&session.peer, run);
    }
    Ok(stream)
}

/// Tests only: a stream as [`open`]'s, which nothing here checks.
#[cfg(feature = "test-support")]
pub(crate) async fn open_unchecked(session: &Session, audio: bool) -> Result<MirrorStream> {
    let (mut send, recv) = session.open_bi().await?;
    let op = if audio { mirror::OP_AUDIO } else { mirror::OP_VIDEO };
    let header = StreamHeader { svc: mirror::SERVICE.into(), op: op.into(), v: mirror::VERSION };
    write_frame(&mut send, &Envelope::new(types::STREAM, &header)?.to_cbor()).await?;
    Ok(MirrorStream::spawn_stream(send, recv, audio, false, None, None))
}

/// Ends a [`MirrorStream`] from this side, whoever holds it.
#[derive(Debug, Clone)]
pub(crate) struct StreamStop {
    closed: Arc<AtomicBool>,
    stop: Arc<tokio::sync::Notify>,
    ended_here: Arc<Mutex<Option<MirrorEndReason>>>,
}

impl StreamStop {
    fn close_because(&self, why: MirrorEndReason) {
        self.ended_here.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert(why);
        self.closed.store(true, Ordering::Release);
        self.stop.notify_one();
    }
}

/// A stream in [`Shared::mirror_sends`].
#[derive(Debug)]
pub(crate) struct OpenSend {
    id: u64,
    audio: bool,
    /// None for the moment it takes to start.
    stop: Option<StreamStop>,
}

/// A screen or sound stream open to `peer`, listed until it ends, however it does.
struct OpenStream {
    shared: Arc<Shared>,
    peer: DeviceId,
    id: u64,
    /// Of a PC's screen: the start it belongs to, which ends with it.
    token: Option<u64>,
}

impl OpenStream {
    fn new(shared: &Arc<Shared>, peer: DeviceId, token: Option<u64>, audio: bool) -> Self {
        static IDS: AtomicU64 = AtomicU64::new(1);
        let id = IDS.fetch_add(1, Ordering::Relaxed);
        shared
            .mirror_sends
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .entry(peer)
            .or_default()
            .push(OpenSend { id, audio, stop: None });
        Self { shared: shared.clone(), peer, id, token }
    }
}

impl Drop for OpenStream {
    fn drop(&mut self) {
        {
            let mut sends = self.shared.mirror_sends.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(open) = sends.get_mut(&self.peer) {
                open.retain(|stream| stream.id != self.id);
                if open.is_empty() {
                    sends.remove(&self.peer);
                }
            }
        }
        if let Some(token) = self.token {
            self.shared.remove_outgoing_mirror_session_if(&self.peer, mirror::SCREEN, token);
        }
    }
}

/// Removes what a keyframe in `batch` replaces: sending it would only delay the
/// keyframe, and start another wait. A format change stays, as what follows
/// is in that format.
pub(super) fn skip_to_keyframe(batch: &mut Vec<(PacketKind, u64, Vec<u8>)>) {
    let Some(key) = batch.iter().rposition(|p| p.0 == PacketKind::Keyframe) else { return };
    let mut index = 0;
    batch.retain(|p| {
        index += 1;
        index > key || p.0 == PacketKind::Config
    });
}

/// Whether this device advertises capability `cap`.
pub(super) fn peer_offers(shared: &Shared, peer: &DeviceId, cap: &str) -> bool {
    shared.store.peer_has_cap(peer, cap).unwrap_or(false)
}

/// Whether this device reports video packets as they arrive. Anything else
/// mustn't be sent reports: it would take them for the end of the stream.
pub(super) fn peer_reports(shared: &Shared, peer: &DeviceId) -> bool {
    peer_offers(shared, peer, mirror::PACE)
}

/// Send priorities: sound before video, as a gap in it is the more
/// noticeable; both after the control stream (`session::CONTROL_PRIORITY`).
pub(crate) const VIDEO_PRIORITY: i32 = 1;
pub(crate) const AUDIO_PRIORITY: i32 = 2;

impl MirrorStream {
    pub(crate) fn spawn_stream(
        send: SendStream,
        recv: RecvStream,
        audio: bool,
        paced: bool,
        on_end: Option<(Arc<Shared>, i64, std::time::Instant)>,
        log: Option<StreamLog>,
    ) -> MirrorStream {
        Self::spawn_stream_inner(send, recv, audio, paced, on_end, log, None)
    }

    fn spawn_stream_inner(
        mut send: SendStream,
        mut recv: RecvStream,
        audio: bool,
        paced: bool,
        on_end: Option<(Arc<Shared>, i64, std::time::Instant)>,
        log: Option<StreamLog>,
        outgoing: Option<OpenStream>,
    ) -> MirrorStream {
        // Sound and video go out as soon as they're written; sound first.
        let _ = send.set_priority(if audio { AUDIO_PRIORITY } else { VIDEO_PRIORITY });
        let depth = match (audio, paced) {
            (true, _) => AUDIO_QUEUE,
            (false, true) => PACED_QUEUE,
            (false, false) => QUEUE,
        };
        let (queue, mut packets) = mpsc::channel::<(PacketKind, u64, Vec<u8>)>(depth);
        let closed = Arc::new(AtomicBool::new(false));
        let done = closed.clone();
        let stop = Arc::new(tokio::sync::Notify::new());
        let stopped = stop.clone();
        let link_rate = Arc::new(AtomicU64::new(0));
        let measured = link_rate.clone();
        let ended_here = Arc::new(Mutex::new(None));
        let said_here = ended_here.clone();
        tokio::spawn(async move {
            let started = Instant::now();
            let mut pacer = paced.then(Pacer::default);
            let mut reports = [0u8; 256];
            let end = 'stream: loop {
                let now = Instant::now();
                let hold = pacer.as_mut().is_some_and(|p| p.hold(now));
                let check = pacer.as_ref().and_then(Pacer::next_check);
                let next = tokio::select! {
                    _ = stopped.notified() => break 'stream SendEnd::Here,
                    // Each byte is a packet received. The other side stops
                    // reading (STOP_SENDING) when it's done watching.
                    read = recv.read(&mut reports) => match read {
                        Ok(Some(count)) => {
                            let rate = pacer.as_mut().and_then(|p| p.reported(Instant::now(), count));
                            if let Some(rate) = rate {
                                measured.store(rate.max(1), Ordering::Release);
                            }
                            continue;
                        }
                        Ok(None) => break 'stream SendEnd::ViewerStopped,
                        Err(e) => break 'stream SendEnd::ViewerLost(e.to_string()),
                    },
                    () = tokio::time::sleep_until(check.unwrap_or(now).into()), if check.is_some() => continue,
                    next = packets.recv(), if !hold => next,
                };
                let Some(first) = next else { break SendEnd::Dropped };
                if done.load(Ordering::Acquire) {
                    break SendEnd::Here;
                }
                let mut batch = vec![first];
                if pacer.is_some() {
                    while let Ok(packet) = packets.try_recv() {
                        batch.push(packet);
                    }
                    skip_to_keyframe(&mut batch);
                }
                for (kind, time, data) in batch {
                    let Ok(header) = video_packet_header(kind, time, data.len()) else { continue };
                    if let Some(pacer) = &mut pacer {
                        pacer.written(Instant::now(), header.len() + data.len());
                    }
                    let written = async {
                        send.write_all(&header).await?;
                        send.write_all(&data).await
                    };
                    // A write that can't finish means megabytes are already waiting: the
                    // viewer is gone or the link is hopeless, and a stop mustn't wait on it.
                    let write_res = tokio::select! {
                        _ = stopped.notified() => break 'stream SendEnd::Here,
                        res = tokio::time::timeout(WRITE_TIMEOUT, written) => res,
                    };
                    match write_res {
                        Ok(Ok(())) => {}
                        Ok(Err(e)) => break 'stream SendEnd::WriteFailed(e.to_string()),
                        Err(_) => break 'stream SendEnd::WriteTimeout,
                    }
                }
            };
            done.store(true, Ordering::Release);
            let _ = send.finish();
            // Which side ended it and why (#1113): nothing said so before.
            if let Some(log) = log {
                let here = *said_here.lock().unwrap_or_else(|e| e.into_inner());
                let (reason, error) = end.describe(here);
                tracing::info!(
                    peer = %log.peer.short(),
                    kind = log.kind,
                    reason,
                    error,
                    secs = started.elapsed().as_secs(),
                    "a mirroring stream from here ended"
                );
            }
            if let Some((shared, row_id, started_at)) = on_end {
                shared.finish_timeline_session(row_id, started_at.elapsed().as_secs().max(1));
            }
            drop(outgoing);
        });
        MirrorStream {
            queue,
            closed,
            stop,
            ended_here,
            resyncing: Mutex::new(false),
            audio,
            link_rate,
            run: None,
        }
    }
}

/// A stream shown or played here ([`Shared::mirror_stops`]).
#[derive(Debug)]
pub(crate) struct Reader {
    stop: Arc<tokio::sync::Notify>,
    /// Which mirroring it belongs to, by this device's number.
    run: Option<u64>,
}

/// How long a write may take before the stream ends: one that can't finish
/// means megabytes are already waiting.
const WRITE_TIMEOUT: Duration = Duration::from_secs(5);

impl Shared {
    /// The stream `id` to `peer` runs, and `stop` ends it. The sound goes to a
    /// device once: an older sound stream to it ends.
    fn mirror_send_opened(&self, peer: &DeviceId, id: u64, stop: StreamStop) {
        let mut sends = self.mirror_sends.lock().unwrap_or_else(|e| e.into_inner());
        let Some(open) = sends.get_mut(peer) else { return };
        // It may have ended already.
        let Some(at) = open.iter().position(|stream| stream.id == id) else { return };
        open[at].stop = Some(stop);
        if open[at].audio {
            for older in open.iter().filter(|stream| stream.audio && stream.id < id) {
                if let Some(stop) = &older.stop {
                    stop.close_because(MirrorEndReason::Replaced);
                }
            }
        }
    }

    /// Ends every screen, app window and sound stream open from here to
    /// `peer`, without waiting for the app that feeds them.
    pub(crate) fn end_mirror_sends(&self, peer: &DeviceId) {
        let sends = self.mirror_sends.lock().unwrap_or_else(|e| e.into_inner());
        for stop in sends.get(peer).into_iter().flatten().filter_map(|stream| stream.stop.as_ref()) {
            stop.close_because(MirrorEndReason::Stopped);
        }
    }

    /// A new stop signal for the PC's reader of `peer`'s video or sound
    /// stream (`op`) of a mirroring.
    pub(super) fn new_mirror_stop(
        &self,
        peer: &DeviceId,
        mirroring: u32,
        op: &'static str,
        run: Option<u64>,
    ) -> Arc<tokio::sync::Notify> {
        let signal = Arc::new(tokio::sync::Notify::new());
        let replaced = self
            .mirror_stops
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert((*peer, mirroring, op), Reader { stop: signal.clone(), run });
        // A stream this one replaces stops: nothing else could reach it now.
        if let Some(replaced) = replaced {
            replaced.stop.notify_one();
        }
        signal
    }

    pub(super) fn clear_mirror_stop(
        &self,
        peer: &DeviceId,
        mirroring: u32,
        op: &'static str,
        signal: &Arc<tokio::sync::Notify>,
    ) -> bool {
        let mut stops = self.mirror_stops.lock().unwrap_or_else(|e| e.into_inner());
        if stops.get(&(*peer, mirroring, op)).is_some_and(|cur| Arc::ptr_eq(&cur.stop, signal)) {
            stops.remove(&(*peer, mirroring, op));
            true
        } else {
            false
        }
    }

    /// Stops showing (and playing) a mirroring of `peer` here (kept until
    /// the readers see it). Returns whether there was one.
    pub(crate) fn stop_showing(&self, peer: &DeviceId, mirroring: u32) -> bool {
        self.stop_showing_up_to(peer, mirroring, None)
    }

    /// The same for what has a number up to `run`, or none: a newer one goes on.
    pub(crate) fn stop_showing_up_to(&self, peer: &DeviceId, mirroring: u32, run: Option<u64>) -> bool {
        let stops = self.mirror_stops.lock().unwrap_or_else(|e| e.into_inner());
        let mut shown = false;
        for op in [mirror::OP_VIDEO, mirror::OP_AUDIO] {
            let reader = stops.get(&(*peer, mirroring, op));
            let newer = |reader: &&Reader| matches!((reader.run, run), (Some(its), Some(run)) if its > run);
            if let Some(reader) = reader.filter(|reader| !newer(reader)) {
                reader.stop.notify_one();
                shown = true;
            }
        }
        shown
    }

    /// Stops showing (and playing) all mirror sessions of `peer` here and
    /// returns the session IDs that were active.
    pub(crate) fn stop_showing_all(&self, peer: &DeviceId) -> Vec<u32> {
        let stops = self.mirror_stops.lock().unwrap_or_else(|e| e.into_inner());
        let mut sessions = Vec::new();
        for ((p, mirroring, _), reader) in stops.iter() {
            if p == peer {
                reader.stop.notify_one();
                if !sessions.contains(mirroring) {
                    sessions.push(*mirroring);
                }
            }
        }
        sessions
    }

    /// This PC asks for the screen of the PC `peer` now: the number of this ask.
    pub(super) fn pc_view_asked(&self, peer: &DeviceId) -> u64 {
        static ASKS: AtomicU64 = AtomicU64::new(1);
        let ask = ASKS.fetch_add(1, Ordering::Relaxed);
        self.pc_views.lock().unwrap_or_else(|e| e.into_inner()).insert(*peer, ask);
        ask
    }

    /// The newest ask for the screen of `peer`, while it's asked for or shown.
    pub(crate) fn pc_view(&self, peer: &DeviceId) -> Option<u64> {
        self.pc_views.lock().unwrap_or_else(|e| e.into_inner()).get(peer).copied()
    }

    /// The view that `ask` started is over, unless a newer ask took its place.
    pub(super) fn pc_view_ended(&self, peer: &DeviceId, ask: Option<u64>) {
        let mut views = self.pc_views.lock().unwrap_or_else(|e| e.into_inner());
        if ask.is_some() && views.get(peer).copied() == ask {
            views.remove(peer);
        }
    }

    /// Ends what `peer` was allowed once: viewing this PC's screen, and its
    /// mouse and keyboard with it, also where it could still come back to it.
    pub(crate) fn end_one_time_view(&self, peer: &DeviceId) {
        self.pc_monitors.lock().unwrap_or_else(|e| e.into_inner()).ended(peer);
        self.forget_one_time_view(peer);
    }

    /// This PC's user stopped `peer`'s view of its screen: what it was allowed
    /// once is over, and it doesn't come back by itself.
    pub(crate) fn stop_view_for_good(&self, peer: &DeviceId) {
        self.pc_monitors.lock().unwrap_or_else(|e| e.into_inner()).stopped(peer);
        self.forget_one_time_view(peer);
    }

    /// The connection to `peer` is gone, or another took its place, and what it was
    /// allowed once with it. A monitor may come back to that for a moment, if `peer`
    /// is still `paired`; its mouse and keyboard may not.
    pub(crate) fn lose_one_time_view(&self, peer: &DeviceId, paired: bool) {
        let allowed_once = self.pc_mirror_sessions.lock().unwrap_or_else(|e| e.into_inner()).contains(peer);
        let waits = {
            let mut monitors = self.pc_monitors.lock().unwrap_or_else(|e| e.into_inner());
            if !paired {
                monitors.forget(peer);
            }
            monitors.lost(peer, allowed_once, monitor::now())
        };
        self.forget_one_time_view(peer);
        if waits {
            self.watch_lost_monitor(*peer);
        }
    }

    /// While `peer` may still come back to its monitor, takes that away as soon as
    /// this PC's user may not be the one who said yes: locked, or with another user
    /// in front, it doesn't come back by itself, also not once it's unlocked again.
    fn watch_lost_monitor(&self, peer: DeviceId) {
        const EVERY: Duration = Duration::from_secs(1);
        let (monitors, platform) = (self.pc_monitors.clone(), self.platform.clone());
        let cancel = self.cancel.child_token();
        self.runtime.spawn(async move {
            let waits = || monitors.lock().unwrap_or_else(|e| e.into_inner()).is_lost(&peer, monitor::now());
            while waits() {
                let platform = platform.clone();
                let may = tokio::task::spawn_blocking(move || platform.monitor_may_come_back()).await;
                if !may.unwrap_or(false) {
                    tracing::info!(peer = %peer.short(), "nobody is here for sure: a lost monitor has to ask again");
                    let mut monitors = monitors.lock().unwrap_or_else(|e| e.into_inner());
                    if monitors.is_lost(&peer, monitor::now()) {
                        monitors.ended(&peer);
                    }
                    return;
                }
                tokio::select! {
                    () = cancel.cancelled() => return,
                    () = tokio::time::sleep(EVERY) => {}
                }
            }
        });
    }

    /// Whether `peer` comes back to a monitor it lost a moment ago: what this
    /// PC's user had said yes to then counts again, for seeing only.
    pub(super) async fn monitor_comes_back(&self, peer: &DeviceId) -> bool {
        if self.pc_view(peer).is_some() || !self.monitor_is_lost(peer) {
            return false;
        }
        let platform = self.platform.clone();
        let may = tokio::task::spawn_blocking(move || platform.monitor_may_come_back()).await;
        // Asked again under the lock: what took it back meanwhile counts.
        let mut monitors = self.pc_monitors.lock().unwrap_or_else(|e| e.into_inner());
        let back = monitors.comes_back(peer, monitor::now()) && may.unwrap_or(false);
        if back {
            self.pc_mirror_sessions.lock().unwrap_or_else(|e| e.into_inner()).insert(*peer);
        } else {
            monitors.ended(peer);
        }
        tracing::info!(peer = %peer.short(), back, "a PC asks for its monitor again after a lost connection");
        back
    }

    /// Whether `peer` lost the connection to a monitor that was allowed once, and
    /// can still come back to it.
    pub(crate) fn monitor_is_lost(&self, peer: &DeviceId) -> bool {
        self.pc_monitors.lock().unwrap_or_else(|e| e.into_inner()).is_lost(peer, monitor::now())
    }

    /// Whether `peer` asks by itself for a monitor that was stopped here.
    pub(crate) fn monitor_was_stopped(&self, peer: &DeviceId) -> bool {
        self.pc_monitors.lock().unwrap_or_else(|e| e.into_inner()).is_stopped(peer)
    }

    fn forget_one_time_view(&self, peer: &DeviceId) {
        self.pc_mirror_sessions.lock().unwrap_or_else(|e| e.into_inner()).remove(peer);
        self.pc_control_sessions.lock().unwrap_or_else(|e| e.into_inner()).remove(peer);
    }

    pub(crate) fn record_outgoing_mirror_session(&self, peer: DeviceId, session: u32) -> u64 {
        static NEXT_OUTGOING: AtomicU64 = AtomicU64::new(1);
        let token = NEXT_OUTGOING.fetch_add(1, Ordering::Relaxed);
        self.outgoing_mirror_sessions
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert((peer, session), token);
        token
    }

    pub(crate) fn has_outgoing_mirror_session(&self, peer: &DeviceId, session: u32) -> bool {
        self.outgoing_mirror_sessions
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains_key(&(*peer, session))
    }

    pub(crate) fn remove_outgoing_mirror_session(&self, peer: &DeviceId, session: u32) {
        self.outgoing_mirror_sessions.lock().unwrap_or_else(|e| e.into_inner()).remove(&(*peer, session));
    }

    pub(crate) fn remove_outgoing_mirror_session_if(&self, peer: &DeviceId, session: u32, token: u64) {
        let mut map = self.outgoing_mirror_sessions.lock().unwrap_or_else(|e| e.into_inner());
        if map.get(&(*peer, session)).copied() == Some(token) {
            map.remove(&(*peer, session));
        }
    }

    pub(crate) fn take_outgoing_mirror_sessions(&self, peer: &DeviceId) -> Vec<u32> {
        let mut map = self.outgoing_mirror_sessions.lock().unwrap_or_else(|e| e.into_inner());
        let sessions: Vec<u32> = map.keys().filter(|(p, _)| p == peer).map(|(_, s)| *s).collect();
        for s in &sessions {
            map.remove(&(*peer, *s));
        }
        drop(map);
        self.mirror_runs().given_ended(peer);
        sessions
    }
}
