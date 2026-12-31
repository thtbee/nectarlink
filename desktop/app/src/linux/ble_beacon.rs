// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Bluetooth through BlueZ over D-Bus. Broadcasts the PC's beacon
//! (`nectarlink_core::beacon`, company `0xFFFF`, as on Windows) while a paired
//! phone needs it, for "Wake when PC is nearby" or to tell whether it's near
//! (#862), with a tag that changes every 15 minutes. Says what the adapter can
//! do, so phones can tell "can't hear the PC" from "away". Never spawns
//! `bluetoothctl` or starts a scan of its own.

use std::collections::HashMap;
use std::sync::{
    Arc, Condvar, Mutex,
    atomic::{AtomicBool, Ordering},
};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use nectarlink_core::{PcBeacon, beacon::FRAME_LEN};
use zbus::{ObjectPath, OwnedObjectPath, OwnedVariant, Variant};

pub const COMPANY_ID: u16 = 0xFFFF;

/// How often the beacon is checked while starting or recovering from an error.
const BEACON_CHECK_INTERVAL: Duration = Duration::from_secs(5);
const BROADCASTING_CHECK_INTERVAL: Duration = Duration::from_secs(30);
const IDLE_CHECK_INTERVAL: Duration = Duration::from_secs(60);

const BLUEZ: &str = "org.bluez";
const ADAPTER: &str = "org.bluez.Adapter1";
const ADVERTISING_MANAGER: &str = "org.bluez.LEAdvertisingManager1";
const ADVERTISEMENT_PATH: &str = "/app/nectarlink/beacon";

static RUNNING: AtomicBool = AtomicBool::new(false);
static STOP_MU: Mutex<(bool, u64)> = Mutex::new((false, 0));
static STOP_CV: Condvar = Condvar::new();
static WORKER: Mutex<Option<JoinHandle<()>>> = Mutex::new(None);

/// Wakes the beacon worker to re-check immediately.
pub fn wake() {
    let mut guard = STOP_MU.lock().unwrap_or_else(|e| e.into_inner());
    guard.1 = guard.1.wrapping_add(1);
    STOP_CV.notify_all();
}

type ManagedObjects = HashMap<OwnedObjectPath, HashMap<String, HashMap<String, OwnedVariant>>>;

/// Keeps the beacon as `node` says ([`nectarlink_core::Node::beacon_frame`])
/// and tells it what the adapter can do.
pub fn start(node: nectarlink_core::Node) {
    let reporter = node.clone();
    start_with(move || node.beacon_frame(), move |state| crate::core_host::report_beacon(&reporter, state));
}

fn start_with(
    frame: impl Fn() -> Option<[u8; FRAME_LEN]> + Send + 'static,
    report: impl Fn(PcBeacon) + Send + 'static,
) {
    if RUNNING.swap(true, Ordering::SeqCst) {
        return;
    }
    STOP_MU.lock().unwrap_or_else(|e| e.into_inner()).0 = false;
    let handle =
        thread::Builder::new().name("ble-beacon".into()).spawn(move || run_worker(frame, report)).ok();
    if let Ok(mut guard) = WORKER.lock() {
        *guard = handle;
    }
}

pub fn stop() {
    RUNNING.store(false, Ordering::SeqCst);
    {
        let mut stopped = STOP_MU.lock().unwrap_or_else(|e| e.into_inner());
        stopped.0 = true;
        STOP_CV.notify_all();
    }
    let handle = WORKER.lock().ok().and_then(|mut guard| guard.take());
    if let Some(h) = handle {
        let _ = h.join();
    }
}

/// The beacon as BlueZ reads it: a non-connectable broadcast that carries only
/// the manufacturer data. BlueZ reads it when it's registered, so a new frame
/// is registered again.
struct Advertisement {
    payload: Arc<Mutex<[u8; FRAME_LEN]>>,
    released: Arc<AtomicBool>,
}

#[zbus::interface(name = "org.bluez.LEAdvertisement1")]
impl Advertisement {
    /// BlueZ dropped the beacon (its adapter went away); it is registered again.
    fn release(&self) {
        self.released.store(true, Ordering::SeqCst);
        wake();
    }

    #[zbus(property, name = "Type")]
    fn kind(&self) -> String {
        "broadcast".to_owned()
    }

    #[zbus(property)]
    fn manufacturer_data(&self) -> HashMap<u16, OwnedVariant> {
        let payload = *self.payload.lock().unwrap_or_else(|e| e.into_inner());
        let bytes = OwnedVariant::try_from(Variant::from(payload.to_vec())).expect("byte arrays hold no fds");
        HashMap::from([(COMPANY_ID, bytes)])
    }
}

/// Keeps the beacon registered with the first powered adapter that can
/// advertise, following adapters as they are turned off and on.
struct Beacon {
    adapter: Option<OwnedObjectPath>,
    /// The frame BlueZ has, while registered.
    registered: Option<[u8; FRAME_LEN]>,
    payload: Arc<Mutex<[u8; FRAME_LEN]>>,
    released: Arc<AtomicBool>,
    last_error: Option<String>,
}

impl Beacon {
    /// Connects with the beacon served, so BlueZ finds it from the first moment.
    fn serve(builder: zbus::connection::Builder<'_>) -> zbus::Result<(super::dbus::Connection, Self)> {
        let released = Arc::new(AtomicBool::new(false));
        let payload = Arc::new(Mutex::new([0u8; FRAME_LEN]));
        let advertisement = Advertisement { payload: payload.clone(), released: released.clone() };
        let conn = super::dbus::Connection::open(builder.serve_at(ADVERTISEMENT_PATH, advertisement))?;
        Ok((conn, Self { adapter: None, registered: None, payload, released, last_error: None }))
    }

    /// Broadcasts `frame` on the adapter that can, or nothing.
    fn sync(
        &mut self,
        conn: &super::dbus::Connection,
        objects: &ManagedObjects,
        frame: Option<[u8; FRAME_LEN]>,
    ) {
        if self.released.swap(false, Ordering::SeqCst) {
            self.adapter = None;
            self.registered = None;
        }
        let wanted = frame.and(advertising_adapter(objects));
        if self.adapter.is_some() && self.adapter == wanted && self.registered == frame {
            return;
        }
        if let Some(previous) = self.adapter.take() {
            unregister(conn, &previous);
            self.registered = None;
        }
        let (Some(adapter), Some(frame)) = (wanted, frame) else {
            return;
        };
        *self.payload.lock().unwrap_or_else(|e| e.into_inner()) = frame;
        let options: HashMap<&str, Variant<'_>> = HashMap::new();
        let path = ObjectPath::from_static_str_unchecked(ADVERTISEMENT_PATH);
        match conn.call_method(
            Some(BLUEZ),
            &adapter,
            Some(ADVERTISING_MANAGER),
            "RegisterAdvertisement",
            &(path, options),
        ) {
            Ok(_) => {
                tracing::debug!(adapter = adapter.as_str(), "broadcasting the Bluetooth beacon");
                self.adapter = Some(adapter);
                self.registered = Some(frame);
                self.last_error = None;
            }
            Err(e) => {
                // BlueZ can still take it after we stopped waiting for its answer, and would
                // then refuse every later one.
                unregister(conn, &adapter);
                // Tried again on every check, so say it once.
                let error = e.to_string();
                if self.last_error.as_ref() != Some(&error) {
                    tracing::warn!(%error, "this PC can't broadcast its Bluetooth beacon");
                    self.last_error = Some(error);
                }
            }
        }
    }

    fn stop(&mut self, conn: &super::dbus::Connection) {
        if let Some(adapter) = self.adapter.take() {
            unregister(conn, &adapter);
        }
        self.registered = None;
    }
}

fn unregister(conn: &super::dbus::Connection, adapter: &OwnedObjectPath) {
    let path = ObjectPath::from_static_str_unchecked(ADVERTISEMENT_PATH);
    // Fails when the adapter is gone, which takes the beacon with it, or never had it.
    let _ = conn.call_method(
        Some(BLUEZ),
        adapter,
        Some(ADVERTISING_MANAGER),
        "UnregisterAdvertisement",
        &(path,),
    );
}

/// Whether these interfaces are an adapter that is turned on.
fn powered(ifaces: &HashMap<String, HashMap<String, OwnedVariant>>) -> bool {
    ifaces
        .get(ADAPTER)
        .and_then(|props| props.get("Powered"))
        .and_then(|v| bool::try_from(v).ok())
        .unwrap_or(false)
}

/// The first powered adapter (by path, so the choice is stable) that can
/// advertise.
fn advertising_adapter(objects: &ManagedObjects) -> Option<OwnedObjectPath> {
    objects
        .iter()
        .filter(|(_, ifaces)| ifaces.contains_key(ADVERTISING_MANAGER) && powered(ifaces))
        .map(|(path, _)| path)
        .min_by(|a, b| a.as_str().cmp(b.as_str()))
        .cloned()
}

/// What phones are told this PC's Bluetooth can do (`pc.beacon_state`):
/// `objects` is what BlueZ has (`None` without BlueZ), and `beacon` is the
/// broadcast (`None` when it couldn't be served). A failed registration
/// counts as "can't advertise" until one works.
fn health(objects: Option<&ManagedObjects>, beacon: Option<&Beacon>) -> PcBeacon {
    let Some(objects) = objects else { return PcBeacon::NoAdapter };
    let adapters: Vec<_> = objects.values().filter(|ifaces| ifaces.contains_key(ADAPTER)).collect();
    if adapters.is_empty() {
        return PcBeacon::NoAdapter;
    }
    if !adapters.iter().any(|ifaces| powered(ifaces)) {
        return PcBeacon::BtOff;
    }
    match beacon {
        Some(beacon) if beacon.registered.is_some() => PcBeacon::Broadcasting,
        Some(beacon) if beacon.last_error.is_none() && advertising_adapter(objects).is_some() => {
            PcBeacon::Ready
        }
        _ => PcBeacon::CantAdvertise,
    }
}

fn managed_objects(conn: &super::dbus::Connection) -> Option<ManagedObjects> {
    let reply = conn
        .call_method(Some(BLUEZ), "/", Some("org.freedesktop.DBus.ObjectManager"), "GetManagedObjects", &())
        .ok()?;
    reply.body().deserialize::<ManagedObjects>().ok()
}

fn run_worker(frame: impl Fn() -> Option<[u8; FRAME_LEN]>, report: impl Fn(PcBeacon)) {
    let served = Beacon::serve(zbus::connection::Builder::system().method_timeout(super::BUS_ANSWER));
    let (conn, mut beacon) = match served {
        Ok((conn, beacon)) => (conn, Some(beacon)),
        Err(e) => {
            tracing::debug!(error = %e, "BLE beacon: can't serve it on the system D-Bus");
            match super::system_bus() {
                Ok(conn) => (conn, None),
                Err(_) => {
                    tracing::debug!("BLE beacon: system D-Bus unavailable; exiting worker");
                    report(PcBeacon::NoAdapter);
                    RUNNING.store(false, Ordering::SeqCst);
                    return;
                }
            }
        }
    };
    let mut reported = None;
    let mut served_by = None;
    while RUNNING.load(Ordering::Relaxed) {
        let wake_seen = STOP_MU.lock().unwrap_or_else(|e| e.into_inner()).1;
        let wanted = frame();
        // Asked only while it runs. It can start later than the app, or stop
        // and start again: a USB adapter plugged in, an update.
        let bluez = super::dbus_name_owner(&conn, BLUEZ);
        let objects = bluez.as_ref().and_then(|_| managed_objects(&conn));
        if bluez != served_by {
            served_by = bluez;
            if let Some(beacon) = beacon.as_mut() {
                // Another BlueZ has never heard of the beacon.
                beacon.adapter = None;
                beacon.registered = None;
            }
        }
        if let (Some(objects), Some(beacon)) = (objects.as_ref(), beacon.as_mut()) {
            beacon.sync(&conn, objects, wanted);
        }
        let state = health(objects.as_ref(), beacon.as_ref());
        if reported != Some(state) {
            reported = Some(state);
            report(state);
        }

        let wait = if wanted.is_none() || served_by.is_none() {
            IDLE_CHECK_INTERVAL
        } else if state == PcBeacon::Broadcasting {
            BROADCASTING_CHECK_INTERVAL
        } else {
            BEACON_CHECK_INTERVAL
        };
        let guard = STOP_MU.lock().unwrap_or_else(|e| e.into_inner());
        let _ = STOP_CV.wait_timeout_while(guard, wait, |state| {
            !state.0 && state.1 == wake_seen && RUNNING.load(Ordering::Relaxed)
        });
    }
    if let Some(beacon) = beacon.as_mut() {
        beacon.stop(&conn);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::test_bus::TestBus;

    fn extract_string(val: &OwnedVariant) -> Option<String> {
        <&str>::try_from(val).ok().map(str::to_owned)
    }

    fn extract_mfg_ffff(val: &OwnedVariant) -> Option<Vec<u8>> {
        let Variant::Dict(dict) = &**val else {
            return None;
        };
        for (k, v) in dict.iter() {
            let key_matches = u16::try_from(k).is_ok_and(|id| id == COMPANY_ID);
            if !key_matches {
                continue;
            }
            let inner = match v {
                Variant::Variant(inner) => inner.as_ref(),
                other => other,
            };
            if let Variant::Array(bytes_arr) = inner {
                let mut out = Vec::with_capacity(bytes_arr.len());
                for item in bytes_arr.iter() {
                    out.push(u8::try_from(item).ok()?);
                }
                return Some(out);
            }
        }
        None
    }

    fn adapter(path: &str, powered: bool, can_advertise: bool) -> ManagedObjects {
        let mut ifaces = HashMap::from([(
            "org.bluez.Adapter1".to_owned(),
            HashMap::from([("Powered".to_owned(), powered.into())]),
        )]);
        if can_advertise {
            ifaces.insert(ADVERTISING_MANAGER.to_owned(), HashMap::new());
        }
        HashMap::from([(OwnedObjectPath::try_from(path).unwrap(), ifaces)])
    }

    #[test]
    fn beacon_uses_the_first_powered_adapter_that_can_advertise() {
        let mut objects = adapter("/org/bluez/hci2", true, true);
        objects.extend(adapter("/org/bluez/hci0", false, true));
        objects.extend(adapter("/org/bluez/hci1", true, false));
        objects.extend(adapter("/org/bluez/hci3", true, true));
        assert_eq!(advertising_adapter(&objects).unwrap().as_str(), "/org/bluez/hci2");
        assert_eq!(advertising_adapter(&adapter("/org/bluez/hci0", false, true)), None);
        assert_eq!(advertising_adapter(&HashMap::new()), None);
    }

    #[test]
    fn phones_are_told_what_this_pcs_bluetooth_can_do() {
        let on = adapter("/org/bluez/hci0", true, true);
        assert_eq!(health(None, None), PcBeacon::NoAdapter);
        assert_eq!(health(Some(&HashMap::new()), None), PcBeacon::NoAdapter);
        assert_eq!(health(Some(&adapter("/org/bluez/hci0", false, true)), None), PcBeacon::BtOff);
        // Turned on, but it can't advertise or the beacon couldn't be served.
        assert_eq!(health(Some(&adapter("/org/bluez/hci0", true, false)), None), PcBeacon::CantAdvertise);
        assert_eq!(health(Some(&on), None), PcBeacon::CantAdvertise);

        let payload = Arc::new(Mutex::new([0u8; FRAME_LEN]));
        let released = Arc::new(AtomicBool::new(false));
        let mut beacon = Beacon { adapter: None, registered: None, payload, released, last_error: None };
        assert_eq!(health(Some(&on), Some(&beacon)), PcBeacon::Ready);
        assert_eq!(
            health(Some(&adapter("/org/bluez/hci0", true, false)), Some(&beacon)),
            PcBeacon::CantAdvertise
        );
        beacon.registered = Some([0; FRAME_LEN]);
        assert_eq!(health(Some(&on), Some(&beacon)), PcBeacon::Broadcasting);
        // A failed registration says so until one works.
        beacon.registered = None;
        beacon.last_error = Some("Failed".into());
        assert_eq!(health(Some(&on), Some(&beacon)), PcBeacon::CantAdvertise);
        // Bluetooth off says that rather than "can't advertise".
        assert_eq!(health(Some(&adapter("/org/bluez/hci0", false, true)), Some(&beacon)), PcBeacon::BtOff);
    }

    /// Stands in for BlueZ's advertising manager: reads each beacon back the
    /// way BlueZ does and records what it was asked.
    #[derive(Clone, Default)]
    struct FakeManager {
        calls: Arc<Mutex<Vec<String>>>,
        /// It has a beacon, and refuses another.
        taken: Arc<AtomicBool>,
        /// It takes the beacon, but whoever asked has stopped waiting for the answer.
        too_late: Arc<AtomicBool>,
    }

    impl FakeManager {
        fn take(&self) -> Vec<String> {
            std::mem::take(&mut *self.calls.lock().unwrap())
        }
    }

    #[zbus::interface(name = "org.bluez.LEAdvertisingManager1")]
    impl FakeManager {
        async fn register_advertisement(
            &self,
            #[zbus(header)] header: zbus::message::Header<'_>,
            #[zbus(connection)] conn: &zbus::Connection,
            path: OwnedObjectPath,
            _options: HashMap<String, OwnedVariant>,
        ) -> zbus::fdo::Result<()> {
            if self.taken.swap(true, Ordering::SeqCst) {
                return Err(zbus::fdo::Error::Failed("Already Exists".into()));
            }
            let reply = conn
                .call_method(
                    header.sender().map(|s| s.as_str()),
                    &path,
                    Some("org.freedesktop.DBus.Properties"),
                    "GetAll",
                    &("org.bluez.LEAdvertisement1",),
                )
                .await?;
            let props: HashMap<String, OwnedVariant> = reply.body().deserialize()?;
            let kind = props.get("Type").and_then(extract_string).unwrap_or_default();
            let data = props.get("ManufacturerData").and_then(extract_mfg_ffff);
            self.calls.lock().unwrap().push(format!("register {} {kind} {data:?}", path.as_str()));
            if self.too_late.load(Ordering::SeqCst) {
                return Err(zbus::fdo::Error::NoReply("timed out".into()));
            }
            Ok(())
        }

        fn unregister_advertisement(&self, path: OwnedObjectPath) {
            self.taken.store(false, Ordering::SeqCst);
            self.calls.lock().unwrap().push(format!("unregister {}", path.as_str()));
        }
    }

    #[test]
    fn beacon_registers_with_bluez_and_follows_its_adapter() {
        let Some(bus) = TestBus::start() else { return };
        let manager = FakeManager::default();
        let bluez = bus.open(|b| b.name(BLUEZ).serve_at("/org/bluez/hci0", manager.clone()));
        let (conn, mut beacon) = Beacon::serve(bus.connect()).unwrap();
        let frame = nectarlink_core::beacon::frame(&[0x5A; 32], 7);
        let register = format!("register {ADVERTISEMENT_PATH} broadcast {:?}", Some(frame.to_vec()));
        let unregister = format!("unregister {ADVERTISEMENT_PATH}");
        let (on, off) = (adapter("/org/bluez/hci0", true, true), adapter("/org/bluez/hci0", false, true));
        let frame = Some(frame);

        // No paired phone needs it: nothing is registered.
        beacon.sync(&conn, &on, None);
        assert!(manager.take().is_empty());

        beacon.sync(&conn, &on, frame);
        beacon.sync(&conn, &on, frame);
        assert_eq!(manager.take(), std::slice::from_ref(&register));

        // The next window's frame is registered in its place.
        let next = nectarlink_core::beacon::frame(&[0x5A; 32], 8);
        beacon.sync(&conn, &on, Some(next));
        assert_eq!(
            manager.take(),
            [
                unregister.clone(),
                format!("register {ADVERTISEMENT_PATH} broadcast {:?}", Some(next.to_vec()))
            ]
        );
        beacon.sync(&conn, &on, frame);
        assert_eq!(manager.take(), [unregister.clone(), register.clone()]);

        // BlueZ dropped it, so it goes back.
        manager.taken.store(false, Ordering::SeqCst);
        bluez
            .call_method(
                conn.inner().unique_name().map(|n| n.as_str()),
                ADVERTISEMENT_PATH,
                Some("org.bluez.LEAdvertisement1"),
                "Release",
                &(),
            )
            .unwrap();
        beacon.sync(&conn, &on, frame);
        assert_eq!(manager.take(), std::slice::from_ref(&register));

        // Bluetooth turned off, then on again.
        beacon.sync(&conn, &off, frame);
        beacon.sync(&conn, &off, frame);
        assert_eq!(manager.take(), std::slice::from_ref(&unregister));
        beacon.sync(&conn, &on, frame);
        assert_eq!(manager.take(), std::slice::from_ref(&register));

        // The last phone that needed it went: it stops.
        beacon.sync(&conn, &on, None);
        assert_eq!(manager.take(), std::slice::from_ref(&unregister));
        beacon.sync(&conn, &on, frame);
        assert_eq!(manager.take(), [register]);

        beacon.stop(&conn);
        assert_eq!(manager.take(), [unregister]);
    }

    #[test]
    fn a_beacon_bluez_took_after_the_wait_is_taken_back_and_works_the_next_time() {
        let Some(bus) = TestBus::start() else { return };
        let manager = FakeManager::default();
        let _bluez = bus.open(|b| b.name(BLUEZ).serve_at("/org/bluez/hci0", manager.clone()));
        let (conn, mut beacon) = Beacon::serve(bus.connect()).unwrap();
        let on = adapter("/org/bluez/hci0", true, true);
        let frame = nectarlink_core::beacon::frame(&[0x5A; 32], 7);
        let register = format!("register {ADVERTISEMENT_PATH} broadcast {:?}", Some(frame.to_vec()));

        manager.too_late.store(true, Ordering::SeqCst);
        beacon.sync(&conn, &on, Some(frame));
        assert_eq!(manager.take(), [register.clone(), format!("unregister {ADVERTISEMENT_PATH}")]);
        assert_eq!(health(Some(&on), Some(&beacon)), PcBeacon::CantAdvertise);

        manager.too_late.store(false, Ordering::SeqCst);
        beacon.sync(&conn, &on, Some(frame));
        assert_eq!(manager.take(), [register]);
        assert_eq!(health(Some(&on), Some(&beacon)), PcBeacon::Broadcasting);
    }

    #[test]
    fn start_and_stop_never_panic_when_ble_radio_is_absent_or_present() {
        start_with(|| None, |_| {});
        stop();
    }

    #[test]
    fn start_and_stop_are_idempotent_without_bluez() {
        start_with(|| None, |_| {});
        start_with(|| None, |_| {});
        stop();
        stop();
    }
}
