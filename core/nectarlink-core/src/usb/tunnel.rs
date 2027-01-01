// SPDX-License-Identifier: MPL-2.0

use super::*;

/// What adb said about the listener that answered a tunnel's hello as `phone`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TunnelProof {
    /// The phone's app keeps the nonce for this PC and is `phone`.
    Vouched,
    /// The phone's app answered as another device: something else answered the hello.
    Refused,
    /// No app answered as any device: the phone is locked, adb failed or was too slow,
    /// or it said something this doesn't read. Worth asking again a few times.
    NoAnswer,
    /// The phone's app is older than the probe: it takes the wake broadcast's nonce.
    Unsupported,
}

/// Probes the phone through `shell` ([`ask_app`]) until one of its users' apps is `phone`.
/// Only a phone whose app adb shows without the provider, at a version from before it,
/// counts as an older app; nothing else vouches for a listener.
#[cfg(feature = "adb")]
pub(super) async fn prove_tunnel<F, Fut>(
    shell: F,
    pc: &DeviceId,
    nonce: &str,
    phone: &DeviceId,
) -> TunnelProof
where
    F: FnMut(String) -> Fut,
    Fut: std::future::Future<Output = Option<String>>,
{
    let mut proof = TunnelProof::NoAnswer;
    let owner = ask_app(shell, pc, nonce, |output| {
        match probe_answer(output) {
            Some(id) if id == *phone => proof = TunnelProof::Vouched,
            Some(_) => proof = TunnelProof::Refused,
            None => {}
        }
        proof == TunnelProof::Vouched
    })
    .await;
    match owner {
        ProbeOwner::App => proof,
        ProbeOwner::OlderApp => TunnelProof::Unsupported,
        ProbeOwner::Unknown => TunnelProof::NoAnswer,
    }
}

/// Asks a phone's app the probe through `shell` (one adb shell command, its output or
/// `None`): who owns the provider, then the default user, then each other user, handing each
/// answer to `enough` until it says so. Returns the owner; only for [`ProbeOwner::App`] was
/// anything else asked.
#[cfg(feature = "adb")]
pub(super) async fn ask_app<F, Fut>(
    mut shell: F,
    pc: &DeviceId,
    nonce: &str,
    mut enough: impl FnMut(&str) -> bool,
) -> ProbeOwner
where
    F: FnMut(String) -> Fut,
    Fut: std::future::Future<Output = Option<String>>,
{
    let owner = probe_owner(&shell(owner_command()).await.unwrap_or_default());
    if owner != ProbeOwner::App {
        return owner;
    }
    let mut users: Vec<Option<u32>> = vec![None];
    let mut listed = false;
    while let Some(user) = users.pop() {
        let output = shell(probe_command(user, pc, nonce)).await.unwrap_or_default();
        if enough(&output) {
            break;
        }
        if !listed {
            listed = true;
            let output = shell("pm list users".to_owned()).await.unwrap_or_default();
            users = parse_users(&output).into_iter().take(MAX_PROBED_USERS).rev().map(Some).collect();
        }
    }
    owner
}

/// Gives the phone `nonce` through adb. Returns whether `am` says it went through.
#[cfg(feature = "adb")]
pub(super) async fn send_nonce(adb_addr: SocketAddr, serial: &str, nonce: &str) -> bool {
    match nectarlink_adb::shell_output(adb_addr, serial, &nonce_command(nonce), 1024).await {
        Ok(output) => {
            let ok = wake_went_through(&output);
            tracing::debug!(serial = %shown_serial(serial), ok, "gave a USB phone a tunnel nonce");
            ok
        }
        Err(e) => {
            tracing::debug!(serial = %shown_serial(serial), error = %e, "couldn't give a USB phone a tunnel nonce");
            false
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct UsbHello {
    pub(super) v: u8,
    pub(super) id: String,
    pub(super) name: String,
    /// The phone only connects through the cable: the PC starts its service
    /// while the cable is connected, and wakes it when it isn't running.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(super) usb_only: bool,
    /// From a PC: the nonce it just gave the phone through adb (see [`UsbNonces`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) nonce: Option<String>,
}

/// What the other end's hello said.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PeerHello {
    pub id: DeviceId,
    pub name: String,
    pub usb_only: bool,
    pub nonce: Option<String>,
}

pub(crate) async fn write_hello(
    stream: &mut TcpStream,
    id: &DeviceId,
    name: &str,
    usb_only: bool,
    nonce: Option<&str>,
) -> Result<()> {
    let hello = UsbHello {
        v: 1,
        id: id.to_string(),
        name: name.to_owned(),
        usb_only,
        nonce: nonce.map(str::to_owned),
    };
    let payload = serde_json::to_vec(&hello).map_err(|e| Error::Internal(e.to_string()))?;
    if payload.is_empty() || payload.len() > MAX_HELLO_BYTES {
        return Err(Error::Protocol("invalid USB hello length".into()));
    }
    stream.write_all(MAGIC).await.map_err(|e| Error::Network(e.to_string()))?;
    stream
        .write_all(&(payload.len() as u16).to_be_bytes())
        .await
        .map_err(|e| Error::Network(e.to_string()))?;
    stream.write_all(&payload).await.map_err(|e| Error::Network(e.to_string()))?;
    stream.flush().await.map_err(|e| Error::Network(e.to_string()))?;
    Ok(())
}

pub(crate) async fn read_hello(stream: &mut TcpStream) -> Result<PeerHello> {
    let mut magic = [0u8; 4];
    stream.read_exact(&mut magic).await.map_err(|e| Error::Network(e.to_string()))?;
    if &magic != MAGIC {
        return Err(Error::Protocol("invalid USB tunnel magic".into()));
    }
    let mut len_buf = [0u8; 2];
    stream.read_exact(&mut len_buf).await.map_err(|e| Error::Network(e.to_string()))?;
    let len = u16::from_be_bytes(len_buf) as usize;
    if !(1..=MAX_HELLO_BYTES).contains(&len) {
        return Err(Error::Protocol(format!("invalid USB hello size {len}")));
    }
    let mut payload = vec![0u8; len];
    stream.read_exact(&mut payload).await.map_err(|e| Error::Network(e.to_string()))?;
    parse_hello(&payload)
}

pub(super) fn parse_hello(payload: &[u8]) -> Result<PeerHello> {
    let hello: UsbHello =
        serde_json::from_slice(payload).map_err(|e| Error::Protocol(format!("invalid USB hello: {e}")))?;
    let id: DeviceId =
        hello.id.parse().map_err(|_| Error::Protocol("invalid DeviceId in USB hello".into()))?;
    let name: String = hello.name.trim().chars().take(64).collect();
    Ok(PeerHello { id, name, usb_only: hello.usb_only, nonce: hello.nonce })
}

/// PC: sends this end's hello (with `nonce`, if the phone was just given one) and
/// reads the phone's.
pub(crate) async fn exchange_hello(
    stream: &mut TcpStream,
    local_id: &DeviceId,
    local_name: &str,
    nonce: Option<&str>,
) -> Result<PeerHello> {
    tokio::time::timeout(HELLO_TIMEOUT, async {
        write_hello(stream, local_id, local_name, false, nonce).await?;
        read_hello(stream).await
    })
    .await
    .map_err(|_| Error::Timeout)?
}

/// What the relay socket asks the system to hold each way, as much as iroh asks for its own.
const RELAY_BUFFER: usize = 7 * 1024 * 1024;

/// The socket between iroh and the cable. The system's default holds about a millisecond of a
/// fast cable's data: each short wait dropped packets, which slowed the transfer down (#1805).
/// Linux gives at most `net.core.rmem_max` and `wmem_max`.
async fn relay_socket() -> std::io::Result<UdpSocket> {
    let udp = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await?;
    let socket = socket2::SockRef::from(&udp);
    for (which, asked) in [
        ("receive", socket.set_recv_buffer_size(RELAY_BUFFER)),
        ("send", socket.set_send_buffer_size(RELAY_BUFFER)),
    ] {
        if let Err(e) = asked {
            tracing::debug!(which, error = %e, "the USB relay keeps the system's buffer");
        }
    }
    Ok(udp)
}

/// Binds the phone's USB tunnel listener: `preferred_port`, or the next free one of
/// [`USB_PORT_COUNT`] (another Android profile with NectarLink holds it; profiles share
/// the loopback). A port outside that range would never be reached by the PC, so there
/// is no listener then. `0` binds any free port (tests).
pub(super) fn bind_phone_listener(preferred_port: u16) -> Option<std::net::TcpListener> {
    if preferred_port == 0 {
        return std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).ok();
    }
    let listener = (0..USB_PORT_COUNT).find_map(|offset| {
        let port = preferred_port.checked_add(offset)?;
        std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, port)).ok()
    });
    if listener.is_none() {
        tracing::warn!(port = preferred_port, "no free USB tunnel port; USB connections are off");
    }
    listener
}

/// Maximum concurrent accepted connections on the phone loopback listener.
const MAX_PHONE_LISTENER_CONNECTIONS: usize = 16;

/// Starts the phone-side loopback TCP listener (`127.0.0.1:<preferred_port>`, or the
/// next free one of its range). Returns the bound TCP port.
pub(crate) fn start_phone_listener(shared: &Arc<Shared>, preferred_port: u16) -> Option<u16> {
    let std_listener = bind_phone_listener(preferred_port)?;
    std_listener.set_nonblocking(true).ok()?;
    let port = std_listener.local_addr().ok()?.port();
    let listener = TcpListener::from_std(std_listener).ok()?;
    shared.usb_listener_port.store(port, Ordering::Relaxed);

    let weak = Arc::downgrade(shared);
    let cancel = shared.cancel.clone();
    let permits = Arc::new(tokio::sync::Semaphore::new(MAX_PHONE_LISTENER_CONNECTIONS));
    tokio::spawn(async move {
        loop {
            let accepted = tokio::select! {
                _ = cancel.cancelled() => return,
                res = listener.accept() => res,
            };
            let (mut stream, peer_addr) = match accepted {
                Ok(pair) => pair,
                Err(e) => {
                    tracing::debug!(error = %e, "USB listener accept failed");
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    continue;
                }
            };
            if !peer_addr.ip().to_canonical().is_loopback() {
                continue;
            }
            let Ok(permit) = Arc::clone(&permits).try_acquire_owned() else {
                tracing::debug!("USB listener at connection limit; dropping excess connection");
                drop(stream);
                continue;
            };
            let _ = stream.set_nodelay(true);
            let Some(node) = weak.upgrade() else { return };
            tokio::spawn(async move {
                let _permit = permit;
                let local_name = node.local.read().unwrap_or_else(|e| e.into_inner()).device.name.clone();
                let Ok(Ok(hello)) = tokio::time::timeout(HELLO_TIMEOUT, read_hello(&mut stream)).await else {
                    return;
                };
                let (pc_id, pc_name) = (hello.id, hello.name);
                if pc_id == node.id {
                    return;
                }
                // Opened by adb, which gave this phone the nonce first; anything else on the
                // phone could have opened it otherwise.
                let from_adb = hello
                    .nonce
                    .as_deref()
                    .is_some_and(|nonce| node.usb_nonces.take(&pc_id, nonce, Instant::now()));
                if node.bluetooth_only.here(&pc_id) {
                    let answered = tokio::time::timeout(
                        HELLO_TIMEOUT,
                        write_hello(&mut stream, &node.id, &local_name, node.usb_only(), None),
                    );
                    if matches!(answered.await, Ok(Ok(()))) {
                        node.leave_cable_unused(&pc_id, stream, &node.cancel).await;
                    }
                    return;
                }
                let Some(iroh_port) = node.bound_v4_port() else { return };
                let Ok(udp) = relay_socket().await else { return };
                let Ok(bridge_addr) = udp.local_addr() else { return };
                let bridge_port = bridge_addr.port();

                let tunnel_cancel = node.cancel.child_token();
                node.register_usb_bridge_port(bridge_port, pc_id);
                node.on_usb_tunnel_accepted(pc_id, pc_name, bridge_addr, tunnel_cancel.clone(), from_adb);

                if !matches!(
                    tokio::time::timeout(
                        HELLO_TIMEOUT,
                        write_hello(&mut stream, &node.id, &local_name, node.usb_only(), None)
                    )
                    .await,
                    Ok(Ok(()))
                ) {
                    node.on_usb_tunnel_disconnected(pc_id, bridge_addr).await;
                    return;
                }

                let default_target = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), iroh_port);
                relay_tcp_udp(&node, stream, udp, default_target, tunnel_cancel).await;

                node.on_usb_tunnel_disconnected(pc_id, bridge_addr).await;
            });
        }
    });
    Some(port)
}

/// Connects to a forwarded phone USB tunnel TCP address (`127.0.0.1:<port>`),
/// runs the `NLQU` handshake, spawns the UDP-over-TCP bridge, and triggers
/// session connection (if paired) or USB auto-pairing (if unpaired).
///
/// `nonce` is one the phone was just given through adb, so it may pair over this tunnel.
/// Without one, adb didn't vouch for the listener: this PC doesn't start pairing over the
/// tunnel, and the listener may not pair with it there without pairing mode either.
pub(crate) async fn connect_usb_tunnel(
    shared: &Arc<Shared>,
    forwarded_tcp: SocketAddr,
    nonce: Option<&str>,
) -> Result<DeviceId> {
    let mut stream = tokio::time::timeout(HELLO_TIMEOUT, TcpStream::connect(forwarded_tcp))
        .await
        .map_err(|_| Error::Timeout)?
        .map_err(|e| Error::Network(e.to_string()))?;
    let _ = stream.set_nodelay(true);

    let local_name = shared.local.read().unwrap_or_else(|e| e.into_inner()).device.name.clone();
    let PeerHello { id: phone_id, name: phone_name, usb_only, .. } =
        exchange_hello(&mut stream, &shared.id, &local_name, nonce).await?;
    if phone_id == shared.id {
        return Err(Error::Protocol("cannot connect USB tunnel to self".into()));
    }
    if shared.bluetooth_only.here(&phone_id) {
        return Err(Error::Denied);
    }
    let iroh_port =
        shared.bound_v4_port().ok_or_else(|| Error::Internal("no local IPv4 QUIC port".into()))?;
    let udp = relay_socket().await.map_err(|e| Error::Network(e.to_string()))?;
    let bridge_addr = udp.local_addr().map_err(|e| Error::Network(e.to_string()))?;
    let bridge_port = bridge_addr.port();

    let tunnel_cancel = shared.cancel.child_token();
    shared.note_usb_only_there(phone_id, usb_only);
    shared.register_usb_bridge_port(bridge_port, phone_id);

    let node = shared.clone();
    let relay_cancel = tunnel_cancel.clone();
    let default_target = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), iroh_port);
    tokio::spawn(async move {
        relay_tcp_udp(&node, stream, udp, default_target, relay_cancel).await;
        node.on_usb_tunnel_disconnected(phone_id, bridge_addr).await;
    });

    let from_adb = nonce.is_some();
    shared.on_usb_tunnel_connected(
        phone_id,
        phone_name,
        bridge_addr,
        tunnel_cancel,
        from_adb,
        from_adb,
        None,
        None,
    );
    Ok(phone_id)
}

pub(super) async fn wait_retry_or_poke(
    cancel: &CancellationToken,
    poked: &mut tokio::sync::watch::Receiver<u64>,
    delay: Duration,
) -> bool {
    tokio::select! {
        _ = cancel.cancelled() => false,
        _ = poked.changed() => true,
        _ = tokio::time::sleep(delay) => true,
    }
}

/// How a tunnel to a phone port went.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Tunnel {
    /// No NectarLink profile answered.
    NoAnswer,
    /// A profile answered, and the tunnel ran until it ended.
    Ended,
    /// A profile this PC isn't paired with answered a hello without a nonce, as this
    /// device: open the tunnel again with one, so the phone can tell adb opened it.
    NeedsNonce(DeviceId),
}

/// What a tunnel's hello carries, from what adb said before it opened.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) enum TunnelPass {
    /// Nothing asked.
    #[default]
    None,
    /// A nonce the phone keeps for this PC; `phone` is the device the probe named, or
    /// `None` for an app older than the probe, given the nonce by the wake broadcast.
    Nonce { nonce: String, phone: Option<DeviceId> },
    /// The probe named another device than this one: a tunnel to it runs, but this PC
    /// doesn't start pairing over it.
    Refused(DeviceId),
}

impl TunnelPass {
    pub(super) fn nonce(&self) -> Option<&str> {
        match self {
            TunnelPass::Nonce { nonce, .. } => Some(nonce),
            _ => None,
        }
    }

    /// Whether adb vouched for `phone` answering this tunnel: `None` when it wasn't asked
    /// about it yet.
    pub(super) fn vouches_for(&self, phone: &DeviceId) -> Option<bool> {
        match self {
            TunnelPass::None => None,
            TunnelPass::Nonce { phone: Some(named), .. } => Some(named == phone),
            TunnelPass::Nonce { phone: None, .. } => Some(true),
            TunnelPass::Refused(named) => (named == phone).then_some(false),
        }
    }
}

/// Runs one tunnel until it ends. `pass` is what adb said before it opened.
#[cfg(feature = "adb")]
pub(super) async fn run_forwarded_session(
    shared: &Arc<Shared>,
    forwarded_tcp: SocketAddr,
    cancel: &CancellationToken,
    target: UsbTarget,
    pass: TunnelPass,
) -> Tunnel {
    let stream = tokio::time::timeout(HELLO_TIMEOUT, TcpStream::connect(forwarded_tcp)).await;
    let Ok(Ok(mut stream)) = stream else {
        tracing::debug!(port = target.phone_port, "nothing answered on the forwarded tunnel port");
        return Tunnel::NoAnswer;
    };
    let _ = stream.set_nodelay(true);
    let local_name = shared.local.read().unwrap_or_else(|e| e.into_inner()).device.name.clone();
    let hello = exchange_hello(&mut stream, &shared.id, &local_name, pass.nonce()).await;
    let PeerHello { id: phone_id, name: phone_name, usb_only: phone_usb_only, .. } = match hello {
        Ok(hello) => hello,
        Err(e) => {
            // The port is open (adb listens on it) but the app behind it didn't answer.
            tracing::debug!(port = target.phone_port, error = %e, "the phone didn't answer the tunnel's hello");
            return Tunnel::NoAnswer;
        }
    };
    tracing::info!(peer = %phone_id.short(), port = target.phone_port, "a USB tunnel is up");
    if phone_id == shared.id {
        return Tunnel::Ended;
    }
    if shared.bluetooth_only.here(&phone_id) {
        shared.leave_cable_unused(&phone_id, stream, cancel).await;
        return Tunnel::Ended;
    }
    let paired = shared.store.is_paired(&phone_id).unwrap_or(false);
    // A paired phone's sessions are checked by their keys, so its tunnel needs no nonce,
    // and the phone isn't woken through adb each time the cable goes in.
    let Some(from_adb) = counts_as_adb(&pass, &phone_id, paired) else {
        return Tunnel::NeedsNonce(phone_id);
    };
    let Some(iroh_port) = shared.bound_v4_port() else { return Tunnel::Ended };
    let Ok(udp) = relay_socket().await else { return Tunnel::Ended };
    let Ok(bridge_addr) = udp.local_addr() else { return Tunnel::Ended };
    let bridge_port = bridge_addr.port();

    // Unless adb vouched for it, no pairing over the tunnel without pairing mode, from
    // either side.
    let auto_pair = target.auto_pair
        && from_adb
        && !target.profiles.lock().unwrap_or_else(|e| e.into_inner()).another_is_paired(target.phone_port);
    let profiles = target.profiles.clone();
    let phone_port = target.phone_port;
    let on_verified: Box<dyn FnOnce() + Send> = Box::new(move || {
        if paired {
            profiles.lock().unwrap_or_else(|e| e.into_inner()).paired.insert(phone_port, phone_id);
        }
    });

    let tunnel_cancel = cancel.child_token();
    shared.note_usb_only_there(phone_id, phone_usb_only);
    shared.register_usb_bridge_port(bridge_port, phone_id);
    shared.on_usb_tunnel_connected(
        phone_id,
        phone_name,
        bridge_addr,
        tunnel_cancel.clone(),
        auto_pair,
        from_adb,
        Some((target.serial.clone(), target.adb_addr)),
        Some(on_verified),
    );
    if phone_usb_only {
        // Connected: it should run in the foreground, with its notification. Android
        // may refuse the app that, from the background; the shell may ask.
        let (adb_addr, serial) = (target.adb_addr, target.serial.clone());
        tokio::spawn(async move {
            wake_phone(adb_addr, &serial, Wake::Service).await;
        });
    }

    let default_target = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), iroh_port);
    relay_tcp_udp(shared, stream, udp, default_target, tunnel_cancel).await;

    target.profiles.lock().unwrap_or_else(|e| e.into_inner()).paired.remove(&target.phone_port);
    shared.on_usb_tunnel_disconnected(phone_id, bridge_addr).await;
    Tunnel::Ended
}

/// Bridges UDP datagrams on `udp` to length-prefixed frames (`u16` big-endian)
/// on `stream`. Pre-initializes the local UDP peer target to `default_target`
/// (`127.0.0.1:<iroh_port>`) and updates it whenever a datagram arrives from a
/// local port that may use the tunnel ([`Shared::may_use_tunnel`]).
pub(crate) async fn relay_tcp_udp(
    shared: &Arc<Shared>,
    stream: TcpStream,
    udp: UdpSocket,
    default_target: SocketAddr,
    cancel: CancellationToken,
) {
    let shared = shared.clone();
    // Only a cable's: with USB only on, what comes over Bluetooth is ignored too.
    let is_cable = udp.local_addr().is_ok_and(|bridge| !shared.is_bt_port(bridge.port()));
    let ignored = is_cable.then(|| shared.ignored_greetings.subscribe());
    let known = move |from: SocketAddr| from.ip().is_loopback() && shared.may_use_tunnel(from.port());
    relay_until_silent(stream, udp, default_target, known, ignored, cancel, TUNNEL_SILENCE_LIMIT).await;
}

/// [`relay_tcp_udp`] that also returns once frames have been sent for
/// `silence_limit` without any coming back, and that answers with an empty frame when
/// it only gets some ([`TUNNEL_ANSWERS_PER_LIMIT`]). Datagrams from a sender that isn't `known`
/// are dropped, and answers never go to it. `ignored` changes each time a connection that
/// began off the cable was ignored ([`Greetings`]).
pub(super) async fn relay_until_silent(
    stream: TcpStream,
    udp: UdpSocket,
    default_target: SocketAddr,
    known: impl Fn(SocketAddr) -> bool + Send + Sync,
    ignored: Option<tokio::sync::watch::Receiver<u64>>,
    cancel: CancellationToken,
    silence_limit: Duration,
) {
    let (tcp_read, mut tcp_write) = stream.into_split();
    let known = &known;
    let udp_recv = Arc::new(udp);
    let udp_send = udp_recv.clone();
    let udp_again = udp_recv.clone();
    let target = Arc::new(Mutex::new(default_target));
    let target_for_again = target.clone();
    let greetings = Arc::new(Greetings::default());
    let greetings_on_send = greetings.clone();
    let greetings_on_recv = greetings.clone();
    let target_for_recv = target.clone();
    let watch = Arc::new(SilenceWatch::default());
    let watch_on_send = watch.clone();
    let watch_on_recv = watch.clone();
    // The same the other way: since when frames came with none going back.
    let owed = Arc::new(SilenceWatch::default());
    let owed_on_recv = owed.clone();
    let answer_after = silence_limit / TUNNEL_ANSWERS_PER_LIMIT;
    // A frame on its way out: it can sit forever on a far end that stopped reading,
    // so an answer that arrives meanwhile restarts the wait instead of ending it.
    let writing = Arc::new(AtomicBool::new(false));
    let writing_on_recv = writing.clone();

    let udp_to_tcp = async move {
        // Datagrams already waiting go out with the first, framed one after
        // another in a single write: one write per batch, where a length and a
        // datagram written apart made two (and two TCP segments, with Nagle off).
        let mut batch = vec![0u8; RELAY_BATCH_BYTES];
        // The last sender that was found to be known, so a stream of its datagrams is
        // looked at once.
        let mut trusted = default_target;
        let mut accepts = move |from: SocketAddr| {
            if from != trusted {
                if !known(from) {
                    return false;
                }
                trusted = from;
            }
            true
        };
        loop {
            let got = tokio::select! {
                biased;
                got = udp_recv.recv_from(&mut batch[2..FRAME_ROOM]) => got,
                () = owed.silent_for(answer_after) => {
                    // An empty frame says this end is there. Every version skips it,
                    // and it asks for no answer itself.
                    tcp_write.write_all(&[0, 0]).await?;
                    owed.answered(false);
                    continue;
                }
            };
            let (n, mut from) = match got {
                Ok((_, from)) if !accepts(from) => continue,
                Ok(got) => got,
                Err(e) if reports_a_closed_port(&e) => continue,
                Err(e) => return Err(e),
            };
            let mut len = 0;
            if n > 0 {
                batch[..2].copy_from_slice(&(n as u16).to_be_bytes());
                len = 2 + n;
            }
            let mut failed = None;
            while batch.len() - len >= FRAME_ROOM {
                match udp_recv.try_recv_from(&mut batch[len + 2..len + FRAME_ROOM]) {
                    Ok((0, _)) => {}
                    Ok((_, at)) if !accepts(at) => {}
                    Ok((n, at)) => {
                        batch[len..len + 2].copy_from_slice(&(n as u16).to_be_bytes());
                        len += 2 + n;
                        from = at;
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                    Err(e) if reports_a_closed_port(&e) => {}
                    // Reported after what's gathered goes out, as it would have been.
                    Err(e) => {
                        failed = Some(e);
                        break;
                    }
                }
            }
            if len > 0 {
                greetings_on_send.answered();
                *target_for_recv.lock().unwrap_or_else(|e| e.into_inner()) = from;
                writing.store(true, Ordering::Relaxed);
                watch_on_send.sent();
                tcp_write.write_all(&batch[..len]).await?;
                writing.store(false, Ordering::Relaxed);
                owed.answered(false);
            }
            if let Some(e) = failed {
                return Err(e);
            }
        }
        #[allow(unreachable_code)]
        Ok::<(), std::io::Error>(())
    };

    let tcp_to_udp = async move {
        // Frames come out of a buffer: two reads per frame were two system calls each.
        let mut tcp_read = tokio::io::BufReader::with_capacity(RELAY_BATCH_BYTES, tcp_read);
        let mut buf = vec![0u8; 65535];
        loop {
            let mut len_buf = [0u8; 2];
            tcp_read.read_exact(&mut len_buf).await?;
            watch_on_recv.answered(writing_on_recv.load(Ordering::Relaxed));
            let len = u16::from_be_bytes(len_buf) as usize;
            if len == 0 {
                continue;
            }
            owed_on_recv.sent();
            tcp_read.read_exact(&mut buf[..len]).await?;
            let mut dest = *target.lock().unwrap_or_else(|e| e.into_inner());
            // The last sender is gone, as the tunnel's check is once it's done: what comes
            // now is for this node, which may not have sent anything here yet.
            if dest != default_target && !known(dest) {
                dest = default_target;
            }
            greetings_on_recv.came(&buf[..len]);
            let _ = udp_send.send_to(&buf[..len], dest).await;
        }
        #[allow(unreachable_code)]
        Ok::<(), std::io::Error>(())
    };

    let greet_again = async move {
        let Some(mut ignored) = ignored else { return std::future::pending().await };
        while ignored.changed().await.is_ok() {
            // The first a moment later, as it's only about to be ignored; the second for a
            // machine that's busy.
            for wait in [20, 130] {
                tokio::time::sleep(Duration::from_millis(wait)).await;
                let dest = *target_for_again.lock().unwrap_or_else(|e| e.into_inner());
                for greeting in greetings.unanswered() {
                    let _ = udp_again.send_to(&greeting, dest).await;
                }
            }
        }
        std::future::pending::<()>().await;
    };

    tokio::select! {
        () = greet_again => {}
        _ = cancel.cancelled() => {}
        _ = udp_to_tcp => {}
        _ = tcp_to_udp => {}
        () = watch.silent_for(silence_limit) => tracing::info!("USB tunnel stopped answering; closing it"),
    }
}

/// How long a greeting is kept: the other device sends it again after a second.
const GREETING_KEPT: Duration = Duration::from_secs(1);
/// Room for the largest greeting, which takes two datagrams, sent twice.
const GREETINGS_MAX: usize = 4;

/// The first datagrams of connections that came through the cable and have no answer yet.
///
/// With USB only on, a connection that begins over Wi-Fi is ignored, for its copy through
/// the cable to open it ([`Shared::waits_for_the_cable`]). QUIC knows the two as one
/// connection, so a copy that came before the other was ignored is gone with it. The next
/// ones follow after 1, 2, 4 and 8 s, and can go the same way. So the copy is handed over
/// again right after.
#[derive(Default)]
pub(super) struct Greetings(Mutex<std::collections::VecDeque<(Instant, Vec<u8>)>>);

impl Greetings {
    fn kept(&self) -> std::sync::MutexGuard<'_, std::collections::VecDeque<(Instant, Vec<u8>)>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn came(&self, datagram: &[u8]) {
        // A QUIC Initial: a long header (the top bit) of type 0.
        if datagram.first().is_none_or(|first| first & 0b1011_0000 != 0b1000_0000) {
            return;
        }
        let mut kept = self.kept();
        if kept.len() == GREETINGS_MAX {
            kept.pop_front();
        }
        kept.push_back((Instant::now(), datagram.to_vec()));
    }

    /// Something goes back through the cable: what came was heard.
    fn answered(&self) {
        self.kept().clear();
    }

    fn unanswered(&self) -> Vec<Vec<u8>> {
        let mut kept = self.kept();
        kept.retain(|(at, _)| at.elapsed() < GREETING_KEPT);
        kept.iter().map(|(_, datagram)| datagram.clone()).collect()
    }
}

/// Whether a failed receive on a bridge's UDP socket only reports that an earlier
/// datagram found its port closed: Windows fails the socket's next receive with
/// `WSAECONNRESET` on the ICMP "port unreachable" for an unconnected socket's send.
/// A bridge answers whichever local socket sent last, and the PC's tunnel probe
/// (`Shared::probe_usb_tunnel`) closes its own once it has dialed through, so the
/// phone's last word to the probe can find it closed. The socket itself is fine,
/// and the tunnel must stay up for the dial that comes next.
fn reports_a_closed_port(e: &std::io::Error) -> bool {
    matches!(e.kind(), std::io::ErrorKind::ConnectionReset | std::io::ErrorKind::ConnectionRefused)
}

/// Since when a tunnel's frames have gone out with nothing coming back, and a
/// wake-up for the watchdog when that starts: it sleeps without a timer while
/// everything sent has been answered, instead of looking every few seconds.
#[derive(Default)]
pub(super) struct SilenceWatch {
    since: Mutex<Option<Instant>>,
    started: tokio::sync::Notify,
}

impl SilenceWatch {
    pub(super) fn since(&self) -> std::sync::MutexGuard<'_, Option<Instant>> {
        self.since.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Frames went out: starts the wait for an answer unless one is running.
    pub(super) fn sent(&self) {
        let mut since = self.since();
        if since.is_none() {
            *since = Some(Instant::now());
            drop(since);
            // A stored permit if the watchdog isn't waiting yet: it looks again.
            self.started.notify_one();
        }
    }

    /// A frame came back. While a frame is still on its way out the wait
    /// starts over (the far end is alive but may not be reading); otherwise
    /// everything sent has been answered.
    pub(super) fn answered(&self, still_writing: bool) {
        let mut since = self.since();
        let was_waiting = since.is_some();
        *since = still_writing.then(Instant::now);
        drop(since);
        if still_writing && !was_waiting {
            self.started.notify_one();
        }
    }

    /// Returns once frames have gone `limit` without an answer.
    pub(super) async fn silent_for(&self, limit: Duration) {
        loop {
            let started = self.started.notified();
            tokio::pin!(started);
            started.as_mut().enable();
            let since = *self.since();
            match since {
                None => started.await,
                Some(at) => {
                    let waited = at.elapsed();
                    if waited >= limit {
                        return;
                    }
                    // An answer meanwhile moves `since` on; it's read again after this.
                    tokio::time::sleep(limit - waited).await;
                }
            }
        }
    }
}
