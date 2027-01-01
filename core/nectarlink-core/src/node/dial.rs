// SPDX-License-Identifier: MPL-2.0

use super::*;

/// Awaits `dial_fut`, interrupting it (returning `None`) if `usb_ready()` becomes true
/// on a wake notification. If a non-USB wake arrives while `dial_fut` is still pending
/// and `dial_fut` eventually returns `Err`, re-notifies `wake` so the caller does not
/// sleep through its backoff with a dropped wake.
pub(super) async fn await_dial_with_wake<T, E>(
    dial_fut: impl std::future::Future<Output = std::result::Result<T, E>>,
    wake: &Notify,
    mut usb_ready: impl FnMut() -> bool,
) -> Option<std::result::Result<T, E>> {
    tokio::pin!(dial_fut);
    let mut woke_during_dial = false;
    loop {
        tokio::select! {
            res = &mut dial_fut => {
                if res.is_err() && woke_during_dial {
                    wake.notify_one();
                }
                return Some(res);
            }
            _ = wake.notified() => {
                if usb_ready() {
                    return None;
                }
                woke_during_dial = true;
            }
        }
    }
}

/// Dials `peer`, interrupting an in-flight non-USB dial if a USB tunnel comes up while waiting,
/// or once it can't get through any more (`give_up_dial`).
async fn dial_with_usb_interrupt(
    node: &Arc<Shared>,
    peer: DeviceId,
    signals: &DialSignals,
    lan_timeouts: &mut u32,
    backoff: Duration,
) -> bool {
    let result = if node.usb_peer_addr(&peer).is_some() {
        node.dial(peer, lan_timeouts).await
    } else {
        let Some(result) = await_dial_with_wake(node.dial(peer, lan_timeouts), &signals.wake, || {
            signals.give_up_dial.swap(false, std::sync::atomic::Ordering::Relaxed)
                || (node.usb_peer_addr(&peer).is_some() && node.session(&peer).is_none())
        })
        .await
        else {
            return true;
        };
        result
    };
    if let Err(error) = result {
        dial_failed(node, peer, &error, backoff, lan_timeouts, std::time::Instant::now());
        return false;
    }
    true
}

/// Minimum gap between wake-triggered backoff resets for one peer, so repeated
/// wakes (network watcher, Wake-on-LAN, USB, sightings) cannot keep hammering a
/// peer that is offline or refusing connections.
pub(super) const WAKE_BACKOFF_RESET_COOLDOWN: Duration = Duration::from_secs(120);

/// Returns the backoff for the next retry after a failed dial: doubles up to
/// [`BACKOFF_MAX`] on timeout, or resets to [`BACKOFF_MIN`] when woken early
/// — at most once per [`WAKE_BACKOFF_RESET_COOLDOWN`] per device.
pub(super) fn next_dial_backoff(
    backoff: Duration,
    woken: bool,
    now: std::time::Instant,
    last_wake_reset: &mut Option<std::time::Instant>,
) -> Duration {
    if woken && wake_resets(now, last_wake_reset) { BACKOFF_MIN } else { (backoff * 2).min(BACKOFF_MAX) }
}

/// How long to wait before the next dial, given the backoff (before jitter).
/// What it grew to with the phone's screen off ([`screen_off_backoff`]) is
/// for a screen that's still off.
pub(super) fn redial_wait(backoff: Duration, screen_on: bool) -> Duration {
    if screen_on { backoff.min(BACKOFF_MAX) } else { backoff }
}

/// Whether a wake at `now` may cut a wait short: at most once per
/// [`WAKE_BACKOFF_RESET_COOLDOWN`] per device. Records it when it may.
pub(super) fn wake_resets(now: std::time::Instant, last_wake_reset: &mut Option<std::time::Instant>) -> bool {
    let can_reset =
        last_wake_reset.is_none_or(|prev| now.saturating_duration_since(prev) >= WAKE_BACKOFF_RESET_COOLDOWN);
    if can_reset {
        *last_wake_reset = Some(now);
    }
    can_reset
}

/// [`next_dial_backoff`], unless what woke the sleep after a failed dial was
/// Reconnect turned back on (`reconnect_on`): that starts the backoff over
/// without using up the cooldown, which is for wakes nobody asked for.
pub(super) fn backoff_after_failed_dial(
    backoff: Duration,
    woken: bool,
    reconnect_on: bool,
    now: std::time::Instant,
    last_wake_reset: &mut Option<std::time::Instant>,
) -> Duration {
    if woken && reconnect_on { BACKOFF_MIN } else { next_dial_backoff(backoff, woken, now, last_wake_reset) }
}

/// `next`, the backoff after a failed dial that waited `previous`, or a longer one with the
/// screen off, once it's as long as it gets with the screen on: it goes on doubling up to
/// [`BACKOFF_MAX_SCREEN_OFF`].
pub(super) fn screen_off_backoff(previous: Duration, next: Duration, screen_on: bool) -> Duration {
    if screen_on || next < BACKOFF_MAX || previous < BACKOFF_MAX {
        return next;
    }
    (previous * 2).min(BACKOFF_MAX_SCREEN_OFF)
}

/// How a wait before redialing ended ([`wait_before_redial`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum RedialWait {
    /// The wait ran out, or a wake cut it short (once per cooldown).
    Over,
    /// Reconnect was turned back on: dial at once, the backoff back at
    /// [`BACKOFF_MIN`].
    ReconnectOn,
    /// The supervisor was cancelled.
    Cancelled,
}

/// Waits until `deadline` before redialing after a session ended. A wake (a
/// network change, a LAN sighting) ends it sooner, but only once per
/// [`WAKE_BACKOFF_RESET_COOLDOWN`]: they come often enough to undo the
/// backoff otherwise. Reconnect turned back on ends it whatever the cooldown.
pub(super) async fn wait_before_redial(
    deadline: tokio::time::Instant,
    signals: &DialSignals,
    last_wake_reset: &mut Option<std::time::Instant>,
    cancel: &CancellationToken,
) -> RedialWait {
    loop {
        tokio::select! {
            _ = tokio::time::sleep_until(deadline) => return RedialWait::Over,
            _ = signals.wake.notified() => {
                if signals.take_reconnect_on() {
                    return RedialWait::ReconnectOn;
                }
                if wake_resets(std::time::Instant::now(), last_wake_reset) {
                    return RedialWait::Over;
                }
            }
            _ = cancel.cancelled() => return RedialWait::Cancelled,
        }
    }
}

/// A session has to last this long for its end to count as the other device
/// going away rather than the link flapping. Ending sooner backs off before
/// the next dial, so a session that keeps dying a minute or two in (a phone's
/// Wi-Fi dozing, a relay path that keeps dropping) doesn't redial, greet and
/// send its whole state again every time, all night.
pub(super) const STABLE_SESSION: Duration = Duration::from_secs(10 * 60);
/// A session ending sooner than this most likely ran over a path that
/// doesn't hold (mobile data handing over, a non-LAN path the peer refused).
pub(super) const SHORT_SESSION: Duration = Duration::from_secs(15);

/// After a session that lasted `lived` ended: `None` to dial again at once
/// with the backoff back at [`BACKOFF_MIN`], or the wait before dialing
/// (before jitter) and the backoff after it. The longer waits with the screen
/// off were for a device that was away: they don't count once it was here.
pub(super) fn after_session(lived: Duration, backoff: Duration) -> Option<(Duration, Duration)> {
    if lived >= STABLE_SESSION {
        return None;
    }
    Some((backoff.min(BACKOFF_MAX), (backoff * 2).min(BACKOFF_MAX)))
}

/// What the reconnect loop does once a session ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SessionEnded {
    /// Dial again at once, the backoff back at [`BACKOFF_MIN`]: the session
    /// lasted, or another one has already replaced it.
    Redial,
    /// Wait `wait` (before jitter), then dial with `next` as the backoff.
    /// `purge_non_lan`: first forget the peer's non-LAN addresses, as the
    /// session died too soon for a path that holds.
    Wait { wait: Duration, next: Duration, purge_non_lan: bool },
}

/// After a session that lasted `lived` ended, with `replaced` when the peer
/// is already connected again through another one.
pub(super) fn session_ended(lived: Duration, backoff: Duration, replaced: bool) -> SessionEnded {
    match after_session(lived, backoff) {
        Some((wait, next)) if !replaced => {
            SessionEnded::Wait { wait, next, purge_non_lan: lived < SHORT_SESSION }
        }
        _ => SessionEnded::Redial,
    }
}

/// What the reconnect loop knows of a peer it has no session with, read
/// once at the top of a pass.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct DialView {
    /// Reconnecting to the peer is on ([`Shared::reconnects`]), and it hasn't removed this
    /// device.
    pub(super) reconnects: bool,
    /// No network or cable a dial could reach ([`Shared::nothing_to_dial`]).
    pub(super) nothing_to_dial: bool,
    /// This phone is plugged into the peer, which dials through the cable
    /// ([`Shared::usb_tunnel_inbound`]).
    pub(super) usb_inbound: bool,
    /// This plug-in already had its [`USB_DIAL_GRACE`].
    pub(super) waited_for_usb: bool,
    /// A USB tunnel this device can dial through is ready.
    pub(super) usb_outbound: bool,
    /// This device's ID is the higher of the two.
    pub(super) higher_id: bool,
    /// The backoff is at [`BACKOFF_MIN`]: no dial failed since it was reset.
    pub(super) backoff_at_min: bool,
    /// Woken for a change on this device since its last session or dial: its
    /// network came back or changed, or Reconnect was turned on. The other
    /// device has no reason to be dialing just now.
    pub(super) own_change: bool,
    /// The peer is one that sleeps ([`crate::node::peer_sleeps`]): not connected, its app
    /// most likely isn't running.
    pub(super) peer_sleeps: bool,
}

/// The next thing the reconnect loop does for a peer it has no session with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum DialStep {
    /// Don't dial: wait for a wake.
    Idle,
    /// Give the PC [`USB_DIAL_GRACE`] to dial through the cable first.
    AwaitUsbDial,
    /// Wait [`DEFER_DIAL`], then dial, so two devices coming up together
    /// don't both dial.
    DeferThenDial,
    /// Dial now.
    Dial,
}

pub(super) fn dial_step(view: DialView) -> DialStep {
    // Reconnecting is off for this device, or there's no network it could
    // be on: don't dial until that changes (which wakes this loop).
    if !view.reconnects || view.nothing_to_dial {
        return DialStep::Idle;
    }
    // It connects by itself when it's opened, and until then nothing answers. One try
    // when this device just came (back) onto a network, in case it's open now: it may
    // have dialed before this one could hear it.
    if view.peer_sleeps && !view.own_change && !view.usb_outbound {
        return DialStep::Idle;
    }
    // Plugged in: the PC dials through the cable. Dial only if it hasn't by then.
    if view.usb_inbound && !view.waited_for_usb {
        return DialStep::AwaitUsbDial;
    }
    // When both devices come up together they'd dial each other at once and
    // one connection would be dropped. The higher ID briefly defers so the
    // lower one usually wins; it still dials in case the other can't reach it.
    // Skip the deferral if an outbound USB tunnel is already ready, or when
    // what woke this was a change here: the other device lost this one and is
    // waiting out its backoff, so deferring only adds the wait.
    if view.higher_id && view.backoff_at_min && !view.usb_outbound && !view.own_change {
        return DialStep::DeferThenDial;
    }
    DialStep::Dial
}

/// Whether `existing`, a live session with a peer, stays when another
/// session with it comes up, one `dialer` opened (over the cable when
/// `is_usb`): `false` lets the new one replace it. [`Shared::register_session`]
/// settles a pair by this, and [`Shared::dial`] asks it before its hello, so
/// the two can't come apart. If both devices dialed at once, the connection
/// the lower ID opened wins on both sides.
pub(super) fn keeps_existing_session(is_usb: bool, existing: &Session, dialer: DeviceId) -> bool {
    let tie_break = existing.dialer != dialer && existing.dialer < dialer;
    match (is_usb, existing.path()) {
        (true, ConnectionPath::Usb) => tie_break,
        // Already on the cable through the phone's USB tethering (#726):
        // one through adb's tunnel would only replace it with another way
        // over the same cable, and drop the session for nothing.
        (true, ConnectionPath::UsbNetwork) => true,
        // The cable beats any other way.
        (true, _) => false,
        // Two dials over the phone's USB tethering at once are both
        // "not adb" here, and each side may have registered the other's
        // first: only the dialer tie-break makes both keep the same one.
        // QUIC still picks the tethering path for whichever stays.
        // The same when `existing` reads as on the cable and the new one
        // doesn't: that is a tunnel coming up or going away as this side
        // looks. The other side may have it up already and go by the
        // tie-break, so keeping `existing` whatever the IDs could turn away
        // the cable dial that side had just greeted with.
        (false, _) => tie_break,
    }
}

/// Whether a session that comes up while another one with the same device, over `existing`,
/// still works only moves the link: the cable was plugged in. Any other one that takes over
/// says that the device lost the old one, or that its app started again.
pub(super) fn moves_to_the_cable(is_usb: bool, existing: ConnectionPath) -> bool {
    is_usb && !matches!(existing, ConnectionPath::Usb | ConnectionPath::UsbNetwork)
}

/// What wakes a peer's reconnect loop, and why ([`Supervisor`]).
pub(super) struct DialSignals {
    pub(super) wake: Arc<Notify>,
    pub(super) own_change: Arc<std::sync::atomic::AtomicBool>,
    pub(super) reconnect_on: Arc<std::sync::atomic::AtomicBool>,
    pub(super) give_up_dial: Arc<std::sync::atomic::AtomicBool>,
    /// The Reconnect came with a pairing: the other device dials just now too,
    /// so it's no change on this device alone ([`DialView::own_change`]).
    pub(super) by_pairing: Arc<std::sync::atomic::AtomicBool>,
}

impl DialSignals {
    /// Takes a Reconnect turned on that the loop hasn't acted on yet
    /// (`reconnect_on`). That is a change on this device whenever it lands,
    /// so it marks `own_change` again: the loop forgets changes made while
    /// connected once the session has ended, and a Reconnect turned on just
    /// then would lose its mark with them and wait `DEFER_DIAL` to dial. One
    /// that came with a pairing is a change on both, and marks nothing.
    fn take_reconnect_on(&self) -> bool {
        use std::sync::atomic::Ordering::Relaxed;
        let on = self.reconnect_on.swap(false, Relaxed);
        if on {
            self.own_change.store(!self.by_pairing.swap(false, Relaxed), Relaxed);
        }
        on
    }
}

/// The backoff a pass of the reconnect loop starts with. A Reconnect turned
/// on that no pass has answered yet starts it over at [`BACKOFF_MIN`]: one
/// that lands during the USB grace ([`DialStep::AwaitUsbDial`]), or just as
/// a backoff sleep runs out, is only seen here, and dropping it would leave
/// the next dial on the old, doubled backoff.
pub(super) fn backoff_at_pass_start(signals: &DialSignals, backoff: Duration) -> Duration {
    if signals.take_reconnect_on() { BACKOFF_MIN } else { backoff }
}

/// Keeps one paired device connected: waits while a session is alive,
/// otherwise dials with exponential backoff. Woken early by LAN discovery.
pub(super) async fn maintain(
    shared: Weak<Shared>,
    peer: DeviceId,
    signals: DialSignals,
    cancel: CancellationToken,
) {
    use std::sync::atomic::Ordering::Relaxed;
    let DialSignals { wake, own_change, reconnect_on, give_up_dial, .. } = &signals;
    let mut backoff = BACKOFF_MIN;
    let mut lan_timeouts = 0;
    let mut last_wake_reset: Option<std::time::Instant> = None;
    // Set once this phone has given its PC the chance to dial through the cable.
    let mut waited_for_usb = false;
    loop {
        let Some(node) = shared.upgrade() else { return };
        if cancel.is_cancelled() {
            return;
        }
        // A Reconnect turned on before this pass is answered by it, with the
        // backoff started over: the pass waits on the session that came up,
        // dials (which clears it again, for one turned on since), gives the
        // PC its USB grace first, or idles with the backoff reset anyway.
        // Taken before looking for a session, so one turned on after the
        // session is found still ends the wait once it closes.
        backoff = backoff_at_pass_start(&signals, backoff);
        if let Some(session) = node.session(&peer) {
            lan_timeouts = 0;
            waited_for_usb = false;
            lock(&node.mdns_retried).remove(&peer);
            drop(node);
            tokio::select! {
                _ = session.cancel.cancelled() => {}
                _ = cancel.cancelled() => return,
            }
            #[cfg(feature = "test-support")]
            if let Some(n) = shared.upgrade() {
                n.holds.pass("supervisor.session_ended").await;
            }
            // A change here while connected says nothing about why it ended.
            own_change.store(false, Relaxed);
            let lived = session.started.elapsed();
            let replaced = shared.upgrade().is_some_and(|n| n.session(&peer).is_some());
            let SessionEnded::Wait { wait, next, purge_non_lan } = session_ended(lived, backoff, replaced)
            else {
                backoff = BACKOFF_MIN;
                last_wake_reset = None;
                continue;
            };
            // A short-lived session (< 15s) just dropped (e.g. mobile data transition or
            // remote peer rejected non-LAN path): purge non-LAN addresses.
            // Not one that ended because an app that sleeps was closed again.
            if purge_non_lan
                && !session.closed_because(SLEEPING)
                && let Some(n) = shared.upgrade()
            {
                n.purge_non_lan_addrs(&peer);
            }
            let sleeps_here = shared.upgrade().is_some_and(|n| n.sleeps_here());
            let wait = if sleeps_here { open_redial_wait(wait, Duration::ZERO) } else { wait };
            // Sleep with exponential backoff so we never flap in a loop.
            let jitter = wait.mul_f64(rand::random::<f64>() * 0.2);
            let deadline = tokio::time::Instant::now() + wait + jitter;
            backoff = match wait_before_redial(deadline, &signals, &mut last_wake_reset, &cancel).await {
                RedialWait::Over => next,
                RedialWait::ReconnectOn => BACKOFF_MIN,
                RedialWait::Cancelled => return,
            };
            continue;
        }
        let usb_inbound = node.usb_tunnel_inbound(&peer);
        // Unplugged before the PC dialled: the next plug-in gets its grace again.
        if !usb_inbound {
            waited_for_usb = false;
        }
        let view = DialView {
            reconnects: node.reconnects(&peer) && !node.removed_by_peer(&peer),
            nothing_to_dial: node.nothing_to_dial(&peer) || node.sleep.is_suspended(),
            usb_inbound,
            waited_for_usb,
            usb_outbound: node.usb_peer_addr(&peer).is_some(),
            // Nobody dials a device that sleeps, so it never waits for the other one to.
            higher_id: node.id > peer && !node.sleeps_here(),
            backoff_at_min: backoff == BACKOFF_MIN,
            own_change: own_change.load(Relaxed),
            peer_sleeps: node.sleeps(&peer),
        };
        let step = dial_step(view);
        if matches!(step, DialStep::Dial | DialStep::DeferThenDial) {
            own_change.store(false, Relaxed);
            reconnect_on.store(false, Relaxed);
            give_up_dial.store(false, Relaxed);
        }
        let dialing = std::time::Instant::now();
        let ok = match step {
            DialStep::Idle => {
                lan_timeouts = 0;
                drop(node);
                tokio::select! {
                    _ = wake.notified() => {}
                    _ = cancel.cancelled() => return,
                }
                backoff = BACKOFF_MIN;
                last_wake_reset = None;
                waited_for_usb = false;
                continue;
            }
            DialStep::AwaitUsbDial => {
                waited_for_usb = true;
                drop(node);
                let deadline = tokio::time::Instant::now() + USB_DIAL_GRACE;
                loop {
                    tokio::select! {
                        _ = tokio::time::sleep_until(deadline) => break,
                        _ = wake.notified() => {}
                        _ = cancel.cancelled() => return,
                    }
                    if shared.upgrade().is_some_and(|n| n.session(&peer).is_some()) {
                        break;
                    }
                }
                continue;
            }
            DialStep::DeferThenDial => {
                #[cfg(feature = "test-support")]
                node.holds.pass("dial.deferred").await;
                drop(node);
                tokio::select! {
                    _ = tokio::time::sleep(DEFER_DIAL) => {}
                    _ = cancel.cancelled() => return,
                }
                let Some(again) = shared.upgrade() else { return };
                // Back to the top if it connected meanwhile, or if reconnecting was
                // turned off while this waited (dialing then would connect for a moment
                // and show this device online on the other side). Also if reconnecting was
                // turned on meanwhile, as by pairing again: this wait was for an earlier
                // time, and its dial would now cross the other device's.
                if again.session(&peer).is_some() || !again.reconnects(&peer) || reconnect_on.load(Relaxed) {
                    continue;
                }
                dial_with_usb_interrupt(&again, peer, &signals, &mut lan_timeouts, backoff).await
            }
            DialStep::Dial => {
                let ok = dial_with_usb_interrupt(&node, peer, &signals, &mut lan_timeouts, backoff).await;
                drop(node);
                ok
            }
        };
        if ok {
            continue;
        }
        let Some(node) = shared.upgrade() else { return };
        let screen_on = node.screen_interactive();
        let wait = redial_wait(backoff, screen_on);
        let pause = if node.sleeps_here() { open_redial_wait(wait, dialing.elapsed()) } else { wait };
        drop(node);
        // Up to 20% jitter so many devices don't retry in lockstep.
        let jitter = pause.mul_f64(rand::random::<f64>() * 0.2);
        let woken = tokio::select! {
            _ = tokio::time::sleep(pause + jitter) => false,
            // Also when the screen comes on. A wake since the look at it is kept until here.
            _ = wake.notified() => true,
            _ = cancel.cancelled() => return,
        };
        // A Reconnect turned on while the dial was under way: its wake came
        // back after the dial failed (`await_dial_with_wake`).
        let reconnect = woken && signals.take_reconnect_on();
        let now = std::time::Instant::now();
        let next = backoff_after_failed_dial(wait, woken, reconnect, now, &mut last_wake_reset);
        backoff = screen_off_backoff(wait, next, screen_on);
    }
}

pub(super) fn should_restart_mdns(
    timeouts: u32,
    seen_ago: Option<Duration>,
    restart_ago: Option<Duration>,
    pairing: bool,
) -> bool {
    !pairing
        && timeouts >= 3
        && seen_ago.is_none_or(|age| age >= Duration::from_secs(60))
        && restart_ago.is_none_or(|age| age >= Duration::from_secs(120))
}

/// Logs a failed dial at `now` and, when LAN dials keep timing out, restarts
/// mDNS once for this offline stretch. It doesn't wake the supervisor: a peer
/// the new mDNS finds wakes it (`DiscoveryEvent::Discovered`), and a wake for
/// one that isn't there would undo the backoff.
pub(super) fn dial_failed(
    node: &Arc<Shared>,
    peer: DeviceId,
    error: &Error,
    backoff: Duration,
    timeouts: &mut u32,
    now: std::time::Instant,
) {
    let record = node.store.get_peer(&peer).ok().flatten();
    let saved = record.as_ref().map_or(&[][..], |r| r.last_addrs.as_slice());
    let mdns = lock(&node.lan_seen).get(&peer).map(|(_, addrs)| addrs.clone()).unwrap_or_default();
    // Dials resolve through mDNS's cache, which stamps `lan_seen` each time:
    // only a real announcement says the peer is out there now.
    let seen_ago = lock(&node.lan_heard).get(&peer).map(|at| now.saturating_duration_since(*at));
    let mdns_seen_ago_secs = seen_ago.map(|age| age.as_secs());
    let addresses_match =
        !mdns.is_empty() && saved.len() == mdns.len() && saved.iter().all(|a| mdns.contains(a));
    let local = node.local_nets.recent();
    let interfaces = local.nets.chunk_by(|a, b| a.index == b.index).count();
    tracing::debug!(peer = %peer.short(), error = %error, retry_in = ?backoff,
        saved_addrs = saved.len(), ?mdns_seen_ago_secs, mdns_addrs = mdns.len(), addresses_match,
        interfaces, "dial failed");

    if record.is_none() || !should_restart_mdns(*timeouts, seen_ago, None, false) {
        return;
    }
    let mut last = lock(&node.mdns_switch);
    let Some(cadence) = lock(&node.lan_discovery).as_ref().map(|(_, c)| *c) else { return };
    let pairing = node.open_to_nearby_pairing() || node.pairing.ceremony_active();
    let latest = lock(&node.lan_heard).get(&peer).map(|at| now.saturating_duration_since(*at));
    if !should_restart_mdns(*timeouts, latest, last.map(|at| now.saturating_duration_since(at)), pairing)
        // The phone's screen is off: no searching the network (#800).
        || !node.screen_interactive()
        || lock(&node.mdns_retried).contains(&peer)
        || node.usb_only()
        || node.usb_peer_addr(&peer).is_some()
        || node.session(&peer).is_some()
        || !node.reconnects(&peer)
        || node.cancel.is_cancelled()
    {
        return;
    }
    // Charge failed attempts too. A bad interface must not cause a restart loop.
    *last = Some(now);
    *timeouts = 0;
    lock(&node.mdns_retried).insert(peer);
    if install_mdns_locked(node, cadence, false).is_err() {
        tracing::debug!(peer = %peer.short(), "could not restart mDNS after dial timeouts");
        return;
    }
    tracing::info!(peer = %peer.short(), saved_addrs = saved.len(), ?mdns_seen_ago_secs,
        mdns_addrs = mdns.len(), addresses_match, interfaces, "restarted mDNS after LAN dial timeouts");
}

/// Whether the other device closed `conn` because this one isn't paired with it any more.
/// The connection proved who the other device is, so nobody else can say this.
pub(crate) fn closed_as_unpaired(conn: &Connection) -> bool {
    matches!(
        conn.close_reason(),
        Some(iroh::endpoint::ConnectionError::ApplicationClosed(close))
            if close.error_code == VarInt::from_u32(ErrorCode::Unpaired.close_code())
    )
}

/// Whether the other device closed a connection because USB only is on there.
pub(super) fn closed_as_usb_only(reason: &iroh::endpoint::ConnectionError) -> bool {
    matches!(
        reason,
        iroh::endpoint::ConnectionError::ApplicationClosed(close)
            if close.error_code == VarInt::from_u32(CLOSE_NORMAL) && close.reason.as_ref() == USB_ONLY
    )
}

/// Whether the other device closed `conn` because reconnecting to this one is
/// off on it.
pub(super) fn closed_as_reconnect_off(conn: &Connection) -> bool {
    closed_for(conn, RECONNECT_OFF)
}

/// Whether the other device closed `conn` because it only reaches this one over Bluetooth.
pub(super) fn closed_as_bluetooth_only(conn: &Connection) -> bool {
    closed_for(conn, BLUETOOTH_ONLY)
}

fn closed_for(conn: &Connection, reason: &[u8]) -> bool {
    matches!(
        conn.close_reason(),
        Some(iroh::endpoint::ConnectionError::ApplicationClosed(close))
            if close.error_code == VarInt::from_u32(CLOSE_NORMAL) && close.reason.as_ref() == reason
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_cable_plugged_in_moves_a_link_that_works() {
        assert!(moves_to_the_cable(true, ConnectionPath::Lan));
        assert!(!moves_to_the_cable(false, ConnectionPath::Lan), "its app started again");
        assert!(!moves_to_the_cable(false, ConnectionPath::Usb), "the cable came out");
        assert!(!moves_to_the_cable(true, ConnectionPath::Usb));
        assert!(!moves_to_the_cable(true, ConnectionPath::UsbNetwork));
    }
}
