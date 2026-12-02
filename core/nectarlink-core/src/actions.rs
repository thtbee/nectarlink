// SPDX-License-Identifier: MPL-2.0
//! One-shot actions on a paired device (docs/protocol/actions.md): lock or
//! sleep a PC, and open a link on the other device.

use std::{
    net::{Ipv4Addr, SocketAddrV4},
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

/// Where this phone sends a wake from, when the app knows (Android): the
/// Wi-Fi or Ethernet network to send on, and the phone's own subnet broadcast
/// there.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WakeRoute {
    /// The Android network handle (`Network.getNetworkHandle()`) to send on
    /// as well, so a VPN or mobile data being the default doesn't carry the
    /// packets away from the LAN (#923).
    pub network: Option<u64>,
    /// The phone's own directed subnet broadcast on that network.
    pub local_broadcast: Option<Ipv4Addr>,
}

/// Where a wake goes, each address once: the PC's subnet broadcasts, the
/// phone's own subnet broadcast, `255.255.255.255`, the PC's own addresses
/// (unicast reaches a sleeping PC where a router drops broadcasts, #923),
/// then `extra`.
pub(crate) fn wake_targets(
    info: &PcWakeInfo,
    local_broadcast: Option<Ipv4Addr>,
    extra: &[Ipv4Addr],
) -> Vec<Ipv4Addr> {
    let parsed = |list: &[String]| list.iter().filter_map(|a| a.parse::<Ipv4Addr>().ok()).collect::<Vec<_>>();
    let mut targets: Vec<Ipv4Addr> = Vec::new();
    let all = parsed(&info.broadcasts)
        .into_iter()
        .chain(local_broadcast)
        .chain([Ipv4Addr::BROADCAST])
        .chain(parsed(&info.addrs))
        .chain(extra.iter().copied());
    for ip in all {
        if !targets.contains(&ip) {
            targets.push(ip);
        }
    }
    targets
}

/// How the packets of one wake went: how many went out, and why the others
/// didn't (error kinds only: no addresses in logs, protocol v0 §11).
#[derive(Debug, Default)]
pub(crate) struct WakeTally {
    sent: usize,
    failed: usize,
    kinds: Vec<std::io::ErrorKind>,
}

impl WakeTally {
    pub(crate) fn record(&mut self, result: &std::io::Result<usize>) {
        match result {
            Ok(_) => self.sent += 1,
            Err(e) => {
                self.failed += 1;
                if !self.kinds.contains(&e.kind()) {
                    self.kinds.push(e.kind());
                }
            }
        }
    }

    /// Logs the outcome; an error when no packet went out at all, so the
    /// app can say so instead of waiting for a PC that was never asked.
    pub(crate) fn finish(self, sockets: usize, on_network: bool) -> Result<()> {
        let kinds = self.kinds.iter().map(|k| format!("{k:?}")).collect::<Vec<_>>().join(", ");
        tracing::info!(sent = self.sent, failed = self.failed, sockets, on_network, kinds = %kinds, "Wake-on-LAN");
        if self.sent == 0 {
            return Err(Error::Network(format!("no Wake-on-LAN packet went out ({kinds})")));
        }
        Ok(())
    }
}

/// A UDP socket that sends on Android network `handle` whatever the default
/// network is (`android_setsocknetwork`, API 23).
#[cfg(target_os = "android")]
#[allow(unsafe_code)]
fn socket_on_network(handle: u64) -> std::io::Result<tokio::net::UdpSocket> {
    use std::os::fd::AsRawFd;

    #[link(name = "android")]
    unsafe extern "C" {
        fn android_setsocknetwork(network: u64, fd: std::ffi::c_int) -> std::ffi::c_int;
    }

    let socket = std::net::UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?;
    // SAFETY: `socket` owns this open descriptor for the whole call; the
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

/// Sends Wake-on-LAN magic packets (`6 × 0xFF` + 16 × MAC) over UDP to
/// [`wake_targets`] on `ports`, repeated `bursts` times separated by
/// `interval`: on the default network, and on `route`'s network too. Fails
/// with [`Error::Network`] when not one packet went out.
pub(crate) async fn wake(
    shared: &Arc<Shared>,
    peer: &DeviceId,
    route: WakeRoute,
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
    let targets = wake_targets(&info, route.local_broadcast, extra_targets);

    let mut sockets = Vec::new();
    match tokio::net::UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).await {
        Ok(socket) => sockets.push(socket),
        Err(e) => tracing::info!(error = %e, "can't open the Wake-on-LAN socket"),
    }
    let mut on_network = false;
    if let Some(handle) = route.network {
        match socket_on_network(handle) {
            Ok(socket) => {
                sockets.push(socket);
                on_network = true;
            }
            Err(e) => tracing::info!(error = %e, "can't send Wake-on-LAN on the Wi-Fi network itself"),
        }
    }
    if sockets.is_empty() {
        return Err(Error::Network("can't open a socket for Wake-on-LAN".into()));
    }
    for socket in &sockets {
        if let Err(e) = socket.set_broadcast(true) {
            tracing::info!(error = %e, "the Wake-on-LAN socket can't broadcast");
        }
    }

    shared.nudge_reconnect();
    let mut tally = WakeTally::default();
    for burst in 0..bursts.max(1) {
        if burst > 0 {
            tokio::time::sleep(interval).await;
        }
        for pkt in &packets {
            for &ip in &targets {
                for &port in ports {
                    for socket in &sockets {
                        tally.record(&socket.send_to(pkt, SocketAddrV4::new(ip, port)).await);
                    }
                }
            }
        }
    }
    shared.nudge_reconnect();
    tally.finish(sockets.len(), on_network)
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
}

impl PowerAction {
    pub fn as_str(self) -> &'static str {
        match self {
            PowerAction::Lock => "lock",
            PowerAction::Sleep => "sleep",
            PowerAction::Hibernate => "hibernate",
            PowerAction::Shutdown => "shutdown",
            PowerAction::Restart => "restart",
        }
    }

    pub fn parse(action: &str) -> Option<PowerAction> {
        match action {
            "lock" => Some(PowerAction::Lock),
            "sleep" => Some(PowerAction::Sleep),
            "hibernate" => Some(PowerAction::Hibernate),
            "shutdown" => Some(PowerAction::Shutdown),
            "restart" => Some(PowerAction::Restart),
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

pub(crate) fn is_transient_send_error(err: &Error) -> bool {
    matches!(err, Error::Offline | Error::Network(_) | Error::Timeout)
}

pub(crate) async fn open_link_on_session(
    shared: &Arc<Shared>,
    session: &Session,
    url: String,
    title_override: Option<String>,
) -> Result<()> {
    if !valid_link(&url) {
        return Err(Error::Internal("not a web or map link".into()));
    }
    if !shared.offers(&session.peer, LINKS)? {
        return Err(Error::Unsupported);
    }
    let media_title = title_override.or_else(|| {
        let is_video = crate::handoff::extract_handoff_link(&url)
            .is_some_and(|h| h.kind == crate::handoff::HandoffKind::VideoLink);
        if is_video { shared.players.active_title() } else { None }
    });
    let env = Envelope::new(types::LINK_OPEN, &LinkOpen { url: url.clone(), title: media_title.clone() })?;
    session.request(env, crate::session::REQUEST_TIMEOUT).await?.expect(types::OK)?;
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
    Ok(())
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
        match open_link_on_session(shared, &session, url.clone(), media_title.clone()).await {
            Ok(()) => return Ok(()),
            Err(e) if !is_transient_send_error(&e) => return Err(e),
            Err(_) => {}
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
                match PowerAction::parse(&action) {
                    None => Envelope::error(ErrorCode::Unsupported, "unknown action"),
                    Some(PowerAction::Restart) if !shared.we_offer(crate::PC_RESTART) => {
                        Envelope::error(ErrorCode::Unsupported, "this device doesn't restart on request")
                    }
                    Some(action) => {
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
            let LinkOpen { url, title: sender_title } = env.body()?;
            if !valid_link(&url) {
                Envelope::error(ErrorCode::BadMessage, "not a web link")
            } else if !shared.toggle_on(&peer, LINKS_TOGGLE) {
                Envelope::error(ErrorCode::Denied, "links are off for this device")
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
            }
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
    fn wake_goes_to_broadcasts_then_the_pcs_own_addresses_once_each() {
        let info = PcWakeInfo {
            macs: vec!["00:00:5e:00:53:01".into()],
            broadcasts: vec!["192.168.1.255".into(), "10.0.0.255".into()],
            addrs: vec!["192.168.1.20".into(), "10.0.0.7".into()],
        };
        let ip = |s: &str| s.parse::<Ipv4Addr>().unwrap();
        assert_eq!(
            wake_targets(&info, Some(ip("192.168.1.255")), &[ip("10.0.0.7"), Ipv4Addr::LOCALHOST]),
            vec![
                ip("192.168.1.255"),
                ip("10.0.0.255"),
                Ipv4Addr::BROADCAST,
                ip("192.168.1.20"),
                ip("10.0.0.7"),
                Ipv4Addr::LOCALHOST
            ]
        );
        // The phone's own subnet, when it differs from what the PC said (another router in between).
        assert_eq!(
            wake_targets(&info, Some(ip("192.168.0.255")), &[]),
            vec![
                ip("192.168.1.255"),
                ip("10.0.0.255"),
                ip("192.168.0.255"),
                Ipv4Addr::BROADCAST,
                ip("192.168.1.20"),
                ip("10.0.0.7")
            ]
        );
        // A PC from before `addrs`, and a phone that doesn't know its network: as before.
        let old = PcWakeInfo { macs: info.macs.clone(), ..Default::default() };
        assert_eq!(wake_targets(&old, None, &[]), vec![Ipv4Addr::BROADCAST]);
    }

    #[test]
    fn a_wake_where_nothing_went_out_is_an_error() {
        let denied = || Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied));
        let unreachable = || Err(std::io::Error::from(std::io::ErrorKind::NetworkUnreachable));

        let mut none = WakeTally::default();
        none.record(&denied());
        none.record(&unreachable());
        none.record(&denied());
        assert_eq!(none.failed, 3);
        match none.finish(1, false) {
            Err(Error::Network(msg)) => {
                assert_eq!(msg, "no Wake-on-LAN packet went out (PermissionDenied, NetworkUnreachable)")
            }
            other => panic!("{other:?}"),
        }

        let mut some = WakeTally::default();
        some.record(&denied());
        some.record(&Ok(102));
        assert!(some.finish(2, true).is_ok(), "one packet out is enough");

        assert!(matches!(WakeTally::default().finish(1, false), Err(Error::Network(_))));
    }

    #[test]
    fn power_actions_round_trip() {
        for action in [
            PowerAction::Lock,
            PowerAction::Sleep,
            PowerAction::Hibernate,
            PowerAction::Shutdown,
            PowerAction::Restart,
        ] {
            assert_eq!(PowerAction::parse(action.as_str()), Some(action));
        }
        assert_eq!(PowerAction::parse("reboot"), None);
    }
}
