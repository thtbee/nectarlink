// SPDX-License-Identifier: GPL-3.0-or-later
//! The PC's Bluetooth beacon on macOS (#862), through CoreBluetooth
//! (`cpp/mac_beacon.mm`). macOS doesn't let an app put manufacturer data in
//! an advert, so the beacon is a rotating service UUID
//! ([`nectarlink_core::Node::beacon_uuid`]) that phones offering
//! `beacon.uuid` recognise. It's broadcast only while a paired phone needs it.

#![allow(unsafe_code)]

use std::{
    sync::{Arc, Condvar, Mutex},
    thread::JoinHandle,
    time::Duration,
};

use nectarlink_core::{PcBeacon, beacon::UUID_LEN};

/// How often the beacon is checked: whether a phone needs it, and the
/// window's new UUID (every 15 minutes).
const CHECK_EVERY: Duration = Duration::from_secs(5);

type Stop = Arc<(Mutex<bool>, Condvar)>;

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
    let stop: Stop = Arc::new((Mutex::new(false), Condvar::new()));
    let flag = stop.clone();
    let spawned = std::thread::Builder::new().name("ble-beacon".into()).spawn(move || {
        let mut shown = None;
        let mut reported = None;
        loop {
            let uuid = node.beacon_uuid();
            if uuid != shown {
                set(uuid);
                shown = uuid;
            }
            // SAFETY: reads an atomic in the shim.
            if let Some(now) = state(unsafe { mac_beacon_state() })
                && reported != Some(now)
            {
                reported = Some(now);
                crate::core_host::report_beacon(&node, now);
            }
            let (stopped, wake) = &*flag;
            let guard = stopped.lock().unwrap_or_else(|e| e.into_inner());
            let (guard, _) =
                wake.wait_timeout_while(guard, CHECK_EVERY, |s| !*s).unwrap_or_else(|e| e.into_inner());
            if *guard {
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

/// Stops the beacon, if it's running.
pub fn stop() {
    let worker = WORKER.lock().unwrap_or_else(|e| e.into_inner()).take();
    if let Some((stop, handle)) = worker {
        let (stopped, wake) = &*stop;
        *stopped.lock().unwrap_or_else(|e| e.into_inner()) = true;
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
}
