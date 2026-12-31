// SPDX-License-Identifier: MPL-2.0
//! A call's sound on a PC (`docs/protocol/calls.md` §2.6): the phone carries
//! the other party's voice to the PC (`downlink` stream) and the PC's
//! microphone into the call (`uplink` stream), each its own QUIC stream of
//! 16 kHz mono 16-bit PCM packets, after the PC's `call.audio.start`.
//!
//! The same streams carry a PC's "Test call audio" with no call
//! (`call.audio.test.start`): the PC's microphone goes to the phone's speaker
//! and straight back. It has its own stream ops and stop signals, so a test
//! never touches a call's sound.

use std::sync::Arc;

use iroh::endpoint::{RecvStream, SendStream, VarInt};
use nectarlink_protocol::{
    DeviceId, Envelope, ErrorCode, PacketKind,
    messages::{
        CallAudioAppStart, CallAudioApps, CallAudioStart, CallAudioStop, MirrorAudioConfig, StreamHeader,
        calls, types,
    },
    read_sound_packet, video_packet_header, write_frame,
};

use crate::{Error, MirrorStream, Result, events::NodeEvent, node::Shared, session::Session};

/// The device toggle that lets a call's sound move between these devices.
pub(crate) const TOGGLE: &str = "call_audio";

/// The longest the phone plays a test before it ends it itself. The PC stops
/// its own test sooner; this only covers a PC that never says stop.
const TEST_AT_MOST: std::time::Duration = std::time::Duration::from_secs(90);

/// Whether calls, and their sound moving, are on for `peer`.
fn allowed(shared: &Shared, peer: &DeviceId) -> bool {
    shared.toggle_on(peer, crate::calls::TOGGLE) && shared.toggle_on(peer, TOGGLE)
}

/// Whether a stream's format is the call's: 16 kHz mono.
fn is_call_format(config: &MirrorAudioConfig) -> bool {
    config.is_valid() && config.rate == calls::AUDIO_RATE && config.channels == 1
}

/// Reads a stream's first packet: the call's format, or nothing.
async fn read_config(recv: &mut RecvStream) -> Option<MirrorAudioConfig> {
    match read_sound_packet(recv).await {
        Ok(Some(p)) if p.kind == PacketKind::Config => {
            MirrorAudioConfig::from_cbor(&p.data).ok().filter(is_call_format)
        }
        _ => None,
    }
}

fn refuse(mut send: SendStream, mut recv: RecvStream) {
    let _ = send.reset(VarInt::from_u32(calls::AUDIO_STOPPED));
    let _ = recv.stop(VarInt::from_u32(calls::AUDIO_STOPPED));
}

// ---- The PC ----

/// Asks the phone to carry call `id`'s sound here. The phone answers once
/// its side is ready; the `downlink` stream follows.
pub(crate) async fn start(shared: &Shared, session: &Session, id: String) -> Result<()> {
    if !allowed(shared, &session.peer) {
        return Err(Error::Denied);
    }
    if !shared.store.get_peer(&session.peer)?.is_some_and(|p| p.caps.contains(calls::AUDIO)) {
        return Err(Error::Unsupported);
    }
    // A call's sound comes first: a test in progress ends.
    shared.stop_call_audio_test(&session.peer);
    let env = Envelope::new(types::CALL_AUDIO_START, &CallAudioStart { id })?;
    session.request(env, crate::session::REQUEST_TIMEOUT).await?.expect(types::OK)?;
    Ok(())
}

/// Asks the phone to carry an app's voice chat here, as [`start`].
pub(crate) async fn start_app(shared: &Shared, session: &Session, app: CallAudioAppStart) -> Result<()> {
    if !allowed(shared, &session.peer) {
        return Err(Error::Denied);
    }
    if !shared.store.get_peer(&session.peer)?.is_some_and(|p| p.caps.contains(calls::AUDIO_APP)) {
        return Err(Error::Unsupported);
    }
    shared.stop_call_audio_test(&session.peer);
    let env = Envelope::new(types::CALL_AUDIO_APP_START, &app)?;
    session.request(env, crate::session::REQUEST_TIMEOUT).await?.expect(types::OK)?;
    Ok(())
}

/// The apps in a voice chat on the phone now; none from a phone that doesn't say.
pub(crate) async fn apps(shared: &Shared, session: &Session) -> Result<CallAudioApps> {
    if !allowed(shared, &session.peer) {
        return Err(Error::Denied);
    }
    if !shared.store.get_peer(&session.peer)?.is_some_and(|p| p.caps.contains(calls::AUDIO_APP)) {
        return Ok(CallAudioApps::default());
    }
    let env = Envelope::empty(types::CALL_AUDIO_APPS);
    let apps: CallAudioApps =
        session.request(env, crate::session::REQUEST_TIMEOUT).await?.expect_body(types::CALL_AUDIO_APPS)?;
    if !apps.is_valid() {
        return Err(Error::Protocol("invalid voice chat list".into()));
    }
    Ok(apps)
}

pub(crate) async fn stop(session: &Session) -> Result<()> {
    session.send(Envelope::empty(types::CALL_AUDIO_STOP)).await
}

/// The phone stopped carrying the call's sound by itself while the call went
/// on (its system stopped letting it reach the sound): tells the PC why, so it
/// says so instead of going quiet. Older PCs read it as a plain stop, and
/// skip the detail.
pub(crate) async fn lost(session: &Session, body: &CallAudioStop) -> Result<()> {
    session.send(Envelope::new(types::CALL_AUDIO_STOP, body)?).await
}

/// The phone opened its `downlink` stream (header already read). The
/// platform's sink takes it only while this PC asked for the call's sound.
pub(crate) async fn receive_downlink(
    shared: Arc<Shared>,
    peer: DeviceId,
    send: SendStream,
    mut recv: RecvStream,
) {
    if !allowed(&shared, &peer) {
        return refuse(send, recv);
    }
    let Some(sink) = shared.platform.call_audio_sink(&peer) else {
        return refuse(send, recv);
    };
    let Some(config) = read_config(&mut recv).await else {
        tracing::warn!("a phone sent call sound in a format this PC doesn't take");
        return refuse(send, recv);
    };
    sink.config(config);
    pump(&shared, peer, send, recv, |time_us, data| sink.audio(time_us, data)).await;
    sink.ended();
}

// ---- The phone ----

pub(crate) async fn handle(shared: &Arc<Shared>, session: &Arc<Session>, env: &Envelope) -> Result<bool> {
    let peer = session.peer;
    let platform = shared.platform.clone();
    match env.t.as_str() {
        types::CALL_AUDIO_START => {
            let start: CallAudioStart = env.body()?;
            let reply = if !allowed(shared, &peer) {
                Envelope::error(ErrorCode::Denied, "calls are off for this device")
            } else if !shared.we_offer(calls::AUDIO) {
                Envelope::error(ErrorCode::Unsupported, "this phone doesn't carry a call's sound")
            } else if !start.is_valid()
                || !shared.calls.find(&start.id).is_some_and(|c| c.state == calls::ACTIVE)
            {
                Envelope::error(ErrorCode::NotFound, "no such call in progress")
            } else if shared.call_audio_was_lost(&start.id) {
                // The phone already lost this call's sound once: asking again would only
                // flip it back a moment later, as it did on a TECNO Spark 30 Pro (#1343).
                tracing::info!("the call's sound stays on the phone: it was lost once this call");
                Envelope::error(
                    ErrorCode::Unsupported,
                    "this phone stopped letting NectarLink reach this call's sound",
                )
            } else {
                // A call's sound comes first: a test in progress ends.
                shared.stop_call_audio_test(&peer);
                let call = start.id.clone();
                match tokio::task::spawn_blocking(move || platform.call_audio_requested(&peer, &start.id))
                    .await
                    .unwrap_or_else(|e| Err(e.to_string()))
                {
                    Ok(()) => {
                        shared.call_audio_app.store(false, std::sync::atomic::Ordering::Relaxed);
                        carried(shared, peer, Some(call)).await
                    }
                    Err(reason) => {
                        tracing::warn!(reason, "can't carry the call's sound");
                        Envelope::error(ErrorCode::Unsupported, "the phone can't reach the call's sound")
                    }
                }
            };
            session.send(reply.reply_to(env.id)).await?;
        }
        types::CALL_AUDIO_APP_START => {
            let start: CallAudioAppStart = env.body()?;
            let reply = if !allowed(shared, &peer) {
                Envelope::error(ErrorCode::Denied, "calls are off for this device")
            } else if !shared.we_offer(calls::AUDIO_APP) {
                Envelope::error(ErrorCode::Unsupported, "this phone doesn't carry an app's voice chat")
            } else if !start.is_valid() {
                Envelope::error(ErrorCode::BadMessage, "invalid request")
            } else if start.call.as_ref().is_some_and(|id| {
                !shared.calls.find(id).is_some_and(|c| c.state == calls::ACTIVE && c.app.is_some())
            }) {
                Envelope::error(ErrorCode::NotFound, "no such app call in progress")
            } else {
                shared.stop_call_audio_test(&peer);
                let call = start.call.clone();
                let asked = tokio::task::spawn_blocking(move || {
                    platform.call_audio_app_requested(&peer, start.package.as_deref(), start.call.as_deref())
                })
                .await
                .unwrap_or_else(|e| Err(e.to_string()));
                match asked {
                    Ok(()) => {
                        shared.call_audio_app.store(true, std::sync::atomic::Ordering::Relaxed);
                        carried(shared, peer, call).await
                    }
                    Err(reason) => {
                        tracing::warn!(reason, "can't carry the app's voice chat");
                        Envelope::error(ErrorCode::Unsupported, "the phone can't reach the app's sound")
                    }
                }
            };
            session.send(reply.reply_to(env.id)).await?;
        }
        types::CALL_AUDIO_APPS => {
            let reply = if !allowed(shared, &peer) {
                Envelope::error(ErrorCode::Denied, "calls are off for this device")
            } else if !shared.we_offer(calls::AUDIO_APP) {
                Envelope::error(ErrorCode::Unsupported, "this phone doesn't list voice chats")
            } else {
                let mut apps = tokio::task::spawn_blocking(move || platform.call_audio_apps(&peer))
                    .await
                    .unwrap_or_default();
                apps.apps.truncate(calls::MAX_AUDIO_APPS);
                if apps.is_valid() {
                    Envelope::new(types::CALL_AUDIO_APPS, &apps)?
                } else {
                    Envelope::error(ErrorCode::BadMessage, "invalid voice chat list")
                }
            };
            session.send(reply.reply_to(env.id)).await?;
        }
        types::CALL_AUDIO_STOP => {
            // Either side: the phone stops carrying the sound, the PC stops playing it.
            // A body that doesn't read is a plain stop, as from older devices.
            let body = env.body::<CallAudioStop>().unwrap_or_default();
            shared.stop_call_audio(&peer);
            shared.sound_not_carried(&peer);
            if body.lost() {
                tracing::info!(
                    detail = body.detail().unwrap_or("none"),
                    "the phone lost the call's sound while the call went on"
                );
                tokio::task::spawn_blocking(move || platform.call_audio_lost(&peer));
            } else {
                // Waited for, so a start right after it can't run first and be stopped by it.
                let _ = tokio::task::spawn_blocking(move || platform.call_audio_stop_requested(&peer)).await;
            }
            if env.id.is_some() {
                session.send(Envelope::empty(types::OK).reply_to(env.id)).await?;
            }
        }
        types::CALL_AUDIO_TEST_START => {
            let reply = if !allowed(shared, &peer) {
                Envelope::error(ErrorCode::Denied, "calls are off for this device")
            } else if !shared.we_offer(calls::AUDIO_TEST) {
                Envelope::error(ErrorCode::Unsupported, "this phone doesn't loop a test sound back")
            } else if shared.call_audio_stops.lock().unwrap_or_else(|e| e.into_inner()).contains_key(&peer)
                || shared.calls.get().is_some()
            {
                // A call is ringing or under way: the test would cut into it.
                Envelope::error(ErrorCode::Busy, "the phone is on a call")
            } else {
                shared.arm_call_audio_test(&peer);
                Envelope::empty(types::OK)
            };
            session.send(reply.reply_to(env.id)).await?;
        }
        types::CALL_AUDIO_TEST_STOP => {
            shared.stop_call_audio_test(&peer);
            if env.id.is_some() {
                session.send(Envelope::empty(types::OK).reply_to(env.id)).await?;
            }
        }
        _ => return Ok(false),
    }
    Ok(true)
}

/// The phone's platform took on the sound for `peer`, of the call `call` or of a voice chat: the
/// answer to its `call.audio.start`. The call can have ended while the platform got ready, as
/// hanging up doesn't wait for that. Then the sound stops again.
async fn carried(shared: &Arc<Shared>, peer: DeviceId, call: Option<String>) -> Envelope {
    shared.sound_carried(peer, call.clone());
    // Looked at after it's noted, so an end from here on takes the note away.
    if call.is_none_or(|id| shared.calls.find(&id).is_some()) {
        return Envelope::empty(types::OK);
    }
    shared.sound_not_carried(&peer);
    let platform = shared.platform.clone();
    let _ = tokio::task::spawn_blocking(move || platform.call_audio_stop_requested(&peer)).await;
    Envelope::error(ErrorCode::NotFound, "the call is over")
}

/// The PC opened its `uplink` stream (header already read): its microphone,
/// handed on as [`NodeEvent::CallAudioUplink`] for the phone to put into the call.
/// Only while the phone carries a call's sound for that PC, which it asks for first.
pub(crate) async fn receive_uplink(
    shared: Arc<Shared>,
    peer: DeviceId,
    send: SendStream,
    mut recv: RecvStream,
) {
    let offers = shared.we_offer(calls::AUDIO) || shared.we_offer(calls::AUDIO_APP);
    // Only for a call or a voice chat this phone agreed to carry to that PC.
    if !allowed(&shared, &peer) || !offers || !shared.carries_sound_for(&peer) {
        return refuse(send, recv);
    }
    if read_config(&mut recv).await.is_none() {
        tracing::warn!("a PC sent its microphone in a format the call doesn't take");
        return refuse(send, recv);
    }
    let events = shared.clone();
    pump(&shared, peer, send, recv, move |_, pcm| {
        events.emit(NodeEvent::CallAudioUplink { device: peer, pcm })
    })
    .await;
}

// ---- Both ----

/// Opens this device's side of the call's sound: `downlink` from a phone,
/// `uplink` from a PC. Write a config packet first, then the sound.
pub(crate) async fn open(shared: &Arc<Shared>, session: &Session, uplink: bool) -> Result<MirrorStream> {
    if !allowed(shared, &session.peer) {
        return Err(Error::Denied);
    }
    let (mut send, recv) = session.open_bi().await?;
    let op = if uplink { calls::OP_UPLINK } else { calls::OP_DOWNLINK };
    write_stream_header(&mut send, op).await?;
    Ok(MirrorStream::spawn_stream(send, recv, true, false, None, None))
}

/// Hands each sound packet on until the stream ends or `call.audio.stop`.
async fn pump(
    shared: &Arc<Shared>,
    peer: DeviceId,
    send: SendStream,
    recv: RecvStream,
    audio: impl FnMut(u64, Vec<u8>),
) {
    let stopped = shared.new_call_audio_stop(&peer);
    pump_until(&stopped, send, recv, audio).await;
    shared.clear_call_audio_stop(&peer, &stopped);
}

/// [`pump`] until `stopped` fires.
async fn pump_until(
    stopped: &tokio::sync::Notify,
    mut send: SendStream,
    recv: RecvStream,
    mut audio: impl FnMut(u64, Vec<u8>),
) {
    let mut recv = tokio::io::BufReader::with_capacity(16 * 1024, recv);
    loop {
        let packet = tokio::select! {
            _ = stopped.notified() => break,
            packet = read_sound_packet(&mut recv) => packet,
        };
        match packet {
            Ok(Some(p)) if p.kind == PacketKind::Config => {
                if !MirrorAudioConfig::from_cbor(&p.data).is_ok_and(|c| is_call_format(&c)) {
                    break;
                }
            }
            Ok(Some(p)) => audio(p.time_us, p.data),
            Ok(None) => break,
            Err(e) => {
                tracing::debug!(error = %e, "call sound stream ended");
                break;
            }
        }
    }
    let _ = recv.into_inner().stop(VarInt::from_u32(calls::AUDIO_STOPPED));
    let _ = send.finish();
}

// ---- The test: no call, the PC's microphone to the phone and back ----

/// Asks the phone for a test: it plays what the PC sends and sends it back.
/// Then open the PC's side with [`open_test`]; the phone's side arrives
/// through [`Platform::call_audio_test_sink`](crate::Platform::call_audio_test_sink).
pub(crate) async fn test_start(shared: &Shared, session: &Session) -> Result<()> {
    if !allowed(shared, &session.peer) {
        return Err(Error::Denied);
    }
    if !shared.store.get_peer(&session.peer)?.is_some_and(|p| p.caps.contains(calls::AUDIO_TEST)) {
        return Err(Error::Unsupported);
    }
    shared.arm_call_audio_test(&session.peer);
    let asked = session
        .request(Envelope::empty(types::CALL_AUDIO_TEST_START), crate::session::REQUEST_TIMEOUT)
        .await
        .and_then(|reply| Ok(reply.expect(types::OK).map(drop)?));
    if asked.is_err() {
        shared.stop_call_audio_test(&session.peer);
    }
    asked
}

pub(crate) async fn test_stop(session: &Session) -> Result<()> {
    session.send(Envelope::empty(types::CALL_AUDIO_TEST_STOP)).await
}

/// Opens the PC's microphone stream of a test the phone agreed to.
pub(crate) async fn open_test(shared: &Arc<Shared>, session: &Session) -> Result<MirrorStream> {
    if !allowed(shared, &session.peer) {
        return Err(Error::Denied);
    }
    if shared.call_audio_test_signal(&session.peer).is_none() {
        return Err(Error::NotFound);
    }
    let (mut send, recv) = session.open_bi().await?;
    write_stream_header(&mut send, calls::OP_TEST_UPLINK).await?;
    Ok(MirrorStream::spawn_stream(send, recv, true, false, None, None))
}

async fn write_stream_header(send: &mut SendStream, op: &str) -> Result<()> {
    let header = StreamHeader { svc: calls::AUDIO_SERVICE.into(), op: op.into(), v: calls::AUDIO_VERSION };
    write_frame(send, &Envelope::new(types::STREAM, &header)?.to_cbor()).await?;
    Ok(())
}

/// The PC's `test-uplink` stream arrived at the phone (header already read):
/// each packet goes to the phone's speaker ([`NodeEvent::CallAudioTestUplink`])
/// and straight back down a `test-downlink` stream, as it came.
pub(crate) async fn receive_test_uplink(
    shared: Arc<Shared>,
    peer: DeviceId,
    mut send: SendStream,
    mut recv: RecvStream,
) {
    let Some(stopped) = shared.call_audio_test_signal(&peer) else { return refuse(send, recv) };
    if !allowed(&shared, &peer) || !shared.we_offer(calls::AUDIO_TEST) {
        return refuse(send, recv);
    }
    let Some(config) = read_config(&mut recv).await else {
        tracing::warn!("a PC sent a test sound in a format the call doesn't take");
        return refuse(send, recv);
    };
    let Some(session) = shared.session(&peer) else { return refuse(send, recv) };
    let Ok((mut echo, echo_recv)) = session.open_bi().await else { return refuse(send, recv) };
    let opened = async {
        write_stream_header(&mut echo, calls::OP_TEST_DOWNLINK).await?;
        write_packet(&mut echo, PacketKind::Config, 0, &config.to_cbor()).await
    }
    .await;
    if opened.is_err() {
        return refuse(send, recv);
    }
    let at_most = tokio::time::sleep(TEST_AT_MOST);
    tokio::pin!(at_most);
    loop {
        let packet = tokio::select! {
            _ = stopped.notified() => break,
            () = &mut at_most => break,
            packet = read_sound_packet(&mut recv) => packet,
        };
        match packet {
            Ok(Some(p)) if p.kind == PacketKind::Config => {
                if !MirrorAudioConfig::from_cbor(&p.data).is_ok_and(|c| is_call_format(&c)) {
                    break;
                }
            }
            Ok(Some(p)) => {
                shared.emit(NodeEvent::CallAudioTestUplink { device: peer, pcm: p.data.clone() });
                // Waits if the PC isn't reading: a test needs no more than that.
                let sent = tokio::select! {
                    _ = stopped.notified() => break,
                    () = &mut at_most => break,
                    sent = write_packet(&mut echo, PacketKind::Frame, p.time_us, &p.data) => sent,
                };
                if sent.is_err() {
                    break;
                }
            }
            Ok(None) | Err(_) => break,
        }
    }
    shared.emit(NodeEvent::CallAudioTestEnded { device: peer });
    let _ = recv.stop(VarInt::from_u32(calls::AUDIO_STOPPED));
    let _ = send.finish();
    let _ = echo.finish();
    drop(echo_recv);
    shared.clear_call_audio_test(&peer, &stopped);
}

async fn write_packet(send: &mut SendStream, kind: PacketKind, time_us: u64, data: &[u8]) -> Result<()> {
    let header = video_packet_header(kind, time_us, data.len())?;
    send.write_all(&header).await.map_err(crate::error::net)?;
    send.write_all(data).await.map_err(crate::error::net)?;
    Ok(())
}

/// The phone's `test-downlink` stream arrived at the PC (header already
/// read): the PC's own sound back, for its call output. The platform's sink
/// takes it only while this PC asked for a test.
pub(crate) async fn receive_test_downlink(
    shared: Arc<Shared>,
    peer: DeviceId,
    send: SendStream,
    mut recv: RecvStream,
) {
    let Some(stopped) = shared.call_audio_test_signal(&peer) else { return refuse(send, recv) };
    if !allowed(&shared, &peer) {
        return refuse(send, recv);
    }
    let Some(sink) = shared.platform.call_audio_test_sink(&peer) else { return refuse(send, recv) };
    let Some(config) = read_config(&mut recv).await else {
        tracing::warn!("a phone sent a test sound in a format this PC doesn't take");
        return refuse(send, recv);
    };
    sink.config(config);
    pump_until(&stopped, send, recv, |time_us, data| sink.audio(time_us, data)).await;
    sink.ended();
    shared.clear_call_audio_test(&peer, &stopped);
}

impl Shared {
    fn new_call_audio_stop(&self, peer: &DeviceId) -> Arc<tokio::sync::Notify> {
        let signal = Arc::new(tokio::sync::Notify::new());
        // A PC has one stream in (downlink), a phone one (uplink): a new one replaces the old.
        if let Some(prev) =
            self.call_audio_stops.lock().unwrap_or_else(|e| e.into_inner()).insert(*peer, signal.clone())
        {
            prev.notify_one();
        }
        signal
    }

    fn clear_call_audio_stop(&self, peer: &DeviceId, signal: &Arc<tokio::sync::Notify>) {
        let mut stops = self.call_audio_stops.lock().unwrap_or_else(|e| e.into_inner());
        if stops.get(peer).is_some_and(|cur| Arc::ptr_eq(cur, signal)) {
            stops.remove(peer);
        }
    }

    /// A test with `peer` begins (either side): its streams are taken from
    /// now on, and an earlier test ends.
    pub(crate) fn arm_call_audio_test(&self, peer: &DeviceId) {
        let signal = Arc::new(tokio::sync::Notify::new());
        let prev = self.call_audio_tests.lock().unwrap_or_else(|e| e.into_inner()).insert(*peer, signal);
        if let Some(prev) = prev {
            prev.notify_one();
        }
    }

    /// The stop signal of the test under way with `peer`, if any.
    fn call_audio_test_signal(&self, peer: &DeviceId) -> Option<Arc<tokio::sync::Notify>> {
        self.call_audio_tests.lock().unwrap_or_else(|e| e.into_inner()).get(peer).cloned()
    }

    fn clear_call_audio_test(&self, peer: &DeviceId, signal: &Arc<tokio::sync::Notify>) {
        let mut tests = self.call_audio_tests.lock().unwrap_or_else(|e| e.into_inner());
        if tests.get(peer).is_some_and(|cur| Arc::ptr_eq(cur, signal)) {
            tests.remove(peer);
        }
    }

    /// Ends the test with `peer`, if any.
    pub(crate) fn stop_call_audio_test(&self, peer: &DeviceId) {
        if let Some(signal) = self.call_audio_tests.lock().unwrap_or_else(|e| e.into_inner()).remove(peer) {
            signal.notify_one();
        }
    }

    /// Ends every test under way.
    pub(crate) fn stop_call_audio_tests(&self) {
        let tests = std::mem::take(&mut *self.call_audio_tests.lock().unwrap_or_else(|e| e.into_inner()));
        for signal in tests.into_values() {
            signal.notify_one();
        }
    }

    /// On a phone: it lost the sound of the call in progress while the call
    /// went on, so that call stays on the phone ([`Shared::call_audio_was_lost`]).
    pub(crate) fn call_audio_lost_now(&self) {
        if self.call_audio_app.load(std::sync::atomic::Ordering::Relaxed) {
            return;
        }
        let call = self.calls.phone_call().map(|c| c.id);
        *self.call_audio_lost.lock().unwrap_or_else(|e| e.into_inner()) = call;
    }

    /// Whether the phone lost call `id`'s sound once already: its system
    /// doesn't let the sound stay on a PC, so moving it again would only flip
    /// back. Another call tries afresh.
    pub(crate) fn call_audio_was_lost(&self, id: &str) -> bool {
        self.call_audio_lost.lock().unwrap_or_else(|e| e.into_inner()).as_deref() == Some(id)
    }

    /// On a phone: it agreed to carry sound for `peer`, of the call `call` or of a voice chat.
    fn sound_carried(&self, peer: DeviceId, call: Option<String>) {
        self.call_audio_carried.lock().unwrap_or_else(|e| e.into_inner()).insert(peer, call);
    }

    fn carries_sound_for(&self, peer: &DeviceId) -> bool {
        self.call_audio_carried.lock().unwrap_or_else(|e| e.into_inner()).contains_key(peer)
    }

    pub(crate) fn sound_not_carried(&self, peer: &DeviceId) {
        self.call_audio_carried.lock().unwrap_or_else(|e| e.into_inner()).remove(peer);
    }

    /// The phone's call `id` ended: no PC sends sound into it any more.
    pub(crate) fn sound_ended_with(&self, id: &str) {
        self.call_audio_carried
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|_, call| call.as_deref() != Some(id));
    }

    /// Ends the call sound arriving from `peer`, if any.
    pub(crate) fn stop_call_audio(&self, peer: &DeviceId) {
        if let Some(signal) = self.call_audio_stops.lock().unwrap_or_else(|e| e.into_inner()).get(peer) {
            signal.notify_one();
        }
    }
}
