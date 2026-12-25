// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The PC's Bluetooth beacon on macOS (#862), through CoreBluetooth
//! (`cpp/mac_beacon.mm`). macOS doesn't let an app put manufacturer data in
//! an advert, so the beacon is a rotating service UUID
//! ([`nectarlink_core::Node::beacon_uuid`]) that phones offering
//! `beacon.uuid` recognise. It's broadcast only while a paired phone needs it.

#![allow(unsafe_code)]

use std::{
    sync::{Arc, Condvar, Mutex},
    thread::JoinHandle,
    time::{Duration, Instant},
};

use nectarlink_core::{PcBeacon, beacon::UUID_LEN};

/// How often the beacon is checked while starting or recovering from an error.
const CHECK_EVERY: Duration = Duration::from_secs(5);
const BROADCASTING_CHECK: Duration = Duration::from_secs(30);
const IDLE_CHECK: Duration = Duration::from_secs(60);

/// The longest wait before asking macOS again for a beacon it failed to
/// broadcast.
const RETRY_AT_MOST: Duration = Duration::from_secs(60);

/// When to ask macOS again for a beacon it failed to broadcast (a transient
/// error from `startAdvertising` is never retried by macOS): 5 s after the
/// failure is seen, then 10 s, 20 s, 40 s and every minute.
#[derive(Default)]
struct Retry {
    tries: u32,
    at: Option<Instant>,
}

impl Retry {
    /// Whether to ask again now, while the beacon is wanted and can't be
    /// broadcast. The first call only starts the wait.
    fn due(&mut self, now: Instant) -> bool {
        match self.at {
            None => {
                let wait = CHECK_EVERY.saturating_mul(1 << self.tries.min(4)).min(RETRY_AT_MOST);
                self.at = Some(now + wait);
                false
            }
            Some(at) if now >= at => {
                self.tries = self.tries.saturating_add(1);
                self.at = None;
                true
            }
            Some(_) => false,
        }
    }
}

struct Control {
    stopped: bool,
    wake_gen: u64,
}

type Stop = Arc<(Mutex<Control>, Condvar)>;

static WORKER: Mutex<Option<(Stop, JoinHandle<()>)>> = Mutex::new(None);

unsafe extern "C" {
    fn mac_beacon_set(uuid: *const u8);
    fn mac_beacon_state() -> i32;
}

/// What the shim says, as `mac_beacon_state` numbers it.
fn state(raw: i32) -> Option<PcBeacon> {
    Some(match raw {
        1 => PcBeacon::Ready,
        2 => PcBeacon::Broadcasting,
        3 => PcBeacon::NoAdapter,
        4 => PcBeacon::BtOff,
        5 => PcBeacon::CantAdvertise,
        // Not known until a phone first needs the beacon.
        _ => return None,
    })
}

fn set(uuid: Option<[u8; UUID_LEN]>) {
    // SAFETY: a 16-byte buffer that outlives the call (the shim copies it),
    // or null.
    unsafe { mac_beacon_set(uuid.as_ref().map_or(std::ptr::null(), |u| u.as_ptr())) }
}

/// Keeps the beacon as `node` says, and tells it what Bluetooth can do.
pub fn start(node: nectarlink_core::Node) {
    let mut worker = WORKER.lock().unwrap_or_else(|e| e.into_inner());
    if worker.is_some() {
        return;
    }
    let stop: Stop = Arc::new((Mutex::new(Control { stopped: false, wake_gen: 0 }), Condvar::new()));
    let flag = stop.clone();
    let spawned = std::thread::Builder::new().name("ble-beacon".into()).spawn(move || {
        let mut shown = None;
        let mut reported = None;
        let mut retry = Retry::default();
        loop {
            let wake_seen = flag.0.lock().unwrap_or_else(|e| e.into_inner()).wake_gen;
            let uuid = node.beacon_uuid();
            if uuid != shown {
                set(uuid);
                shown = uuid;
                retry = Retry::default();
            } else if uuid.is_some() && reported == Some(PcBeacon::CantAdvertise) {
                if retry.due(Instant::now()) {
                    set(uuid);
                }
            } else {
                retry = Retry::default();
                // macOS can stop an advert without a word (over sleep): the
                // shim starts it again if it isn't on, and does nothing if it is.
                if uuid.is_some() && reported == Some(PcBeacon::Broadcasting) {
                    set(uuid);
                }
            }
            // SAFETY: reads an atomic in the shim.
            if let Some(now) = state(unsafe { mac_beacon_state() })
                && reported != Some(now)
            {
                reported = Some(now);
                crate::core_host::report_beacon(&node, now);
            }
            let wait = if shown.is_none() {
                IDLE_CHECK
            } else if reported == Some(PcBeacon::Broadcasting) {
                BROADCASTING_CHECK
            } else {
                CHECK_EVERY
            };
            let (ctrl, wake) = &*flag;
            let guard = ctrl.lock().unwrap_or_else(|e| e.into_inner());
            let (guard, _) = wake
                .wait_timeout_while(guard, wait, |c| !c.stopped && c.wake_gen == wake_seen)
                .unwrap_or_else(|e| e.into_inner());
            if guard.stopped {
                break;
            }
        }
        set(None);
    });
    match spawned {
        Ok(handle) => *worker = Some((stop, handle)),
        Err(e) => tracing::warn!(error = %e, "can't run the Bluetooth beacon"),
    }
}

/// Wakes the beacon worker to re-check immediately.
pub fn wake() {
    let worker = WORKER.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((stop, _)) = worker.as_ref() {
        let (ctrl, wake) = &**stop;
        let mut guard = ctrl.lock().unwrap_or_else(|e| e.into_inner());
        guard.wake_gen = guard.wake_gen.wrapping_add(1);
        wake.notify_all();
    }
}

/// Stops the beacon, if it's running.
pub fn stop() {
    let worker = WORKER.lock().unwrap_or_else(|e| e.into_inner()).take();
    if let Some((stop, handle)) = worker {
        let (ctrl, wake) = &*stop;
        ctrl.lock().unwrap_or_else(|e| e.into_inner()).stopped = true;
        wake.notify_all();
        let _ = handle.join();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shims_states_map_to_what_phones_are_told() {
        assert_eq!(state(0), None);
        assert_eq!(state(1), Some(PcBeacon::Ready));
        assert_eq!(state(2), Some(PcBeacon::Broadcasting));
        assert_eq!(state(3), Some(PcBeacon::NoAdapter));
        assert_eq!(state(4), Some(PcBeacon::BtOff));
        assert_eq!(state(5), Some(PcBeacon::CantAdvertise));
        assert_eq!(state(42), None);
    }

    #[test]
    fn a_failed_broadcast_is_asked_for_again_less_and_less_often() {
        let start = Instant::now();
        let mut retry = Retry::default();
        let mut now = start;
        let mut waits = Vec::new();
        for _ in 0..6 {
            assert!(!retry.due(now), "the first look only starts the wait");
            let asked = now;
            loop {
                now += Duration::from_secs(1);
                if retry.due(now) {
                    break;
                }
            }
            waits.push((now - asked).as_secs());
        }
        assert_eq!(waits, vec![5, 10, 20, 40, 60, 60]);
    }
}
