// SPDX-License-Identifier: MPL-2.0
//! Phone as webcam (`docs/protocol/webcam.md`): a phone streams encoded H.264 or HEVC
//! video from its camera on a dedicated QUIC stream (`webcam/video`), either
//! started directly from the phone's Webcam screen or after the phone's user
//! accepts a PC's `webcam.start` request.

use std::sync::Arc;

use iroh::endpoint::{RecvStream, SendStream, VarInt};
use nectarlink_protocol::{
    DeviceId, Envelope, ErrorCode, PacketKind,
    messages::{StreamHeader, WebcamConfig, WebcamControl, WebcamControls, WebcamStart, types, webcam},
    read_video_packet, write_frame,
};

use crate::{Error, MirrorStream, Result, events::NodeEvent, node::Shared, session::Session};

/// The device toggle that allows webcam streaming for a device.
pub const TOGGLE: &str = "webcam";

/// What the PC's app gets of a phone's webcam stream. Called from the core's
/// threads; must return quickly (hand decoding off to a dedicated thread).
pub trait WebcamSink: Send + Sync {
    /// The stream's format: first, and again whenever camera or resolution changes.
    fn config(&self, config: WebcamConfig);
    /// Encoded Annex B video, `keyframe` when it starts fresh with parameter sets.
    fn packet(&self, keyframe: bool, time_us: u64, data: Vec<u8>);
    /// The stream ended (the phone stopped, or the connection dropped).
    fn ended(&self);
}

impl std::fmt::Debug for dyn WebcamSink {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("WebcamSink")
    }
}

/// Why a phone can't change its camera's controls as a PC asked
/// ([`Platform::webcam_control_requested`](crate::Platform::webcam_control_requested)).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WebcamControlRefusal {
    /// The camera isn't streaming to this PC.
    NotStreaming,
    /// The camera can't do part of it (a mode, a lock).
    Unsupported,
    /// The camera couldn't be set.
    Failed(String),
}

// ---- The PC ----

pub(crate) async fn start(shared: &Shared, session: &Session, options: WebcamStart) -> Result<()> {
    if !shared.toggle_on(&session.peer, TOGGLE) {
        return Err(Error::Denied);
    }
    if !options.is_valid() {
        return Err(Error::Protocol("invalid webcam options".into()));
    }
    let env = Envelope::new(types::WEBCAM_START, &options)?;
    session.request(env, crate::session::REQUEST_TIMEOUT).await?.expect(types::WEBCAM_OK)?;
    Ok(())
}

pub(crate) async fn stop(session: &Session) -> Result<()> {
    session.send(Envelope::empty(types::WEBCAM_STOP)).await
}

pub(crate) async fn request_keyframe(session: &Session) {
    let _ = session.send(Envelope::empty(types::WEBCAM_KEYFRAME)).await;
}

/// Asks the phone to change how its camera focuses, exposes and balances
/// white; answered with where the controls are after (`webcam.controls`).
pub(crate) async fn control(
    shared: &Shared,
    session: &Session,
    control: WebcamControl,
) -> Result<WebcamControls> {
    if !shared.toggle_on(&session.peer, TOGGLE) {
        return Err(Error::Denied);
    }
    if !control.is_valid() {
        return Err(Error::Protocol("invalid webcam control".into()));
    }
    let env = Envelope::new(types::WEBCAM_CONTROL, &control)?;
    let reply = session.request(env, crate::session::REQUEST_TIMEOUT).await?;
    // Busy is its own answer here (the camera isn't streaming), not a refusal.
    reply.expect_body(types::WEBCAM_CONTROLS).map_err(Error::of_answer)
}

/// Tells the PC what the phone's camera can do and where its controls are.
pub(crate) async fn report_controls(session: &Session, controls: &WebcamControls) -> Result<()> {
    if !controls.is_valid() {
        return Err(Error::Protocol("invalid webcam controls".into()));
    }
    session.send(Envelope::new(types::WEBCAM_CONTROLS, controls)?).await
}

/// A phone opened a `webcam/video` stream (its stream header already read).
pub(crate) async fn receive(shared: Arc<Shared>, peer: DeviceId, mut send: SendStream, recv: RecvStream) {
    let refuse = |mut send: SendStream, mut recv: RecvStream| {
        let _ = send.reset(VarInt::from_u32(webcam::STOPPED));
        let _ = recv.stop(VarInt::from_u32(webcam::STOPPED));
    };
    let supports = shared.we_offer(webcam::VIRTUAL);
    if !supports || !shared.toggle_on(&peer, TOGGLE) {
        return refuse(send, recv);
    }
    let accepted = |config: &WebcamConfig| {
        config.is_valid() && (config.codec != webcam::H265 || shared.we_offer(webcam::HEVC))
    };
    let mut recv = tokio::io::BufReader::with_capacity(64 * 1024, recv);
    let first = match read_video_packet(&mut recv).await {
        Ok(Some(p)) if p.kind == PacketKind::Config => WebcamConfig::from_cbor(&p.data).ok().filter(accepted),
        _ => None,
    };
    let Some(config) = first else {
        tracing::warn!("a phone sent a webcam format this PC can't decode");
        return refuse(send, recv.into_inner());
    };
    let Some(sink) = shared.platform.webcam_sink(&peer) else {
        return refuse(send, recv.into_inner());
    };
    let stopped = shared.new_webcam_stop(&peer);
    let started_at = std::time::Instant::now();
    let tl_row = shared.record_timeline(crate::timeline::NewTimelineEntry {
        kind: crate::TimelineKind::Session,
        device_id: peer,
        device_name: shared.peer_name(&peer),
        incoming: true,
        timestamp: crate::now_unix(),
        title: "Phone webcam".into(),
        detail: format!("{}×{} · {} fps", config.width, config.height, config.fps),
        target: "webcam".into(),
        size_bytes: 0,
        duration_secs: 0,
        ref_id: None,
    });
    shared.emit(NodeEvent::Webcam { device: peer, on: true, lost: false });
    sink.config(config);
    let mut lost = false;
    loop {
        let packet = tokio::select! {
            _ = stopped.notified() => break,
            packet = read_video_packet(&mut recv) => packet,
        };
        match packet {
            Ok(Some(p)) if p.kind == PacketKind::Config => match WebcamConfig::from_cbor(&p.data) {
                Ok(config) if accepted(&config) => sink.config(config),
                _ => {
                    tracing::warn!("a phone sent a webcam format this PC can't decode");
                    break;
                }
            },
            Ok(Some(p)) => sink.packet(p.kind == PacketKind::Keyframe, p.time_us, p.data),
            Ok(None) => break,
            Err(e) => {
                tracing::debug!(error = %e, "webcam stream ended");
                lost = crate::mirror::connection_lost(&e);
                break;
            }
        }
    }
    let _ = recv.into_inner().stop(VarInt::from_u32(webcam::STOPPED));
    let _ = send.finish();
    if let Some(row_id) = tl_row {
        shared.finish_timeline_session(row_id, started_at.elapsed().as_secs().max(1));
    }
    if shared.clear_webcam_stop(&peer, &stopped) {
        sink.ended();
        shared.emit(NodeEvent::Webcam { device: peer, on: false, lost });
    }
}

// ---- The phone ----

pub(crate) async fn handle(shared: &Arc<Shared>, session: &Arc<Session>, env: &Envelope) -> Result<bool> {
    let peer = session.peer;
    let platform = shared.platform.clone();
    match env.t.as_str() {
        types::WEBCAM_START => {
            let options: WebcamStart = env.body()?;
            let reply = if !shared.toggle_on(&peer, TOGGLE) {
                Envelope::error(ErrorCode::Denied, "webcam is off for this device")
            } else if !options.is_valid() {
                Envelope::error(ErrorCode::BadMessage, "invalid webcam options")
            } else if !shared.we_offer(webcam::STREAM) {
                Envelope::error(ErrorCode::Unsupported, "this device doesn't stream a camera")
            } else if let Err(refusal) =
                crate::proximity::check(shared, session, crate::proximity::Trusted::Camera).await
            {
                refusal
            } else {
                match tokio::task::spawn_blocking(move || platform.webcam_requested(&peer, &options))
                    .await
                    .unwrap_or_else(|e| Err(e.to_string()))
                {
                    Ok(()) => Envelope::empty(types::WEBCAM_OK),
                    Err(reason) => {
                        tracing::warn!(reason, "can't ask to start the webcam");
                        Envelope::error(ErrorCode::Internal, "the phone couldn't start the webcam")
                    }
                }
            };
            session.send(reply.reply_to(env.id)).await?;
        }
        types::WEBCAM_STOP => {
            // To a PC that asked and has no video yet, the phone's user said no, or the
            // camera didn't start: it needn't wait any longer.
            if !shared.stop_webcam(&peer) && shared.we_offer(webcam::VIRTUAL) {
                shared.emit(NodeEvent::Webcam { device: peer, on: false, lost: false });
            }
            // Waited for, so a start right after it can't run first and be stopped by it.
            let _ = tokio::task::spawn_blocking(move || platform.webcam_stop_requested(&peer)).await;
            if env.id.is_some() {
                session.send(Envelope::empty(types::OK).reply_to(env.id)).await?;
            }
        }
        types::WEBCAM_KEYFRAME => {
            tokio::task::spawn_blocking(move || platform.webcam_keyframe_requested(&peer));
        }
        types::WEBCAM_CONTROL => {
            let control: WebcamControl = env.body()?;
            let reply = if !shared.toggle_on(&peer, TOGGLE) {
                Envelope::error(ErrorCode::Denied, "webcam is off for this device")
            } else if !control.is_valid() {
                Envelope::error(ErrorCode::BadMessage, "invalid webcam control")
            } else if !shared.we_offer(webcam::CONTROLS) {
                Envelope::error(ErrorCode::Unsupported, "this device doesn't take camera controls")
            } else {
                match tokio::task::spawn_blocking(move || platform.webcam_control_requested(&peer, &control))
                    .await
                {
                    Ok(Ok(controls)) if controls.is_valid() => {
                        Envelope::new(types::WEBCAM_CONTROLS, &controls)?
                    }
                    Ok(Ok(_)) => {
                        Envelope::error(ErrorCode::Internal, "the phone's camera controls are invalid")
                    }
                    Ok(Err(WebcamControlRefusal::NotStreaming)) => {
                        Envelope::error(ErrorCode::Busy, "the camera isn't streaming to this device")
                    }
                    Ok(Err(WebcamControlRefusal::Unsupported)) => {
                        Envelope::error(ErrorCode::Unsupported, "the camera can't do that")
                    }
                    Ok(Err(WebcamControlRefusal::Failed(reason))) => {
                        tracing::warn!(reason, "can't change the webcam's controls");
                        Envelope::error(ErrorCode::Internal, "the phone couldn't change the camera")
                    }
                    Err(e) => {
                        tracing::warn!(%e, "can't change the webcam's controls");
                        Envelope::error(ErrorCode::Internal, "the phone couldn't change the camera")
                    }
                }
            };
            session.send(reply.reply_to(env.id)).await?;
        }
        types::WEBCAM_CONTROLS => {
            // A phone tells its controls by itself; one that is no good is left out.
            let controls: WebcamControls = env.body()?;
            if shared.we_offer(webcam::VIRTUAL) && controls.is_valid() {
                tokio::task::spawn_blocking(move || platform.webcam_controls_reported(&peer, &controls));
            }
        }
        _ => return Ok(false),
    }
    Ok(true)
}

/// Opens a webcam video stream from this phone to a connected PC.
pub(crate) async fn open(shared: &Arc<Shared>, session: &Session) -> Result<MirrorStream> {
    if !shared.toggle_on(&session.peer, TOGGLE) {
        return Err(Error::Denied);
    }
    let (mut send, recv) = session.open_bi().await?;
    let header =
        StreamHeader { svc: webcam::SERVICE.into(), op: webcam::OP_VIDEO.into(), v: webcam::VERSION };
    write_frame(&mut send, &Envelope::new(types::STREAM, &header)?.to_cbor()).await?;
    let on_end = shared
        .record_timeline(crate::timeline::NewTimelineEntry {
            kind: crate::TimelineKind::Session,
            device_id: session.peer,
            device_name: shared.peer_name(&session.peer),
            incoming: false,
            timestamp: crate::now_unix(),
            title: "Phone webcam".into(),
            detail: String::new(),
            target: "webcam".into(),
            size_bytes: 0,
            duration_secs: 0,
            ref_id: None,
        })
        .map(|id| (shared.clone(), id, std::time::Instant::now()));
    Ok(MirrorStream::spawn_stream(send, recv, false, false, on_end, None))
}

impl Shared {
    fn new_webcam_stop(&self, peer: &DeviceId) -> Arc<tokio::sync::Notify> {
        let signal = Arc::new(tokio::sync::Notify::new());
        if let Some(prev) =
            self.webcam_stops.lock().unwrap_or_else(|e| e.into_inner()).insert(*peer, signal.clone())
        {
            prev.notify_one();
        }
        signal
    }

    fn clear_webcam_stop(&self, peer: &DeviceId, signal: &Arc<tokio::sync::Notify>) -> bool {
        let mut stops = self.webcam_stops.lock().unwrap_or_else(|e| e.into_inner());
        if stops.get(peer).is_some_and(|cur| Arc::ptr_eq(cur, signal)) {
            stops.remove(peer);
            true
        } else {
            false
        }
    }

    /// Ends the video coming from `peer`; false when there was none.
    pub(crate) fn stop_webcam(&self, peer: &DeviceId) -> bool {
        let signal = self.webcam_stops.lock().unwrap_or_else(|e| e.into_inner()).get(peer).cloned();
        if let Some(signal) = &signal {
            signal.notify_one();
        }
        signal.is_some()
    }
}
