// SPDX-License-Identifier: MPL-2.0

use super::*;

/// The phone app's provider that answers [`probe_command`] (`${applicationId}.adbprobe`).
const PROBE_AUTHORITY: &str = "app.nectarlink.adbprobe";
/// The provider's column holding the phone's device ID.
const PROBE_COLUMN: &str = "phone";
/// The one holding its signature on the answer; 0.1.7 had none.
const SIGNATURE_COLUMN: &str = "sig";
/// Enough of `content query`'s output for an answer; an error's stack trace is cut short.
pub(super) const PROBE_OUTPUT_LIMIT: usize = 1024;
/// Android users probed at most, beyond the default one (work profiles, cloned apps).
pub(super) const MAX_PROBED_USERS: usize = 8;
/// How long one probe's adb command may take: a phone that is slow to answer is refused.
pub(super) const PROBE_COMMAND_LIMIT: Duration = Duration::from_secs(5);
/// How long all of one tunnel's probes may take together.
pub(super) const PROBE_LIMIT: Duration = Duration::from_secs(20);
/// After adb refused a listener, the first wait before asking again; it doubles each time
/// up to [`REFUSED_MAX_DELAY`], so a listener that keeps answering as someone new can't
/// keep this PC asking.
pub(super) const REFUSED_RETRY_DELAY: Duration = Duration::from_secs(2);
pub(super) const REFUSED_MAX_DELAY: Duration = Duration::from_secs(60);
/// Probes in a row that got no answer at all (adb slow or failing, the app busy) before
/// the listener is refused for as long as its tunnel runs.
pub(super) const MAX_UNANSWERED_PROBES: u32 = 3;
/// The first Android `versionCode` with the probe's provider: 0.1.7, its nightlies and
/// canaries (build.gradle.kts: 1.2.3 is 10203999, its nightly N 10203000 + N). An app from
/// this one on that adb shows without the provider is not taken for an older one.
const PROBE_SINCE_VERSION_CODE: u64 = 107_000;

/// Asks adb which package owns [`PROBE_AUTHORITY`]: it lists the authority under the
/// phone's app only when that app declares it, and the app's `versionCode` shows that
/// the package was found at all.
pub(super) fn owner_command() -> String {
    format!("dumpsys package {PHONE_PACKAGE} | grep -A1 -F -e '[{PROBE_AUTHORITY}]:' -e 'versionCode='")
}

/// Who answers [`probe_command`] on this phone, from [`owner_command`]'s output.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ProbeOwner {
    /// The phone's app declares the provider: only its answer counts.
    App,
    /// The phone's app is there but is older than the provider. Another app may have
    /// taken the authority, so it isn't asked.
    OlderApp,
    /// No phone app, adb didn't say, or it said something this doesn't read: nothing is
    /// vouched for.
    Unknown,
}

/// Reads [`owner_command`]'s output: `[<authority>]:` with `Provider{.. <package>/..}` on
/// the next line, and `versionCode=<n>` for the package. An older app only on positive
/// evidence: its version is below [`PROBE_SINCE_VERSION_CODE`] and the authority isn't
/// mentioned at all, so output in a form this doesn't expect never reads as one.
pub(super) fn probe_owner(output: &str) -> ProbeOwner {
    let header = format!("[{PROBE_AUTHORITY}]:");
    let provider = format!(" {PHONE_PACKAGE}/");
    let mut lines = output.lines();
    while let Some(line) = lines.next() {
        if line.trim() == header
            && lines
                .next()
                .is_some_and(|next| next.trim_start().starts_with("Provider{") && next.contains(&provider))
        {
            return ProbeOwner::App;
        }
    }
    if output.contains(PROBE_AUTHORITY) {
        return ProbeOwner::Unknown;
    }
    // Every `versionCode=` line must read, and all be older (an updated system app has two).
    let mut versions =
        output.lines().filter_map(|line| line.trim_start().strip_prefix("versionCode=")).peekable();
    if versions.peek().is_none() {
        return ProbeOwner::Unknown;
    }
    let older = versions.all(|rest| {
        let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
        digits.parse::<u64>().is_ok_and(|code| code < PROBE_SINCE_VERSION_CODE)
    });
    if older { ProbeOwner::OlderApp } else { ProbeOwner::Unknown }
}

/// Asks the phone's app, through adb, to keep `nonce` for `pc` and say which device it
/// is. Only the shell or root gets an answer (the provider checks the caller's UID).
/// `user` picks an Android user (a work profile); `None` is `content`'s default.
pub(super) fn probe_command(user: Option<u32>, pc: &DeviceId, nonce: &str) -> String {
    let user = user.map(|user| format!("--user {user} ")).unwrap_or_default();
    format!("content query {user}--uri content://{PROBE_AUTHORITY}/usb/{pc}/{nonce}")
}

/// The device a probe's answer names: `content query` prints `Row: 0 phone=<id>, sig=<hex>`.
/// Anything else is no answer: `No result found.`, an error (`Could not find provider`, which the
/// app's own provider also gets while the phone is locked after a restart), or nothing.
pub(super) fn probe_answer(output: &str) -> Option<DeviceId> {
    probe_column(output, PROBE_COLUMN)?.parse().ok()
}

/// The signature in a probe's answer, unchecked. `None` from a phone app before it signed.
pub(super) fn probe_signature(output: &str) -> Option<&str> {
    probe_column(output, SIGNATURE_COLUMN)
}

fn probe_column<'a>(output: &'a str, column: &str) -> Option<&'a str> {
    let (_, value) = output.split_once(&format!("{column}="))?;
    let end = value.find(|c: char| !c.is_ascii_alphanumeric()).unwrap_or(value.len());
    Some(&value[..end])
}

/// The Android user ids in `pm list users` (`UserInfo{10:Work:1030} running`).
pub(super) fn parse_users(output: &str) -> Vec<u32> {
    let mut users = Vec::new();
    for rest in output.split("UserInfo{").skip(1) {
        let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
        if let Ok(user) = digits.parse()
            && rest[digits.len()..].starts_with(':')
            && !users.contains(&user)
        {
            users.push(user);
        }
    }
    users
}

/// Whether what `am` printed says it went through.
pub(super) fn wake_went_through(output: &str) -> bool {
    !output.contains("Error") && !output.contains("Exception")
}

/// Wakes a phone no more often than [`WAKE_EVERY`], and rarely after a failure.
#[derive(Default)]
pub(super) struct WakeGate {
    next: Option<Instant>,
    /// Wakes in a row that went through but nothing answered after. `am
    /// broadcast` reports success even with no such app on the phone, or one
    /// that ignores the wake (USB only off), so those slow down too.
    unanswered: u32,
}

impl WakeGate {
    pub(super) fn due(&self, now: Instant) -> bool {
        self.next.is_none_or(|next| now >= next)
    }

    pub(super) fn note(&mut self, now: Instant, went_through: bool) {
        if went_through {
            self.unanswered += 1;
        }
        let quick = went_through && self.unanswered < WAKES_BEFORE_SLOWING;
        self.next = Some(now + if quick { WAKE_EVERY } else { WAKE_AFTER_ERROR });
    }

    /// The phone answered: the next time nobody does, wake it at once.
    pub(super) fn answered(&mut self) {
        *self = WakeGate::default();
    }
}

pub(super) async fn wake_phone(adb_addr: SocketAddr, serial: &str, wake: Wake) -> bool {
    match nectarlink_adb::shell_output(adb_addr, serial, &wake.command(), 1024).await {
        Ok(output) => {
            let ok = wake_went_through(&output);
            tracing::debug!(serial = %shown_serial(serial), ?wake, ok, output = output.trim(), "woke a USB phone's app");
            ok
        }
        Err(e) => {
            tracing::debug!(serial = %shown_serial(serial), ?wake, error = %e, "couldn't wake a USB phone's app");
            false
        }
    }
}

/// Starts the PC-side ADB watcher that tracks USB-connected Android devices,
/// sets up `adb forward tcp:0 tcp:53319` (and the other profile ports), and
/// maintains a USB tunnel to each NectarLink profile that answers.
pub(crate) fn start_adb_watcher(shared: &Arc<Shared>, adb_addr: SocketAddr) {
    let weak = Arc::downgrade(shared);
    let cancel = shared.cancel.clone();
    let poke = Arc::clone(&shared.usb_poke);
    let mut poked = poke.subscribe();
    tokio::spawn(async move {
        let mut active: HashMap<String, CancellationToken> = HashMap::new();
        let mut started_adb: Option<Instant> = None;
        // Half the first wait, so the first look without a server waits ADB_RETRY_DELAY.
        let mut retry = ADB_RETRY_DELAY / 2;
        let mut said_no_server = false;
        loop {
            if cancel.is_cancelled() {
                break;
            }
            let Some(node) = weak.upgrade() else { break };
            // The loop comes round when adb can't be reached: start its server, now and then
            // at most once a minute, for an adb installed later or a server that went away.
            // A thread, not spawn_blocking, so a slow adb never holds up the runtime's shutdown.
            if started_adb.is_none_or(|at| at.elapsed() >= ADB_START_EVERY) {
                started_adb = Some(Instant::now());
                let poke_thread = Arc::clone(&poke);
                crate::threads::spawn("adb-start", move || {
                    if nectarlink_adb::start_server(adb_addr) && nectarlink_adb::server_answers(adb_addr) {
                        poke_thread.send_modify(|pokes| *pokes = pokes.wrapping_add(1));
                    }
                });
            }
            let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
            if !said_no_server {
                tracing::debug!("watching adb for USB phones");
            }
            // adb sends its list as soon as a watch starts: one that never
            // came means no adb server answered.
            let mut watched = false;
            let track_cancel = cancel.child_token();
            let track_cancel_task = track_cancel.clone();
            tokio::spawn(async move {
                let _ = nectarlink_adb::track_devices(adb_addr, track_cancel_task, move |devices| {
                    let _ = tx.send(devices);
                })
                .await;
            });
            loop {
                tokio::select! {
                    _ = cancel.cancelled() => break,
                    _ = poked.changed() => {
                        if let Ok(devices) = nectarlink_adb::list_devices(adb_addr).await {
                            reconcile_adb_devices(&node, adb_addr, &devices, &mut active);
                        }
                    }
                    maybe_devices = rx.recv() => {
                        match maybe_devices {
                            Some(devices) => {
                                if said_no_server {
                                    tracing::debug!("an adb server answers; watching it for USB phones");
                                    said_no_server = false;
                                }
                                watched = true;
                                reconcile_adb_devices(&node, adb_addr, &devices, &mut active);
                            }
                            None => break,
                        }
                    }
                }
            }
            track_cancel.cancel();
            clear_wireless_adb(&node);
            drop(node);
            // Without a server, Windows takes about 2 s to refuse each look:
            // looking every 2 s after that filled the log with this pair (#1283).
            if watched {
                tracing::debug!("lost the adb watch; starting it again");
            } else if !said_no_server {
                tracing::debug!("no adb server answers; looking again now and then");
                said_no_server = true;
            }
            retry = next_adb_retry(retry, watched);
            if !wait_retry_or_poke(&cancel, &mut poked, retry).await {
                break;
            }
        }
        for (_, token) in active.drain() {
            token.cancel();
        }
    });
}

/// How long a phone port's worker waits before trying again, after waiting
/// `previous`. The usual port is kept up; the others usually have nobody
/// listening (one profile), so they're tried less and less often until
/// something answers. While adb itself won't forward (its server is gone,
/// or the phone went offline in it), the usual port backs off too, until a
/// poke says adb is back.
pub(super) fn next_port_delay(
    previous: Duration,
    answered: bool,
    default_port: bool,
    forward_failed: bool,
) -> Duration {
    if forward_failed {
        let most = if default_port { ADB_RETRY_MAX_DELAY } else { SPARE_PORT_MAX_DELAY };
        (previous * 2).clamp(ADB_RETRY_DELAY, most)
    } else if answered || default_port {
        ADB_RETRY_DELAY
    } else {
        (previous * 2).min(SPARE_PORT_MAX_DELAY)
    }
}

/// How long to wait before watching adb again, after waiting `previous`:
/// soon after a watch that worked and ended, and longer each time while no
/// adb server answers at all.
pub(super) fn next_adb_retry(previous: Duration, watched: bool) -> Duration {
    if watched { ADB_RETRY_DELAY } else { (previous * 2).clamp(ADB_RETRY_DELAY, ADB_RETRY_MAX_DELAY) }
}

fn clear_wireless_adb(shared: &Shared) {
    let removed: Vec<String> = shared
        .wireless_adb_serials
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .drain()
        .map(|(s, _)| s)
        .collect();
    for serial in removed {
        crate::elevated_usb::stop_for_serial(shared, &serial);
    }
}

fn reconcile_adb_devices(
    shared: &Arc<Shared>,
    adb_addr: SocketAddr,
    devices: &[nectarlink_adb::AdbDevice],
    active: &mut HashMap<String, CancellationToken>,
) {
    let online_wireless: std::collections::HashSet<&str> = devices
        .iter()
        .filter(|d| {
            d.is_online()
                && nectarlink_adb::is_serial_allowed(&d.serial)
                && nectarlink_adb::is_network_serial(&d.serial)
        })
        .map(|d| d.serial.as_str())
        .collect();
    let gone_wireless: Vec<String> = {
        let mut wireless = shared.wireless_adb_serials.lock().unwrap_or_else(|e| e.into_inner());
        let mut gone = Vec::new();
        wireless.retain(|serial, _| {
            let keep = online_wireless.contains(serial.as_str());
            if !keep {
                gone.push(serial.clone());
            }
            keep
        });
        for serial in &online_wireless {
            if wireless.insert((*serial).to_owned(), adb_addr).is_none() {
                tracing::info!(serial = %shown_serial(serial), "a wireless adb phone showed up in adb");
            }
        }
        gone
    };
    for serial in gone_wireless {
        tracing::info!(serial = %shown_serial(&serial), "a wireless adb phone is gone from adb");
        crate::elevated_usb::stop_for_serial(shared, &serial);
    }

    for serial in gone_usb_serials(active.keys(), devices) {
        tracing::info!(serial = %shown_serial(&serial), "a USB phone is gone from adb");
        if let Some(token) = active.remove(&serial) {
            token.cancel();
        }
        // The cable is out (or adb lost the phone): a helper started over it went with it.
        crate::elevated_usb::stop_for_serial(shared, &serial);
    }

    for dev in devices {
        if !dev.is_online() || !nectarlink_adb::is_serial_allowed(&dev.serial) {
            if !active.contains_key(&dev.serial) {
                tracing::debug!(serial = %shown_serial(&dev.serial), online = dev.is_online(), "adb lists a device that isn't used");
            }
            continue;
        }
        // Wireless adb isn't a cable: the connection would go through adb's TCP over
        // Wi-Fi, which stutters where a direct one over the same Wi-Fi doesn't.
        if nectarlink_adb::is_network_serial(&dev.serial) {
            continue;
        }
        if active.contains_key(&dev.serial) {
            continue;
        }
        tracing::info!(serial = %shown_serial(&dev.serial), "a USB phone showed up in adb");
        let token = shared.cancel.child_token();
        active.insert(dev.serial.clone(), token.clone());
        let node = shared.clone();
        let serial = dev.serial.clone();
        tokio::spawn(async move {
            run_serial_worker(node, adb_addr, serial, token).await;
        });
    }
}

/// The USB phones being worked on that adb no longer lists as online and allowed.
pub(super) fn gone_usb_serials<'a>(
    active: impl Iterator<Item = &'a String>,
    devices: &[nectarlink_adb::AdbDevice],
) -> Vec<String> {
    active
        .filter(|serial| {
            !devices.iter().any(|d| {
                d.serial == **serial && d.is_online() && nectarlink_adb::is_serial_allowed(&d.serial)
            })
        })
        .cloned()
        .collect()
}
