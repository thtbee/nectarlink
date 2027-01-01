// SPDX-License-Identifier: MPL-2.0

use super::*;

/// One plugged-in phone: a tunnel per profile port (see [`USB_PORT_COUNT`]).
pub(super) async fn run_serial_worker(
    shared: Arc<Shared>,
    adb_addr: SocketAddr,
    serial: String,
    cancel: CancellationToken,
) {
    let profiles = Arc::new(Mutex::new(SerialProfiles::default()));
    let mut ports = tokio::task::JoinSet::new();
    for offset in 0..USB_PORT_COUNT {
        ports.spawn(run_port_worker(
            shared.clone(),
            adb_addr,
            serial.clone(),
            DEFAULT_USB_PORT + offset,
            cancel.clone(),
            profiles.clone(),
        ));
    }
    while ports.join_next().await.is_some() {}
}

/// What the tunnels to one phone's profiles reached, keyed by phone port.
#[derive(Default)]
pub(super) struct SerialProfiles {
    pub(super) paired: HashMap<u16, DeviceId>,
}

impl SerialProfiles {
    /// Whether a profile other than the one on `port` is already paired with this PC.
    /// Then the phone is known here, and a second profile (work, a cloned app) is paired
    /// only by hand, rather than asking each time it's plugged in.
    pub(super) fn another_is_paired(&self, port: u16) -> bool {
        self.paired.keys().any(|p| *p != port)
    }
}

/// Removes the adb forwards that are open, for at most half a second: this node stops, and
/// the workers that opened them may not get to it any more.
pub(crate) async fn remove_forwards(shared: &Shared) {
    let open = std::mem::take(&mut *shared.usb_forwards.lock().unwrap_or_else(|e| e.into_inner()));
    let mut removing = tokio::task::JoinSet::new();
    for (adb_addr, serial, port) in open {
        removing.spawn(async move {
            let _ = nectarlink_adb::kill_forward_tcp(adb_addr, &serial, port).await;
        });
    }
    let _ = tokio::time::timeout(Duration::from_millis(500), async {
        while removing.join_next().await.is_some() {}
    })
    .await;
}

async fn run_port_worker(
    shared: Arc<Shared>,
    adb_addr: SocketAddr,
    serial: String,
    phone_port: u16,
    cancel: CancellationToken,
    profiles: Arc<Mutex<SerialProfiles>>,
) {
    let mut poked = shared.usb_poke.subscribe();
    let mut delay = ADB_RETRY_DELAY;
    let mut wake_gate = WakeGate::default();
    // What adb just said about this port, for the next tunnel's hello.
    let mut pass = TunnelPass::None;
    let mut refused_delay = REFUSED_RETRY_DELAY;
    // Probes in a row that got no answer (see [`pass_after`]).
    let mut unanswered = 0;
    while !cancel.is_cancelled() {
        if !nectarlink_adb::is_serial_allowed(&serial) {
            return;
        }
        let mut answered = false;
        let forward = nectarlink_adb::forward_tcp(adb_addr, &serial, 0, phone_port).await;
        let forward_failed = forward.is_err();
        if let Err(e) = &forward {
            tracing::debug!(serial = %shown_serial(&serial), phone_port, error = %e, "adb wouldn't forward the tunnel port");
        }
        if let Ok(host_port) = forward {
            let open = (adb_addr, serial.clone(), host_port);
            shared.usb_forwards.lock().unwrap_or_else(|e| e.into_inner()).insert(open.clone());
            let forwarded = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), host_port);
            let target = UsbTarget {
                phone_port,
                auto_pair: auto_pairs(&serial),
                profiles: profiles.clone(),
                serial: serial.clone(),
                adb_addr,
            };
            let started = Instant::now();
            let outcome =
                run_forwarded_session(&shared, forwarded, &cancel, target, std::mem::take(&mut pass)).await;
            if outcome == Tunnel::Ended {
                tracing::info!(serial = %shown_serial(&serial), phone_port, secs = started.elapsed().as_secs(), "a USB tunnel ended");
                // A tunnel ran: when the next one is asked about, it gets its tries again.
                unanswered = 0;
            }
            let _ = nectarlink_adb::kill_forward_tcp(adb_addr, &serial, host_port).await;
            shared.usb_forwards.lock().unwrap_or_else(|e| e.into_inner()).remove(&open);
            answered = outcome != Tunnel::NoAnswer;
            if let Tunnel::NeedsNonce(phone) = outcome {
                // A phone this PC isn't paired with: it takes pairing only on a tunnel adb
                // opened. The next hello carries the nonce whether or not the phone took
                // it, so a phone that didn't gets a tunnel all the same, without pairing.
                let (proof, nonce) = pass_for(adb_addr, &serial, &shared.id, phone).await;
                pass = pass_after(proof, nonce, phone, &mut unanswered);
                wake_gate.answered();
                if matches!(pass, TunnelPass::Nonce { .. }) {
                    refused_delay = REFUSED_RETRY_DELAY;
                    continue;
                }
                // Refused, or no answer yet (then the next tunnel asks again, a few times
                // at most). A listener that answers each hello as someone new would
                // otherwise keep this PC probing: wait longer each time. A poke cuts the
                // wait short only after no answer.
                let poke = proof == TunnelProof::NoAnswer;
                tokio::select! {
                    _ = cancel.cancelled() => return,
                    _ = poked.changed(), if poke => {}
                    _ = tokio::time::sleep(refused_delay) => {}
                }
                refused_delay = (refused_delay * 2).min(REFUSED_MAX_DELAY);
                continue;
            }
        }
        // Nobody on the usual port: the app may not be running (a phone that only
        // connects through the cable stops while it's idle), or too frozen to answer.
        // Also when this app started with the cable already in.
        if answered {
            wake_gate.answered();
        } else if phone_port == DEFAULT_USB_PORT && wake_gate.due(Instant::now()) {
            let went_through = wake_phone(adb_addr, &serial, Wake::Process).await;
            wake_gate.note(Instant::now(), went_through);
            if went_through {
                // Soon enough for the app to have started.
                delay = ADB_RETRY_DELAY;
            }
        }
        delay = next_port_delay(delay, answered, phone_port == DEFAULT_USB_PORT, forward_failed);
        tokio::select! {
            _ = cancel.cancelled() => return,
            _ = poked.changed() => delay = ADB_RETRY_DELAY,
            _ = tokio::time::sleep(delay) => {}
        }
    }
}

/// Asks the adb device at `serial` ([`prove_tunnel`]), over the connection with adb's number
/// `transport` when it's known: two can have the same serial.
pub(super) async fn prove_serial(
    adb_addr: SocketAddr,
    serial: &str,
    transport: Option<u64>,
    pc: &DeviceId,
    nonce: &str,
    phone: DeviceId,
) -> TunnelProof {
    let shell = |command: String| async move {
        let output = async {
            match transport {
                Some(number) => {
                    nectarlink_adb::shell_output_over(adb_addr, number, &command, PROBE_OUTPUT_LIMIT).await
                }
                None => nectarlink_adb::shell_output(adb_addr, serial, &command, PROBE_OUTPUT_LIMIT).await,
            }
        };
        tokio::time::timeout(PROBE_COMMAND_LIMIT, output).await.ok()?.ok()
    };
    tokio::time::timeout(PROBE_LIMIT, prove_tunnel(shell, pc, nonce, &phone)).await.unwrap_or_else(|_| {
        tracing::debug!(serial = %shown_serial(serial), "an adb phone's probe took too long");
        TunnelProof::NoAnswer
    })
}

/// Asks the phone through adb to keep a fresh nonce for `pc`, before a tunnel to the
/// listener that answered as `phone`. Returns what adb said and the nonce, which an older
/// app has been given on the wake broadcast.
async fn pass_for(
    adb_addr: SocketAddr,
    serial: &str,
    pc: &DeviceId,
    phone: DeviceId,
) -> (TunnelProof, String) {
    let nonce = new_nonce();
    let proof = prove_serial(adb_addr, serial, None, pc, &nonce, phone).await;
    match proof {
        TunnelProof::Vouched => {
            tracing::debug!(serial = %shown_serial(serial), peer = %phone.short(), "a USB phone keeps a tunnel nonce");
        }
        TunnelProof::Refused => {
            tracing::info!(serial = %shown_serial(serial), peer = %phone.short(), "a USB tunnel answered as a device the phone's app isn't; not pairing over it");
        }
        TunnelProof::NoAnswer => {
            tracing::info!(serial = %shown_serial(serial), peer = %phone.short(), "a USB phone's app didn't say which device it is");
        }
        TunnelProof::Unsupported => {
            send_nonce(adb_addr, serial, &nonce).await;
        }
    }
    (proof, nonce)
}

/// Checks via [`prove_tunnel`] that the adb device at `serial` is the paired `phone` running
/// NectarLink's own `adbprobe` provider (strictly `TunnelProof::Vouched`), used before starting
/// Elevated over wireless adb.
pub(crate) async fn verify_adb_peer(
    adb_addr: SocketAddr,
    serial: &str,
    pc: &DeviceId,
    phone: DeviceId,
) -> bool {
    hand_nonce(adb_addr, serial, None, pc, &new_nonce(), phone).await
}

/// Has the app of the adb device at `serial` keep `nonce` for `pc`, through its shell.
/// Whether that app is `phone`'s and answered. `transport`: see [`prove_serial`].
pub(crate) async fn hand_nonce(
    adb_addr: SocketAddr,
    serial: &str,
    transport: Option<u64>,
    pc: &DeviceId,
    nonce: &str,
    phone: DeviceId,
) -> bool {
    matches!(prove_serial(adb_addr, serial, transport, pc, nonce, phone).await, TunnelProof::Vouched)
}

/// What the next tunnel's hello carries after adb said `proof` about the listener that
/// answered as `phone`. `unanswered` counts the probes in a row that got no answer: the
/// next tunnel asks again, until [`MAX_UNANSWERED_PROBES`], then the listener is refused.
pub(super) fn pass_after(
    proof: TunnelProof,
    nonce: String,
    phone: DeviceId,
    unanswered: &mut u32,
) -> TunnelPass {
    match proof {
        TunnelProof::Vouched => {
            *unanswered = 0;
            TunnelPass::Nonce { nonce, phone: Some(phone) }
        }
        TunnelProof::Unsupported => {
            *unanswered = 0;
            TunnelPass::Nonce { nonce, phone: None }
        }
        TunnelProof::Refused => TunnelPass::Refused(phone),
        TunnelProof::NoAnswer => {
            *unanswered += 1;
            if *unanswered >= MAX_UNANSWERED_PROBES { TunnelPass::Refused(phone) } else { TunnelPass::None }
        }
    }
}

/// Whether a tunnel this PC opened with `pass`, whose hello `answered`, counts as one adb
/// opened, so pairing over it needs no pairing mode: unless adb said something other than
/// the phone's app answered it. `None` when adb must be asked first: a device this PC isn't
/// paired with, that `pass` says nothing about. A paired phone's tunnel counts (its keys
/// are checked, and a hello can't claim its ID without them).
pub(super) fn counts_as_adb(pass: &TunnelPass, answered: &DeviceId, paired: bool) -> Option<bool> {
    let vouched = pass.vouches_for(answered);
    if !paired && vouched.is_none() {
        return None;
    }
    Some(vouched != Some(false))
}

/// The phone port a tunnel goes to, and what it may do once it knows who answered.
pub(super) struct UsbTarget {
    pub(super) phone_port: u16,
    pub(super) auto_pair: bool,
    pub(super) profiles: Arc<Mutex<SerialProfiles>>,
    /// The phone's adb serial, so its Elevated helper can be started over USB.
    pub(super) serial: String,
    pub(super) adb_addr: SocketAddr,
}

/// Whether plugging in this device should start pairing on its own. Android
/// emulators show up in adb like phones, but a developer running one almost
/// never means to pair it, and the prompt would come back on every restart.
/// They can still be paired by hand.
pub(super) fn auto_pairs(serial: &str) -> bool {
    !serial.trim().starts_with("emulator-")
}
