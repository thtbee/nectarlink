// SPDX-License-Identifier: MPL-2.0

use super::*;

/// The control stream goes out before media streams ([`crate::mirror`]):
/// with a few app windows filling the link, heartbeats queued behind video
/// timed out and closed a live session.
const CONTROL_PRIORITY: i32 = 8;
const _: () = assert!(
    CONTROL_PRIORITY > crate::mirror::AUDIO_PRIORITY && CONTROL_PRIORITY > crate::mirror::VIDEO_PRIORITY
);

/// Control-stream buffers are reused from frame to frame. One that grew past
/// this for a large message (a notification with a big icon, a long file
/// offer) is let go, so a session doesn't keep up to 1 MiB pinned.
pub(super) const FRAME_SCRATCH_SHRINK_CAP: usize = 64 * 1024;
pub(super) const FRAME_SCRATCH_INIT_CAP: usize = 4096;

pub(super) async fn writer(
    session: &Session,
    mut send: SendStream,
    mut outbox: mpsc::Receiver<Envelope>,
    weak: &Weak<Shared>,
) {
    #[cfg(not(feature = "test-support"))]
    let _ = weak;
    let _ = send.set_priority(CONTROL_PRIORITY);
    let mut buf = Vec::with_capacity(FRAME_SCRATCH_INIT_CAP);
    let mut repeats = crate::traffic::RepeatGuard::default();
    while let Some(env) = outbox.recv().await {
        session.written.fetch_add(1, Ordering::Relaxed);
        if let Some(start) = encode_outgoing_into(&env, &mut buf) {
            if env.re.is_none()
                && let Some(id) = env.id
            {
                #[cfg(feature = "test-support")]
                if let Some(shared) = weak.upgrade() {
                    shared.holds.pass(&format!("write:{}", env.t)).await;
                }
                // Its asker stopped waiting (the time ran out): it never
                // goes out, so the asker can tell it's safe to send again.
                if !session.take_request(id) {
                    continue;
                }
            }
            let frame = &buf[start..];
            let rpc = env.id.is_some() || env.re.is_some();
            if !repeats.allow(&env.t, rpc, frame, Instant::now()) {
                continue;
            }
            session.traffic.sent(&env.t, frame.len());
            // Piece by piece, so a large message on a slow link counts as it goes.
            let mut rest = frame;
            while !rest.is_empty() {
                match send.write(rest).await {
                    Ok(taken) => {
                        rest = &rest[taken..];
                        session.written.fetch_add(1, Ordering::Relaxed);
                    }
                    Err(e) => {
                        tracing::debug!(error = %e, "control stream write failed");
                        return;
                    }
                }
            }
        } else if let Some(answer) = unsent_request_answer(&env) {
            // The asker hears at once instead of waiting out its timeout.
            let _ = session.complete(answer);
        }
        if buf.capacity() > FRAME_SCRATCH_SHRINK_CAP {
            buf = Vec::with_capacity(FRAME_SCRATCH_INIT_CAP);
        }
    }
    let _ = send.finish();
}

/// Puts the frame that goes out for `env` into `buf` and returns where in
/// `buf` it starts. One too large for a frame would be refused before a byte
/// is written, and ending the writer for it would drop the whole session:
/// it's left out instead (`None`), and a reply becomes an error the asker
/// hears at once.
pub(super) fn encode_outgoing_into(env: &Envelope, buf: &mut Vec<u8>) -> Option<usize> {
    if let Some(start) = frame_in_place(env, buf) {
        return Some(start);
    }
    let size = buf.len() - MAX_FRAME_PREFIX_LEN;
    tracing::warn!(t = %env.t, size, "a message too large to send was left out");
    let reply = Envelope::error(ErrorCode::FrameTooLarge, "the answer is too large").reply_to(Some(env.re?));
    frame_in_place(&reply, buf)
}

/// What a request left out for being too large is answered with, locally:
/// the error the other side would give. `None` for anything but a request.
pub(super) fn unsent_request_answer(env: &Envelope) -> Option<Envelope> {
    if env.re.is_some() {
        return None;
    }
    Some(Envelope::error(ErrorCode::FrameTooLarge, "the request is too large").reply_to(Some(env.id?)))
}

/// Writes `env` into `buf` behind room for the longest length prefix, then
/// writes its prefix just in front of it, so the frame goes out in one write.
/// Returns where the frame starts, or `None` if it's too large for a frame.
fn frame_in_place(env: &Envelope, buf: &mut Vec<u8>) -> Option<usize> {
    buf.clear();
    buf.resize(MAX_FRAME_PREFIX_LEN, 0);
    env.write_cbor(buf);
    let mut prefix = [0u8; MAX_FRAME_PREFIX_LEN];
    let prefix_len = encode_frame_prefix(buf.len() - MAX_FRAME_PREFIX_LEN, &mut prefix).ok()?;
    let start = MAX_FRAME_PREFIX_LEN - prefix_len;
    buf[start..MAX_FRAME_PREFIX_LEN].copy_from_slice(&prefix[..prefix_len]);
    Some(start)
}

/// The payload of the frame that goes out for `env`.
#[cfg(test)]
pub(super) fn outgoing_frame(env: &Envelope) -> Option<Vec<u8>> {
    let mut buf = Vec::new();
    let start = encode_outgoing_into(env, &mut buf)?;
    let (payload, used) = nectarlink_protocol::decode_frame(&buf[start..]).ok()??;
    assert_eq!(start + used, buf.len(), "exactly one frame");
    Some(payload.to_vec())
}

/// Concurrent incoming data streams allowed from one peer at a time.
const MAX_INCOMING_STREAMS: usize = 32;

/// Streams the other device opens (file transfers), each handled on its own.
pub(super) async fn streams(session: &Arc<Session>, shared: &Weak<Shared>) {
    let limit = Arc::new(tokio::sync::Semaphore::new(MAX_INCOMING_STREAMS));
    while let Ok((mut send, recv)) = session.conn.accept_bi().await {
        session.touch_rx();
        session.traffic.received(crate::traffic::STREAM, 0);
        if session.on_bluetooth() {
            let _ = send.reset(VarInt::from_u32(ErrorCode::Unsupported.close_code()));
            continue;
        }
        let Some(shared) = shared.upgrade() else { return };
        let Ok(permit) = limit.clone().acquire_owned().await else { return };
        let session = session.clone();
        tokio::spawn(async move {
            crate::transfer::accept_stream(shared, session, send, recv).await;
            drop(permit);
        });
    }
}

pub(super) async fn datagrams(session: &Arc<Session>, shared: &Weak<Shared>) {
    loop {
        match session.conn.read_datagram().await {
            Ok(bytes) => {
                session.touch_rx();
                session.traffic.received(crate::traffic::DATAGRAM, bytes.len());
                if session.on_bluetooth() {
                    continue;
                }
                let Some(shared) = shared.upgrade() else { return };
                if bytes.len() > 10 && &bytes[0..4] == b"NLPA" {
                    let sample_rate = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);
                    let channels = bytes[8];
                    let pcm = bytes[10..].to_vec();
                    // The same sound as `audio.pcm`, with its rules.
                    if shared.takes_message(&session.peer, types::AUDIO_PCM)
                        && shared.toggle_on(&session.peer, crate::media::TOGGLE)
                        && pcm_frame_ok(sample_rate, channels, pcm.len())
                    {
                        shared.emit(NodeEvent::PcAudioFrame {
                            device: session.peer,
                            sample_rate,
                            channels,
                            pcm,
                        });
                    }
                } else if bytes.first() == Some(&nectarlink_protocol::pointer::DATAGRAM_TAG) {
                    // Held back where it's done, during a prompt: it has to be counted.
                    crate::pointer::handle_datagram(session, &bytes);
                } else if shared.secure_desktop.holds_input() {
                    // As `State::refuses` does for messages.
                } else if bytes.first() == Some(&nectarlink_protocol::pen::DATAGRAM_TAG) {
                    crate::pen::handle_datagram(&shared, session, &bytes);
                } else {
                    crate::remote::handle_datagram(&shared, session.peer, &bytes);
                }
            }
            Err(_) => {
                // If datagrams aren't available on this connection, stay parked
                // until the session ends rather than tearing it down.
                std::future::pending::<()>().await;
            }
        }
    }
}

/// How long a session has to show it's still there after a network change.
const REACHABLE_WITHIN: Duration = Duration::from_millis(2000);

/// After a network change: closes `session` if this network no longer allows
/// it, or if it's gone. Once an address went away, it has [`REACHABLE_WITHIN`]
/// to answer. With the same ones as before there's no reason to think it's
/// gone, and right after a wake its first answer can take longer: then it has
/// as long as at any heartbeat. One that only added addresses isn't asked (#1418).
pub(crate) async fn probe_after_network_change(
    shared: &Arc<Shared>,
    session: &Arc<Session>,
    change: NetworkChange,
) {
    if !session.is_alive() {
        return;
    }
    if !shared.is_connection_allowed(&session.conn).await {
        tracing::info!(
            peer = %session.peer.short(),
            paths = %shared.path_kinds(&session.conn),
            "closing non-LAN session after network change"
        );
        session.close(CLOSE_NORMAL, shared.path_refusal(&session.peer));
        return;
    }
    // A network change doesn't touch a Bluetooth link, and its round trip
    // often takes longer than this probe waits: an idle link wakes slowly,
    // and the answer can be queued behind a larger message. The probe closed
    // a working link each time either device saw a network event, so the
    // heartbeat, which allows for a slow link, watches it instead (#1220).
    if change == NetworkChange::Added || session.on_bluetooth() {
        return;
    }
    if change == NetworkChange::Same {
        probe(session, &Arc::downgrade(shared), Instant::now()).await;
        return;
    }
    let probe_start = Instant::now();
    let Ok(ping) = Envelope::new(types::PING, &Ping { ts: 0 }) else { return };
    let mut asked = std::pin::pin!(session.request(ping, REACHABLE_WITHIN));
    let early = tokio::time::timeout(REACHABLE_WITHIN / 2, &mut asked).await;
    // Counted from halfway: what comes in first may have been on its way since
    // before the change.
    let received = received_bytes(session);
    let answered = match early {
        Ok(answer) => answer.is_ok(),
        Err(_) => asked.await.is_ok(),
    };
    // No answer, but the peer's packets are arriving, as in [`probe`]: a phone
    // mirroring or sending a file has the answer queued behind that, and closing
    // the session here ended the mirroring at every change (#1615).
    if !answered && !session.rx_since(probe_start) && received_bytes(session) <= received {
        tracing::info!(peer = %session.peer.short(), "closing unreachable session after network change");
        session.close(CLOSE_NORMAL, NETWORK_LOST);
    }
}

/// Once a minute, says in the log what the control stream carried by message
/// type, with the whole connection's bytes beside it (the difference is
/// mirroring, sound, files and the like on their own streams). Types and
/// counts only ([`crate::traffic`]).
pub(super) async fn report_traffic(session: &Session) {
    let mut interval = tokio::time::interval(crate::traffic::REPORT_EVERY);
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    interval.tick().await;
    let stats = session.conn.stats();
    let (mut udp_tx, mut udp_rx) = (stats.udp_tx.bytes, stats.udp_rx.bytes);
    loop {
        interval.tick().await;
        let stats = session.conn.stats();
        let (link_out, link_in) =
            (stats.udp_tx.bytes.saturating_sub(udp_tx), stats.udp_rx.bytes.saturating_sub(udp_rx));
        (udp_tx, udp_rx) = (stats.udp_tx.bytes, stats.udp_rx.bytes);
        let kinds = session.traffic.take_minute();
        let (sent, received, top) = crate::traffic::summary(&kinds);
        let busy = crate::traffic::is_busy(&[sent, received, link_out, link_in]);
        if top.is_empty() && !busy {
            continue;
        }
        // The activity log writes numbers and the `t` field as they are.
        macro_rules! at_level {
            ($level:ident) => {{
                tracing::$level!(peer = %session.peer.short(), sent, received, link_out, link_in, "link traffic in the last minute");
                for k in top {
                    tracing::$level!(
                        peer = %session.peer.short(),
                        t = %k.kind,
                        sent = k.sent,
                        sent_bytes = k.sent_bytes,
                        received = k.received,
                        received_bytes = k.received_bytes,
                        "link traffic by kind"
                    );
                }
            }};
        }
        if busy {
            at_level!(info);
        } else {
            at_level!(debug);
        }
    }
}

pub(super) async fn heartbeat(session: &Arc<Session>, shared: &Weak<Shared>) {
    let started = Instant::now();
    let mut interval = tokio::time::interval(EVIDENCE_WINDOW);
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let rtt_every = (HEARTBEAT_INTERVAL.as_millis() / EVIDENCE_WINDOW.as_millis()).max(1) as u64;
    let mut ticks: u64 = 0;
    let mut last = Carried::of(session);
    // A resting link sent something that gets an answer, and the last look found none yet.
    let mut waiting = false;
    loop {
        let look = tokio::select! {
            _ = interval.tick() => true,
            () = session.rest_changed() => false,
        };
        let mut may_rest = false;
        if let Some(shared) = shared.upgrade() {
            session.tell_screen(&shared).await;
            may_rest = session.may_rest(&shared);
        }
        if !look {
            // If it may rest now, the next quiet look does that. If not (a screen came on,
            // or something here waits for the peer to disconnect), it's lively again now,
            // and asks at once whether the peer is still there: while it rested, that
            // could have gone unnoticed.
            if !may_rest && session.set_rest(false) {
                if !probe(session, shared, started).await {
                    return;
                }
                waiting = false;
                last = Carried::of(session);
            }
            continue;
        }
        ticks += 1;
        // Every look: a session that moved off the LAN while that isn't
        // allowed closes, whether or not anything is sent.
        if let Some(shared_arc) = shared.upgrade()
            && !shared_arc.is_connection_allowed(&session.conn).await
        {
            tracing::info!(
                peer = %session.peer.short(),
                paths = %shared_arc.path_kinds(&session.conn),
                "closing session on disallowed non-LAN path"
            );
            session.close(CLOSE_NORMAL, shared_arc.path_refusal(&session.peer));
            return;
        }
        if session.may_be_stuck() && !answers(session, started).await {
            tracing::info!(peer = %session.peer.short(), "nothing is read any more; closing a stuck session");
            session.close(CLOSE_NORMAL, STUCK);
            return;
        }
        let now = Carried::of(session);
        let before = std::mem::replace(&mut last, now);
        let resting = session.is_resting();
        if ticks > 1
            && let Some(shared) = shared.upgrade()
        {
            session.settle_rest(&shared, now.quiet_since(before));
        }
        // The first look checks the new session end to end; after that, the
        // peer's packets arriving are enough, and only silence is probed.
        if ticks > 1 && now.heard_since(before) {
            waiting = false;
            if ticks.is_multiple_of(rtt_every)
                && let Some(rtt) = transport_rtt_ms(session)
            {
                set_rtt(session, shared, rtt);
            }
            continue;
        }
        if ticks > 1 {
            match silence(resting, now.asked_since(before), waiting) {
                Silence::Expected => continue,
                Silence::Waiting => {
                    waiting = true;
                    continue;
                }
                Silence::Probe => waiting = false,
            }
        }
        if !probe(session, shared, started).await {
            return;
        }
        last = Carried::of(session);
    }
}

/// Whether the control stream still moves both ways: an answer to a ping, or anything
/// else read meanwhile.
async fn answers(session: &Arc<Session>, started: Instant) -> bool {
    let sent_at = Instant::now();
    let Ok(ping) = Envelope::new(types::PING, &Ping { ts: started.elapsed().as_millis() as u64 }) else {
        return true;
    };
    session.request(ping, STUCK_TIMEOUT).await.is_ok() || session.rx_since(sent_at)
}

/// Pings the peer, and once more if no answer came. Returns false after
/// closing a session that's gone: no answer and nothing at all arrived.
pub(super) async fn probe(session: &Arc<Session>, shared: &Weak<Shared>, started: Instant) -> bool {
    let sent_at = Instant::now();
    let received = received_bytes(session);
    let ts = sent_at.duration_since(started).as_millis() as u64;
    let Ok(ping) = Envelope::new(types::PING, &Ping { ts }) else { return true };
    session.heartbeat_pings.fetch_add(1, Ordering::Relaxed);
    match session.request(ping, HEARTBEAT_TIMEOUT).await {
        Ok(reply) if reply.t == types::PONG => {
            let rtt = sent_at.elapsed().as_millis().min(u32::MAX as u128) as u32;
            set_rtt(session, shared, rtt);
            true
        }
        Ok(_) => true,
        Err(_) if session.rx_since(sent_at) => true,
        // No answer, but the peer's packets are arriving: a slow link is full
        // of what's being sent, and the answer is queued behind it.
        Err(_) if received_bytes(session) > received => true,
        Err(e) => {
            // Retry once; if still unreachable and no frames arrived, close.
            let retry_ts = started.elapsed().as_millis() as u64;
            let alive = if let Ok(retry_ping) = Envelope::new(types::PING, &Ping { ts: retry_ts }) {
                matches!(session.request(retry_ping, HEARTBEAT_RETRY_TIMEOUT).await, Ok(r) if r.t == types::PONG)
                    || session.rx_since(sent_at)
            } else {
                session.rx_since(sent_at)
            };
            if !alive && received_bytes(session) <= received {
                tracing::info!(peer = %session.peer.short(), error = %e, "heartbeat timed out; closing dead session");
                session.close(CLOSE_NORMAL, SILENT);
                // A session that died over a cable usually died with the tunnel (adb's
                // forward stalled, the phone's app was frozen). Nothing is sent through
                // it once the session is gone, so its silence check never fires and the
                // reconnect keeps dialing into it: close it so a fresh one is opened.
                session.recycle_usb_tunnel();
                return false;
            }
            true
        }
    }
}

/// Watches iroh's path changes and publishes the session's classified path as
/// soon as it settles, instead of waiting for the next heartbeat.
pub(super) async fn watch_paths(session: &Arc<Session>, shared: &Weak<Shared>) {
    use n0_future::StreamExt;

    let mut snapshots = session.conn.paths_stream();
    let mut pending: Option<ConnectionPath> = None;
    let debounce = tokio::time::sleep(Duration::ZERO);
    tokio::pin!(debounce);
    let settled = tokio::time::sleep(CABLE_SETTLES_WITHIN);
    tokio::pin!(settled);

    loop {
        tokio::select! {
            () = session.cable_went_in.notified() => {
                session.settling.store(true, Ordering::Release);
                settled.as_mut().reset(tokio::time::Instant::now() + CABLE_SETTLES_WITHIN);
            }
            () = &mut settled, if session.settling.load(Ordering::Acquire) => {
                session.settling.store(false, Ordering::Release);
                // Looked at below, and said if it isn't what's shown.
                pending = Some(session.shown_path());
                debounce.as_mut().reset(tokio::time::Instant::now());
            }
            snapshot = snapshots.next() => {
                let Some(paths) = snapshot else {
                    // The stream ends with the connection; stay parked so
                    // `conn.closed()` and the other tasks end the session.
                    return std::future::pending().await;
                };
                if paths.is_empty() {
                    // No open paths (closing); wait rather than publishing a fallback.
                    pending = None;
                    continue;
                }
                let Some(shared_arc) = shared.upgrade() else {
                    return std::future::pending().await;
                };
                session.note_network_addr();
                session.settle_ways(&shared_arc);
                shared_arc.look_for_hotspot(session, false);
                // The other device took it off the cable before it knew that only that's
                // wanted here. An older one does so on its own account: the heartbeat looks.
                if shared_arc.usb_only()
                    && session.goes_along()
                    && paths.iter().any(|p| p.is_selected())
                    && !shared_arc.runs_on_cable_of(&session.peer, &session.conn)
                {
                    session.close(CLOSE_NORMAL, crate::node::USB_ONLY);
                    continue;
                }
                // The other device opened another way, as one that doesn't know of this does.
                if shared_arc.bluetooth_only.here(&session.peer)
                    && !shared_arc.runs_on_bluetooth_of(&session.peer, &session.conn)
                {
                    session.close(CLOSE_NORMAL, crate::node::BLUETOOTH_ONLY);
                    continue;
                }
                let shown = shared_arc.link(&session.peer, None);
                let path = session.shown_path();
                if path_changed(&shown, path) {
                    if pending != Some(path) {
                        pending = Some(path);
                        debounce.as_mut().reset(tokio::time::Instant::now() + PATH_CHANGE_DEBOUNCE);
                    }
                } else {
                    pending = None;
                }
            }
            () = &mut debounce, if pending.is_some() => {
                pending = None;
                let Some(shared_arc) = shared.upgrade() else {
                    return std::future::pending().await;
                };
                if !session.is_alive() {
                    return std::future::pending().await;
                }
                if session.conn.paths().is_empty() {
                    continue;
                }
                let shown = shared_arc.link(&session.peer, None);
                let path = session.shown_path();
                if path_changed(&shown, path) {
                    if let Some(rtt) = transport_rtt_ms(session) {
                        session.rtt_ms.store(rtt, Ordering::Relaxed);
                    }
                    shared_arc.publish_online(session);
                }
            }
        }
    }
}

/// Keeps the round-trip time, and tells the app when it moved by 5 ms or
/// more, or when the connection moved to another kind of path (Wi-Fi to USB
/// tethering can keep much the same round trip).
fn set_rtt(session: &Arc<Session>, shared: &Weak<Shared>, rtt: u32) {
    let previous = session.rtt_ms.swap(rtt, Ordering::Relaxed);
    let Some(shared_arc) = shared.upgrade() else { return };
    if link_news(previous, rtt, &shared_arc.link(&session.peer, None), session.shown_path()) {
        shared_arc.publish_online(session);
    }
}

/// Whether the session's classified `path` differs from the link last
/// published, `shown`.
pub(super) fn path_changed(shown: &LinkState, path: ConnectionPath) -> bool {
    !matches!(shown, LinkState::Online { path: shown, .. } if *shown == path)
}

/// Whether a session with round trip `rtt` (`previous` before) on `path`
/// has anything to tell over the link last published, `shown`.
pub(super) fn link_news(previous: u32, rtt: u32, shown: &LinkState, path: ConnectionPath) -> bool {
    previous.abs_diff(rtt) >= 5 || path_changed(shown, path)
}

/// QUIC's smoothed round-trip time on the path in use, end to end over the
/// relay too, refreshed by every acknowledgement (keepalives included).
pub(super) fn transport_rtt_ms(session: &Session) -> Option<u32> {
    session
        .conn
        .paths()
        .iter()
        .find(|p| p.is_selected())
        .map(|p| p.rtt().as_millis().min(u128::from(u32::MAX)) as u32)
}

/// All that has arrived on this connection, acknowledgements included:
/// nothing does from a peer that's gone.
fn received_bytes(session: &Session) -> u64 {
    session.conn.stats().udp_rx.bytes
}
