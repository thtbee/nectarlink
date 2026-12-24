// SPDX-License-Identifier: MPL-2.0
//! One-shot actions on a paired device (docs/protocol/actions.md): lock or
//! sleep a PC, and open a link on the other device.

use std::{
    net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use nectarlink_protocol::{
    DeviceId, Envelope, ErrorCode,
    messages::{
        LinkOpen, PcPower, PcWakeInfo, TaskNotify, magic_packet, parse_mac, task_notify, types, wake,
    },
};

use crate::{Error, NodeEvent, Result, node::Shared, session::Session};

/// The device toggle that lets a phone lock, sleep or wake this PC.
pub(crate) const POWER_TOGGLE: &str = "pc_actions";
/// Offered by PCs that lock and sleep on request.
pub(crate) const POWER: &str = "pc.power";
/// Offered by PCs that share their Wake-on-LAN adapter addresses.
pub const PC_WAKE: &str = wake::CAP;
/// Offered by devices that open links sent to them.
pub(crate) const LINKS: &str = "link.open";
/// The device toggle that lets a paired device open web links here.
pub(crate) const LINKS_TOGGLE: &str = "links";
/// Offered by devices that show live and completed task notifications from a peer.
pub(crate) const TASK_NOTIFY: &str = types::TASK_NOTIFY;

/// Active long-running tasks on this device so newly connected peers receive
/// the ongoing chronometer state immediately.
#[derive(Debug, Default)]
pub(crate) struct ActiveTasks(Mutex<Vec<(Instant, TaskNotify, Option<DeviceId>)>>);

impl ActiveTasks {
    fn update(&self, peer: Option<DeviceId>, task: &TaskNotify) {
        let mut guard = self.0.lock().unwrap_or_else(|e| e.into_inner());
        guard.retain(|(_, existing, _)| existing.id != task.id);
        if task.active {
            if guard.len() >= task_notify::MAX_ACTIVE {
                guard.remove(0);
            }
            guard.push((Instant::now(), task.clone(), peer));
        }
    }

    fn snapshot_for(&self, peer: &DeviceId) -> Vec<TaskNotify> {
        let guard = self.0.lock().unwrap_or_else(|e| e.into_inner());
        guard
            .iter()
            .filter(|(_, _, target)| target.is_none_or(|id| &id == peer))
            .map(|(at, task, _)| {
                let mut t = task.clone();
                t.elapsed_ms = t.elapsed_ms.saturating_add(at.elapsed().as_millis() as u64);
                t
            })
            .collect()
    }
}

/// Sends any currently active tasks on this PC to a newly connected peer.
pub(crate) async fn send_active_tasks(shared: &Arc<Shared>, session: &Session) {
    if !shared.offers(&session.peer, TASK_NOTIFY).unwrap_or(false) {
        return;
    }
    for task in shared.tasks.snapshot_for(&session.peer) {
        if let Ok(env) = Envelope::new(types::TASK_NOTIFY, &task) {
            let _ = session.send(env).await;
        }
    }
}

/// This PC's current Wake-on-LAN adapter addresses, sent to paired phones on
/// connect and whenever network adapters change.
#[derive(Debug, Default)]
pub(crate) struct CurrentWakeInfo(Mutex<Option<PcWakeInfo>>);

impl CurrentWakeInfo {
    pub(crate) fn set(&self, info: PcWakeInfo) -> PcWakeInfo {
        let clean = info.sanitized();
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = Some(clean.clone());
        clean
    }

    pub(crate) fn get(&self) -> Option<PcWakeInfo> {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

/// Sends this PC's `pc.wake_info` to a connected phone session. When the user
/// turned `pc_actions` off for that phone, sends an empty `PcWakeInfo` so the
/// phone clears any stored wake addresses for this PC.
pub(crate) async fn send_wake_info(shared: &Arc<Shared>, session: &Session) {
    let Some(info) = shared.wake_info.get() else {
        return;
    };
    let payload = if shared.toggle_on(&session.peer, POWER_TOGGLE) { info } else { PcWakeInfo::default() };
    if let Ok(env) = Envelope::new(types::PC_WAKE_INFO, &payload) {
        let _ = session.send(env).await;
    }
}

fn routable_unicast_ipv4(addr: SocketAddr) -> Option<Ipv4Addr> {
    let ip = match addr.ip() {
        IpAddr::V4(ip) => ip,
        IpAddr::V6(ip) => ip.to_ipv4_mapped()?,
    };
    if ip.is_unspecified() || ip.is_loopback() || ip.is_link_local() || ip.is_multicast() || ip.is_broadcast()
    {
        None
    } else {
        Some(ip)
    }
}

/// Where a wake goes, each address once: the PC's subnet broadcasts, its last
/// addresses that `is_lan` accepts (unicast reaches a sleeping PC where a
/// router drops broadcasts, #923), `255.255.255.255`, then `extra_targets`.
/// Away from home the last addresses can be the PC's public or NAT one,
/// where a magic packet would carry its MAC over the internet: `is_lan`
/// keeps those out.
fn wake_targets(
    info: &PcWakeInfo,
    last_addrs: &[SocketAddr],
    extra_targets: &[Ipv4Addr],
    is_lan: impl Fn(IpAddr) -> bool,
) -> Vec<Ipv4Addr> {
    let mut targets = Vec::new();
    let mut push_unique = |ip: Ipv4Addr| {
        if !targets.contains(&ip) {
            targets.push(ip);
        }
    };
    for b in &info.broadcasts {
        if let Ok(ip) = b.parse::<Ipv4Addr>() {
            push_unique(ip);
        }
    }
    for &addr in last_addrs {
        if let Some(ip) = routable_unicast_ipv4(addr)
            && is_lan(IpAddr::V4(ip))
        {
            push_unique(ip);
        }
    }
    push_unique(Ipv4Addr::BROADCAST);
    for &ip in extra_targets {
        push_unique(ip);
    }
    targets
}

async fn send_wake_bursts<'a, Fut>(
    packets: &'a [[u8; wake::MAGIC_PACKET_BYTES]],
    targets: &'a [Ipv4Addr],
    ports: &'a [u16],
    bursts: usize,
    interval: Duration,
    mut send_one: impl FnMut(&'a [u8; wake::MAGIC_PACKET_BYTES], SocketAddrV4) -> Fut,
) -> Result<()>
where
    Fut: std::future::Future<Output = std::io::Result<usize>>,
{
    if packets.is_empty() || targets.is_empty() || ports.is_empty() {
        return Err(Error::Network("no wake packets sent".into()));
    }
    let bursts = bursts.max(1);
    let (mut sent, mut failed) = (0usize, 0usize);
    let mut last_err: Option<std::io::Error> = None;
    for burst in 0..bursts {
        if burst > 0 && !interval.is_zero() {
            tokio::time::sleep(interval).await;
        }
        for pkt in packets {
            for &ip in targets {
                for &port in ports {
                    match send_one(pkt, SocketAddrV4::new(ip, port)).await {
                        Ok(_) => sent += 1,
                        Err(e) => {
                            failed += 1;
                            tracing::debug!(%ip, port, error = %e, "Wake-on-LAN UDP send failed");
                            last_err = Some(e);
                        }
                    }
                }
            }
        }
    }
    // Counts only: no addresses or MACs in the log (protocol v0 §11).
    tracing::info!(
        targets = targets.len(),
        sent,
        failed,
        error = last_err.as_ref().map(|e| format!("{:?}", e.kind())).unwrap_or_default(),
        "Wake-on-LAN sent"
    );
    if sent == 0 {
        let reason = last_err.map_or_else(|| "no wake packets sent".to_owned(), |e| e.to_string());
        return Err(Error::Network(reason));
    }
    Ok(())
}

/// A UDP socket that sends on Android network `handle` (`Network.getNetworkHandle()`)
/// whatever the default network is, through `android_setsocknetwork` (API 23).
#[cfg(target_os = "android")]
#[allow(unsafe_code)]
fn socket_on_network(handle: u64) -> std::io::Result<tokio::net::UdpSocket> {
    use std::os::fd::AsRawFd;

    #[link(name = "android")]
    unsafe extern "C" {
        fn android_setsocknetwork(network: u64, fd: std::ffi::c_int) -> std::ffi::c_int;
    }

    let socket = std::net::UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?;
    // SAFETY: `socket` owns this open descriptor for the whole call, and the
    // function only reads its two integer arguments.
    if unsafe { android_setsocknetwork(handle, socket.as_raw_fd()) } != 0 {
        return Err(std::io::Error::last_os_error());
    }
    socket.set_nonblocking(true)?;
    tokio::net::UdpSocket::from_std(socket)
}

#[cfg(not(target_os = "android"))]
fn socket_on_network(_handle: u64) -> std::io::Result<tokio::net::UdpSocket> {
    Err(std::io::ErrorKind::Unsupported.into())
}

/// Sends on `default` and, when there is one, on `bound` too: a packet went
/// out when either took it.
async fn send_on_both(
    default: &tokio::net::UdpSocket,
    bound: Option<&tokio::net::UdpSocket>,
    pkt: &[u8],
    addr: SocketAddrV4,
) -> std::io::Result<usize> {
    let first = default.send_to(pkt, addr).await;
    match bound {
        Some(bound) => {
            let second = bound.send_to(pkt, addr).await;
            first.or(second)
        }
        None => first,
    }
}

/// Sends Wake-on-LAN magic packets (`6 × 0xFF` + 16 × MAC) over UDP to the
/// stored subnet broadcasts, the PC's last known local IPv4 address(es), and
/// `255.255.255.255` on `ports`, repeated `bursts` times separated by `interval`.
/// With `network` (an Android network handle, the phone's Wi-Fi or Ethernet),
/// each packet also goes out on that network: an unbound socket follows the
/// default network, which a VPN or mobile data can be, and then the packets
/// "go out" without ever reaching the LAN (#923).
pub(crate) async fn wake(
    shared: &Arc<Shared>,
    peer: &DeviceId,
    network: Option<u64>,
    ports: &[u16],
    extra_targets: &[Ipv4Addr],
    bursts: usize,
    interval: Duration,
) -> Result<()> {
    let record = shared.store.get_peer(peer)?.ok_or(Error::NotPaired)?;
    let Some(info) = record.wake_info.filter(|w| !w.macs.is_empty()) else {
        return Err(Error::Unsupported);
    };
    let packets: Vec<[u8; wake::MAGIC_PACKET_BYTES]> =
        info.macs.iter().filter_map(|m| parse_mac(m)).map(|m| magic_packet(&m)).collect();
    if packets.is_empty() {
        return Err(Error::Unsupported);
    }

    let targets =
        wake_targets(&info, &record.last_addrs, extra_targets, |ip| shared.is_lan_peer_ip(peer, ip));
    let sock = tokio::net::UdpSocket::bind((crate::loopback::any_v4(), 0))
        .await
        .map_err(|e| Error::Network(format!("can't bind Wake-on-LAN UDP socket: {e}")))?;
    if let Err(e) = sock.set_broadcast(true) {
        tracing::info!(error = %e, "the Wake-on-LAN socket can't broadcast");
    }
    let bound = network.and_then(|handle| match socket_on_network(handle) {
        Ok(socket) => {
            if let Err(e) = socket.set_broadcast(true) {
                tracing::info!(error = %e, "the Wake-on-LAN socket on the Wi-Fi network can't broadcast");
            }
            Some(socket)
        }
        Err(e) => {
            tracing::info!(error = %e, "can't send Wake-on-LAN on the Wi-Fi network itself");
            None
        }
    });

    // Reconnecting starts at once, so the PC is picked up as soon as it wakes.
    shared.nudge_reconnect();
    let (sock, bound) = (&sock, bound.as_ref());
    send_wake_bursts(&packets, &targets, ports, bursts, interval, move |pkt, addr| {
        send_on_both(sock, bound, pkt, addr)
    })
    .await?;
    shared.nudge_reconnect();
    Ok(())
}

/// What a phone can ask a PC to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PowerAction {
    Lock,
    Sleep,
    Hibernate,
    /// Shuts the PC down the normal way: apps with unsaved work can still stop it.
    Shutdown,
    /// Restarts the PC and lets apps with unsaved work stop it.
    Restart,
    /// Turns the PC's screens off and nothing else; the mouse or keyboard
    /// turns them back on.
    ScreenOff,
}

impl PowerAction {
    pub fn as_str(self) -> &'static str {
        match self {
            PowerAction::Lock => "lock",
            PowerAction::Sleep => "sleep",
            PowerAction::Hibernate => "hibernate",
            PowerAction::Shutdown => "shutdown",
            PowerAction::Restart => "restart",
            PowerAction::ScreenOff => "screen_off",
        }
    }

    pub fn parse(action: &str) -> Option<PowerAction> {
        match action {
            "lock" => Some(PowerAction::Lock),
            "sleep" => Some(PowerAction::Sleep),
            "hibernate" => Some(PowerAction::Hibernate),
            "shutdown" => Some(PowerAction::Shutdown),
            "restart" => Some(PowerAction::Restart),
            "screen_off" => Some(PowerAction::ScreenOff),
            _ => None,
        }
    }
}

impl Shared {
    pub(crate) fn offers(&self, peer: &DeviceId, capability: &str) -> Result<bool> {
        self.store.peer_has_cap(peer, capability)
    }
}

/// Checks a link the protocol allows: `http://`, `https://`, or `geo:`, not too long.
pub(crate) fn valid_link(url: &str) -> bool {
    if url.len() > nectarlink_protocol::messages::LINK_MAX_BYTES
        || url.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return false;
    }
    // Compared as bytes: `http://` is 7, so a host like `bücher.de` puts
    // byte 8 inside a character.
    let starts = |prefix: &str| {
        url.as_bytes().get(..prefix.len()).is_some_and(|p| p.eq_ignore_ascii_case(prefix.as_bytes()))
    };
    if starts("http://") || starts("https://") {
        url.split("://").nth(1).is_some_and(|rest| !rest.is_empty())
    } else if url.get(..4).is_some_and(|p| p.eq_ignore_ascii_case("geo:")) {
        !url[4..].is_empty()
    } else {
        false
    }
}

pub(crate) async fn pc_power(shared: &Arc<Shared>, session: &Session, action: PowerAction) -> Result<()> {
    if !shared.offers(&session.peer, POWER)? {
        return Err(Error::Unsupported);
    }
    let needs = match action {
        PowerAction::Hibernate => Some(nectarlink_protocol::messages::pc_power::HIBERNATE),
        PowerAction::Shutdown => Some(nectarlink_protocol::messages::pc_power::SHUTDOWN),
        PowerAction::Restart => Some(crate::PC_RESTART),
        PowerAction::ScreenOff => Some(crate::PC_SCREEN_OFF),
        PowerAction::Lock | PowerAction::Sleep => None,
    };
    if let Some(capability) = needs
        && !shared.offers(&session.peer, capability)?
    {
        return Err(Error::Unsupported);
    }
    let env = Envelope::new(types::PC_POWER, &PcPower { action: action.as_str().into() })?;
    session.request(env, crate::session::REQUEST_TIMEOUT).await?.expect(types::OK)?;
    Ok(())
}

/// Why a queued link that went out but got no answer failed: it may have
/// opened, so it isn't sent again on its own. The apps match this text to
/// show it in the user's language.
pub(crate) const LINK_NO_ANSWER: &str = "Sent, but the device didn't answer";

pub(crate) fn is_transient_send_error(err: &Error) -> bool {
    matches!(err, Error::Offline | Error::Network(_) | Error::Timeout)
}

pub(crate) async fn open_link_on_session(
    shared: &Arc<Shared>,
    session: &Session,
    url: String,
    title_override: Option<String>,
) -> (Result<()>, bool) {
    if !valid_link(&url) {
        return (Err(Error::Internal("not a web or map link".into())), false);
    }
    match shared.offers(&session.peer, LINKS) {
        Ok(true) => {}
        Ok(false) => return (Err(Error::Unsupported), false),
        Err(e) => return (Err(e), false),
    }
    let media_title = title_override.or_else(|| {
        let is_video = crate::handoff::extract_handoff_link(&url)
            .is_some_and(|h| h.kind == crate::handoff::HandoffKind::VideoLink);
        if is_video { shared.players.active_title() } else { None }
    });
    let link = LinkOpen { url: url.clone(), title: media_title.clone() };
    let env = match Envelope::new(types::LINK_OPEN, &link) {
        Ok(env) => env,
        Err(e) => return (Err(e.into()), false),
    };
    let (reply, sent) = session.request_tracked(env, crate::session::REQUEST_TIMEOUT).await;
    let reply = match reply {
        Ok(env) => env,
        Err(e) => return (Err(e), sent),
    };
    if let Err(e) = reply.expect(types::OK) {
        return (Err(e.into()), sent);
    }
    let (title, detail) = crate::handoff::timeline_link_title_and_detail(&url, media_title.as_deref());
    let _ = shared.record_timeline(crate::timeline::NewTimelineEntry {
        kind: crate::TimelineKind::Link,
        device_id: session.peer,
        device_name: shared.peer_name(&session.peer),
        incoming: false,
        timestamp: crate::now_unix(),
        title,
        detail,
        target: url,
        size_bytes: 0,
        duration_secs: 0,
        ref_id: None,
    });
    (Ok(()), true)
}

pub(crate) async fn open_link(shared: &Arc<Shared>, peer: DeviceId, url: String) -> Result<()> {
    if !valid_link(&url) {
        return Err(Error::Internal("not a web or map link".into()));
    }
    if !shared.store.is_paired(&peer)? {
        return Err(Error::NotPaired);
    }
    if !shared.offers(&peer, LINKS)? {
        return Err(Error::Unsupported);
    }
    let is_video = crate::handoff::extract_handoff_link(&url)
        .is_some_and(|h| h.kind == crate::handoff::HandoffKind::VideoLink);
    let media_title = if is_video { shared.players.active_title() } else { None };

    if !shared.store.has_active_messages_for_peer(&peer).unwrap_or(false)
        && let Some(session) = shared.session(&peer)
    {
        #[cfg(feature = "test-support")]
        shared.holds.pass("open_link.send").await;
        match open_link_on_session(shared, &session, url.clone(), media_title.clone()).await {
            (Ok(()), _) => return Ok(()),
            // Once the request went out it may already have opened on the peer
            // even though its answer was lost: fail instead of queueing a
            // second try.
            (Err(e), true) => return Err(e),
            (Err(e), false) if !is_transient_send_error(&e) => return Err(e),
            (Err(_), false) => {
                // Never went out on `session`. If a newer session already
                // replaced it (the same guard `Node::request` uses), try once
                // on the new one before falling back to the send queue.
                if let Some(next) = shared.session(&peer)
                    && !Arc::ptr_eq(&next, &session)
                {
                    match open_link_on_session(shared, &next, url.clone(), media_title.clone()).await {
                        (Ok(()), _) => return Ok(()),
                        (Err(e), true) => return Err(e),
                        (Err(e), false) if !is_transient_send_error(&e) => return Err(e),
                        (Err(_), false) => {}
                    }
                }
            }
        }
    }

    let id = crate::transfer::new_id();
    let payload = crate::QueuePayload::Link { url, title: media_title };
    shared.store.enqueue_send_item(&id, &peer, &payload, None, crate::now_unix_ms())?;
    shared.emit(crate::NodeEvent::QueueChanged);
    shared.queue_notify.notify_waiters();
    Ok(())
}

pub(crate) async fn task_notify_on_session(
    shared: &Arc<Shared>,
    session: &Session,
    clean: &TaskNotify,
) -> Result<()> {
    if !shared.offers(&session.peer, TASK_NOTIFY)? {
        return Err(Error::Unsupported);
    }
    let env = Envelope::new(types::TASK_NOTIFY, clean)?;
    session.request(env, crate::session::REQUEST_TIMEOUT).await?.expect(types::OK)?;
    Ok(())
}

pub(crate) async fn task_notify(
    shared: &Arc<Shared>,
    peer: Option<DeviceId>,
    task: TaskNotify,
) -> Result<()> {
    let Some(clean) = task.sanitized() else {
        return Err(Error::Internal("invalid task notification".into()));
    };
    shared.tasks.update(peer, &clean);

    if let Some(id) = peer {
        if shared.store.get_peer(&id)?.is_none() {
            return Err(Error::NotPaired);
        }
        if !shared.offers(&id, TASK_NOTIFY)? {
            return Err(Error::Unsupported);
        }
        let has_queue = shared.store.has_active_messages_for_peer(&id).unwrap_or(false);
        if !has_queue && let Some(session) = shared.session(&id) {
            match task_notify_on_session(shared, &session, &clean).await {
                Ok(()) => return Ok(()),
                Err(e) if !is_transient_send_error(&e) => return Err(e),
                Err(_) => {}
            }
        }
        if clean.active && !has_queue {
            return Ok(());
        }
        let qid = crate::transfer::new_id();
        let payload = crate::QueuePayload::TaskNotify { task: clean };
        shared.store.enqueue_send_item(&qid, &id, &payload, None, crate::now_unix_ms())?;
        shared.emit(crate::NodeEvent::QueueChanged);
        shared.queue_notify.notify_waiters();
        return Ok(());
    }

    let targets: Vec<Arc<Session>> = shared
        .live_sessions()
        .into_iter()
        .filter(|s| shared.offers(&s.peer, TASK_NOTIFY).unwrap_or(false))
        .collect();
    if !targets.is_empty() {
        let mut last_err = None;
        let mut any_ok = false;
        for session in targets {
            if shared.store.has_active_messages_for_peer(&session.peer).unwrap_or(false) {
                let qid = crate::transfer::new_id();
                let payload = crate::QueuePayload::TaskNotify { task: clean.clone() };
                let _ =
                    shared.store.enqueue_send_item(&qid, &session.peer, &payload, None, crate::now_unix_ms());
                shared.emit(crate::NodeEvent::QueueChanged);
                shared.queue_notify.notify_waiters();
                any_ok = true;
                continue;
            }
            match task_notify_on_session(shared, &session, &clean).await {
                Ok(()) => any_ok = true,
                Err(e) => last_err = Some(e),
            }
        }
        if any_ok {
            return Ok(());
        }
        if let Some(e) = last_err
            && !is_transient_send_error(&e)
        {
            return Err(e);
        }
    }
    if clean.active {
        return Ok(());
    }
    let peers = shared.store.list_peers()?;
    let mut enqueued_any = false;
    for p in peers {
        if p.caps.contains(TASK_NOTIFY) {
            let qid = crate::transfer::new_id();
            let payload = crate::QueuePayload::TaskNotify { task: clean.clone() };
            shared.store.enqueue_send_item(&qid, &p.id, &payload, None, crate::now_unix_ms())?;
            enqueued_any = true;
        }
    }
    if enqueued_any {
        shared.emit(crate::NodeEvent::QueueChanged);
        shared.queue_notify.notify_waiters();
        Ok(())
    } else {
        Err(Error::Offline)
    }
}

/// Opens the link of a `link.open` from `peer`, if its switch allows that; the answer to it.
/// `None` when it may not any more once its turn comes: that can take seconds.
pub(crate) async fn open_sent_link(
    shared: &Shared,
    peer: DeviceId,
    env: &Envelope,
    still_may: impl Fn() -> bool,
) -> Option<Envelope> {
    let Ok(LinkOpen { url, title: sender_title }) = env.body() else {
        return Some(Envelope::error(ErrorCode::BadMessage, "not a web link"));
    };
    let reply = if !valid_link(&url) {
        Envelope::error(ErrorCode::BadMessage, "not a web link")
    } else if !shared.toggle_on(&peer, LINKS_TOGGLE) {
        Envelope::error(ErrorCode::Denied, "links are off for this device")
    } else if !wait_for_link_turn(shared, peer).await {
        tracing::warn!(peer = %peer.short(), "too many links at once");
        Envelope::error(ErrorCode::Busy, "too many links at once")
    } else if !still_may() {
        return None;
    } else {
        let platform = shared.platform.clone();
        let url_for_open = url.clone();
        match tokio::task::spawn_blocking(move || platform.open_link(&peer, &url_for_open))
            .await
            .unwrap_or_else(|e| Err(e.to_string()))
        {
            Ok(()) => {
                let (title, detail) =
                    crate::handoff::timeline_link_title_and_detail(&url, sender_title.as_deref());
                let _ = shared.record_timeline(crate::timeline::NewTimelineEntry {
                    kind: crate::TimelineKind::Link,
                    device_id: peer,
                    device_name: shared.peer_name(&peer),
                    incoming: true,
                    timestamp: crate::now_unix(),
                    title,
                    detail,
                    target: url,
                    size_bytes: 0,
                    duration_secs: 0,
                    ref_id: None,
                });
                Envelope::empty(types::OK)
            }
            Err(reason) => {
                tracing::warn!(reason, "can't open a link");
                Envelope::error(ErrorCode::Internal, "can't open it")
            }
        }
    };
    Some(reply)
}

/// Waits until `peer` may open one more link. A queue that was waiting sends them one
/// after another, so past the limit each only waits a second for its turn; many at once
/// run out of time and are turned away.
async fn wait_for_link_turn(shared: &Shared, peer: DeviceId) -> bool {
    for _ in 0..10 {
        let mine = shared.remote.lock().unwrap_or_else(|e| e.into_inner()).allow_noticed(
            peer,
            crate::remote::Noticed::Link,
            Instant::now(),
        );
        if mine {
            return true;
        }
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    }
    false
}

/// The extra capability a `pc.power` action needs beyond [`POWER`], if any,
/// paired with the error message returned when this device doesn't offer it.
fn power_action_requirement(action: PowerAction) -> Option<(&'static str, &'static str)> {
    match action {
        PowerAction::Shutdown => Some((crate::PC_SHUTDOWN, "this device doesn't shut down on request")),
        PowerAction::Hibernate => Some((crate::PC_HIBERNATE, "this device doesn't hibernate on request")),
        PowerAction::Restart => Some((crate::PC_RESTART, "this device doesn't restart on request")),
        PowerAction::ScreenOff => {
            Some((crate::PC_SCREEN_OFF, "this device doesn't turn its screen off on request"))
        }
        PowerAction::Lock | PowerAction::Sleep => None,
    }
}

fn check_power_action(
    action: &str,
    offers: impl Fn(&str) -> bool,
) -> std::result::Result<PowerAction, Envelope> {
    let Some(action) = PowerAction::parse(action) else {
        return Err(Envelope::error(ErrorCode::Unsupported, "unknown action"));
    };
    if let Some((cap, msg)) = power_action_requirement(action)
        && !offers(cap)
    {
        return Err(Envelope::error(ErrorCode::Unsupported, msg));
    }
    Ok(action)
}

/// Handles `pc.power`, `pc.wake_info`, `pc.beacon_key`, `link.open`, and `task.notify`. Returns false for other types.
pub(crate) async fn handle(shared: &Arc<Shared>, session: &Arc<Session>, env: &Envelope) -> Result<bool> {
    let peer = session.peer;
    let reply = match env.t.as_str() {
        types::PC_WAKE_INFO => {
            let info: PcWakeInfo = env.body()?;
            if !info.is_valid() {
                tracing::debug!(peer = %peer.short(), "ignoring invalid pc.wake_info");
                return Ok(true);
            }
            let info = info.sanitized();
            let stored = (!info.macs.is_empty()).then_some(info);
            let can_wake = stored.is_some();
            if let Err(e) = shared.store.update_wake_info(&peer, stored.as_ref()) {
                tracing::warn!(peer = %peer.short(), error = %e, "couldn't store wake info");
            }
            shared.emit(NodeEvent::WakeInfoChanged { device: peer, can_wake });
            return Ok(true);
        }
        crate::beacon::KEY_MSG => {
            crate::beacon::receive_key(shared, &peer, env)?;
            return Ok(true);
        }
        types::PC_POWER => {
            let PcPower { action } = env.body()?;
            if !shared.we_offer(POWER) {
                Envelope::error(ErrorCode::Unsupported, "this device doesn't lock or sleep on request")
            } else if !shared.toggle_on(&peer, POWER_TOGGLE) {
                Envelope::error(ErrorCode::Denied, "PC actions are off for this device")
            } else {
                match check_power_action(&action, |cap| shared.we_offer(cap)) {
                    Err(err) => err,
                    // Locking and turning the screen off leave the connection
                    // up, so the answer says whether it worked: a phone used
                    // to show "locked" for a lock Windows didn't do (#1160).
                    Ok(action @ (PowerAction::Lock | PowerAction::ScreenOff)) => {
                        let platform = shared.platform.clone();
                        match tokio::task::spawn_blocking(move || platform.power(action))
                            .await
                            .unwrap_or_else(|e| Err(e.to_string()))
                        {
                            Ok(()) => Envelope::empty(types::OK),
                            Err(reason) => {
                                tracing::warn!(reason, action = action.as_str(), "power action failed");
                                Envelope::error(
                                    ErrorCode::Internal,
                                    if action == PowerAction::Lock {
                                        "the PC couldn't lock"
                                    } else {
                                        "the PC couldn't turn its screen off"
                                    },
                                )
                            }
                        }
                    }
                    Ok(action) => {
                        let platform = shared.platform.clone();
                        // Sleeping cuts the connection: answer first.
                        let reply = Envelope::empty(types::OK).reply_to(env.id);
                        session.send(reply).await?;
                        tokio::spawn(async move {
                            // Give the answer time to leave before sleep cuts the network.
                            if matches!(
                                action,
                                PowerAction::Sleep
                                    | PowerAction::Hibernate
                                    | PowerAction::Shutdown
                                    | PowerAction::Restart
                            ) {
                                tokio::time::sleep(std::time::Duration::from_millis(300)).await;
                            }
                            if let Err(reason) = tokio::task::spawn_blocking(move || platform.power(action))
                                .await
                                .unwrap_or_else(|e| Err(e.to_string()))
                            {
                                tracing::warn!(reason, "power action failed");
                            }
                        });
                        return Ok(true);
                    }
                }
            }
        }
        types::LINK_OPEN => {
            // One that can't be read is refused as any message that can't.
            let _: LinkOpen = env.body()?;
            open_sent_link(shared, peer, env, || shared.store.is_paired(&peer).unwrap_or(false))
                .await
                .unwrap_or_else(|| Envelope::error(ErrorCode::Unpaired, "no longer paired"))
        }
        types::TASK_NOTIFY => {
            let task: TaskNotify = env.body()?;
            let reply = match task.sanitized() {
                None => Envelope::error(ErrorCode::BadMessage, "invalid task notification"),
                Some(task) if task.active && !shared.notifications_allowed(&peer) => {
                    Envelope::error(ErrorCode::Denied, "notifications are off for this device")
                }
                Some(mut task) => {
                    // With notifications off, an end only takes down a running
                    // one shown before: no "finished" notification.
                    if !shared.notifications_allowed(&peer) {
                        task.exit_code = None;
                    }
                    let platform = shared.platform.clone();
                    match tokio::task::spawn_blocking(move || platform.task_notify(&peer, &task))
                        .await
                        .unwrap_or_else(|e| Err(e.to_string()))
                    {
                        Ok(()) => Envelope::empty(types::OK),
                        Err(reason) => {
                            tracing::warn!(reason, "can't show task notification");
                            Envelope::error(ErrorCode::Internal, "can't show task notification")
                        }
                    }
                }
            };
            if env.id.is_some() {
                session.send(reply.reply_to(env.id)).await?;
            }
            return Ok(true);
        }
        _ => return Ok(false),
    };
    session.send(reply.reply_to(env.id)).await?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_web_links_go() {
        assert!(valid_link("https://example.com/a?b=c#d"));
        assert!(valid_link("HTTP://EXAMPLE.COM"));
        assert!(valid_link("http://bücher.de/"));
        assert!(valid_link("https://bücher.de"));
        assert!(valid_link("http://ü"));
        assert!(valid_link("geo:48.8584,2.2945?q=Eiffel%20Tower"));
        for bad in [
            "javascript:alert(1)",
            "file:///C:/x",
            "https://",
            "geo:",
            "https://a b",
            "ms-settings:",
            "ftp://x",
        ] {
            assert!(!valid_link(bad), "{bad}");
        }
        assert!(!valid_link(&format!("https://a.com/{}", "x".repeat(8192))));
    }

    #[test]
    fn power_actions_round_trip() {
        for action in [
            PowerAction::Lock,
            PowerAction::Sleep,
            PowerAction::Hibernate,
            PowerAction::Shutdown,
            PowerAction::Restart,
            PowerAction::ScreenOff,
        ] {
            assert_eq!(PowerAction::parse(action.as_str()), Some(action));
        }
        assert_eq!(PowerAction::parse("reboot"), None);
        assert_eq!(PowerAction::parse("monitor_off"), None);
    }

    #[test]
    fn power_actions_require_their_advertised_capabilities() {
        let none = |_: &str| false;
        assert_eq!(check_power_action("lock", none).unwrap(), PowerAction::Lock);
        assert_eq!(check_power_action("sleep", none).unwrap(), PowerAction::Sleep);

        for (action, cap) in [
            ("shutdown", crate::PC_SHUTDOWN),
            ("hibernate", crate::PC_HIBERNATE),
            ("restart", crate::PC_RESTART),
            ("screen_off", crate::PC_SCREEN_OFF),
        ] {
            let err = check_power_action(action, none).unwrap_err();
            assert!(
                matches!(
                    err.expect(types::OK),
                    Err(nectarlink_protocol::ProtocolError::Remote { code: ErrorCode::Unsupported, .. })
                ),
                "{action} without {cap} should be Unsupported"
            );
            assert_eq!(
                check_power_action(action, |c| c == cap).unwrap(),
                PowerAction::parse(action).unwrap()
            );
        }

        let err = check_power_action("unknown", |_| true).unwrap_err();
        assert!(matches!(
            err.expect(types::OK),
            Err(nectarlink_protocol::ProtocolError::Remote { code: ErrorCode::Unsupported, .. })
        ));
    }

    #[test]
    fn wake_targets_includes_stored_lan_ips_and_skips_non_routable_addrs() {
        use std::net::{IpAddr, Ipv6Addr};

        let info = PcWakeInfo {
            macs: vec!["00:00:5e:00:53:01".into()],
            broadcasts: vec!["192.168.1.255".into(), "192.168.1.255".into()],
        };
        let last_addrs = vec![
            SocketAddr::new(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 42)), 47123),
            SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 47123),
            SocketAddr::new(IpAddr::V4(Ipv4Addr::new(169, 254, 1, 10)), 47123),
            SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 47123),
            SocketAddr::new(IpAddr::V4(Ipv4Addr::new(224, 0, 0, 1)), 47123),
            SocketAddr::new(IpAddr::V6(Ipv4Addr::new(10, 0, 0, 15).to_ipv6_mapped()), 47123),
            SocketAddr::new(IpAddr::V6("2001:db8::1".parse::<Ipv6Addr>().unwrap()), 47123),
            // Duplicate LAN IPv4 is deduplicated.
            SocketAddr::new(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 42)), 47124),
        ];
        let targets = wake_targets(&info, &last_addrs, &[Ipv4Addr::LOCALHOST], |_| true);
        assert_eq!(
            targets,
            vec![
                Ipv4Addr::new(192, 168, 1, 255),
                Ipv4Addr::new(192, 168, 1, 42),
                Ipv4Addr::new(10, 0, 0, 15),
                Ipv4Addr::BROADCAST,
                Ipv4Addr::LOCALHOST,
            ]
        );
    }

    /// The bound socket counts on its own: a VPN or mobile data refusing the
    /// default route doesn't make the wake fail when the Wi-Fi took it (#923).
    /// Away from home the last address can be the PC's public or NAT one:
    /// never a target, so the PC's MAC doesn't cross the internet.
    #[test]
    fn wake_targets_skip_addresses_off_the_lan() {
        let info = PcWakeInfo { macs: vec!["00:00:5e:00:53:01".into()], broadcasts: Vec::new() };
        let last_addrs: Vec<SocketAddr> = vec![
            "203.0.113.7:47123".parse().unwrap(),
            "192.168.1.42:47123".parse().unwrap(),
            "[::ffff:198.51.100.9]:47123".parse().unwrap(),
            "100.101.102.103:41641".parse().unwrap(),
        ];
        assert_eq!(
            wake_targets(&info, &last_addrs, &[], crate::session::is_lan_ip),
            vec![Ipv4Addr::new(192, 168, 1, 42), Ipv4Addr::new(100, 101, 102, 103), Ipv4Addr::BROADCAST]
        );
        // A network numbered from a public range counts when the device says it's on it.
        let own = Ipv4Addr::new(198, 51, 100, 9);
        assert_eq!(
            wake_targets(&info, &last_addrs, &[], |ip| crate::session::is_lan_ip(ip)
                || ip == IpAddr::V4(own)),
            vec![Ipv4Addr::new(192, 168, 1, 42), own, Ipv4Addr::new(100, 101, 102, 103), Ipv4Addr::BROADCAST]
        );
    }

    #[tokio::test]
    async fn a_packet_counts_when_either_socket_sends_it() {
        let listener = tokio::net::UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let SocketAddr::V4(to) = listener.local_addr().unwrap() else { unreachable!() };
        let pkt = magic_packet(&[0x00, 0x00, 0x5e, 0x00, 0x53, 0x01]);
        let good = tokio::net::UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        // An IPv6 socket can't send to an IPv4 address on any OS: a route that fails.
        let Ok(failing) = tokio::net::UdpSocket::bind((std::net::Ipv6Addr::LOCALHOST, 0)).await else {
            eprintln!("no IPv6 loopback here: skipped");
            return;
        };

        assert!(send_on_both(&failing, None, &pkt, to).await.is_err());
        assert_eq!(send_on_both(&failing, Some(&good), &pkt, to).await.unwrap(), wake::MAGIC_PACKET_BYTES);
        assert_eq!(send_on_both(&good, Some(&failing), &pkt, to).await.unwrap(), wake::MAGIC_PACKET_BYTES);
        assert_eq!(send_on_both(&good, None, &pkt, to).await.unwrap(), wake::MAGIC_PACKET_BYTES);
        let mut buf = [0u8; 256];
        for _ in 0..3 {
            let (n, _) = listener.recv_from(&mut buf).await.unwrap();
            assert_eq!(&buf[..n], &pkt[..]);
        }
    }

    #[tokio::test]
    async fn wake_send_reports_network_error_only_when_every_attempt_fails() {
        let pkt = magic_packet(&[0x00, 0x00, 0x5e, 0x00, 0x53, 0x01]);
        let packets = [pkt];
        let targets = [Ipv4Addr::new(192, 168, 1, 255), Ipv4Addr::new(192, 168, 1, 42)];

        // Every attempt fails -> Network error.
        let err = send_wake_bursts(&packets, &targets, &[9], 1, Duration::ZERO, |_, _| async {
            Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied))
        })
        .await
        .unwrap_err();
        assert!(matches!(err, Error::Network(_)), "got {err:?}");

        // Broadcast fails, direct PC IP succeeds -> Ok(()).
        send_wake_bursts(&packets, &targets, &[9], 1, Duration::ZERO, |_, addr| async move {
            if *addr.ip() == Ipv4Addr::new(192, 168, 1, 42) {
                Ok(wake::MAGIC_PACKET_BYTES)
            } else {
                Err(std::io::Error::from(std::io::ErrorKind::NetworkUnreachable))
            }
        })
        .await
        .expect("direct IP delivery succeeds even if broadcast fails");
    }
}
