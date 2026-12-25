// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The PC's Bluetooth beacon (`nectarlink_core::beacon`): a manufacturer-data
//! frame (`COMPANY_ID = 0xFFFF`) that a paired phone set to "Wake when PC is
//! nearby", or judging whether it's near (#862), recognises. It's broadcast
//! only while a paired phone needs it, and what it carries changes every 15
//! minutes, so it doesn't identify the PC to anyone else. Phones are told
//! what the adapter can do, so they can tell "can't hear the PC" from "away".

use std::{
    sync::{Arc, Condvar, Mutex},
    thread::JoinHandle,
    time::{Duration, Instant},
};

use nectarlink_core::{PcBeacon, beacon::FRAME_LEN};
use windows::{
    Devices::{
        Bluetooth::{
            Advertisement::{
                BluetoothLEAdvertisementPublisher, BluetoothLEAdvertisementPublisherStatus,
                BluetoothLEAdvertisementPublisherStatusChangedEventArgs, BluetoothLEManufacturerData,
            },
            BluetoothAdapter,
        },
        Radios::RadioState,
    },
    Foundation::TypedEventHandler,
    Storage::Streams::DataWriter,
};

/// Bluetooth SIG test/internal company identifier used for NectarLink beacon frames.
pub const COMPANY_ID: u16 = 0xFFFF;
/// How often the frame is checked while starting or recovering from an error,
/// and the least time between two tries at the same frame.
const CHECK_EVERY: Duration = Duration::from_secs(5);
/// How often the beacon checks in while cleanly broadcasting (the rotating tag
/// changes every 15 minutes, and `StatusChanged` wakes immediately on abort).
const BROADCASTING_CHECK: Duration = Duration::from_secs(30);
/// How often the beacon checks in while no paired phone needs it (woken
/// immediately on device connect, proximity update, or resume).
const IDLE_CHECK: Duration = Duration::from_secs(60);

struct Control {
    stopped: bool,
    wake_gen: u64,
}

type Stop = Arc<(Mutex<Control>, Condvar)>;

static WORKER: Mutex<Option<(Stop, JoinHandle<()>)>> = Mutex::new(None);

/// Keeps the beacon as `node` says ([`nectarlink_core::Node::beacon_frame`]):
/// on with the current frame while a paired phone needs it, off otherwise.
/// Tells the node what the adapter can do.
pub fn start(node: nectarlink_core::Node) {
    let reporter = node.clone();
    start_with(move || node.beacon_frame(), move |state| crate::core_host::report_beacon(&reporter, state));
}

fn start_with(
    frame: impl Fn() -> Option<[u8; FRAME_LEN]> + Send + 'static,
    report: impl Fn(PcBeacon) + Send + 'static,
) {
    let mut worker = WORKER.lock().unwrap_or_else(|e| e.into_inner());
    if worker.is_some() {
        return;
    }
    let stop: Stop = Arc::new((Mutex::new(Control { stopped: false, wake_gen: 0 }), Condvar::new()));
    let flag = stop.clone();
    let spawned = std::thread::Builder::new().name("ble-beacon".into()).spawn(move || {
        let mut beacon = Beacon::<Publisher>::with_wake(flag.clone());
        let mut reported = None;
        loop {
            let wake_seen = flag.0.lock().unwrap_or_else(|e| e.into_inner()).wake_gen;
            let (state, wait) = beacon.check(frame(), adapter(), Instant::now());
            if reported != Some(state) {
                reported = Some(state);
                report(state);
            }
            let (ctrl, wake) = &*flag;
            let guard = ctrl.lock().unwrap_or_else(|e| e.into_inner());
            let (guard, _) = wake
                .wait_timeout_while(guard, wait, |c| !c.stopped && c.wake_gen == wake_seen)
                .unwrap_or_else(|e| e.into_inner());
            if guard.stopped {
                break;
            }
        }
        beacon.show(None);
    });
    match spawned {
        Ok(handle) => *worker = Some((stop, handle)),
        Err(e) => tracing::warn!(error = %e, "can't run the Bluetooth beacon"),
    }
}

/// Wakes the beacon worker to re-check immediately (e.g. after a phone
/// connects, proximity changes, or the PC resumes from sleep).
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

/// What Windows says about the Bluetooth adapter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Adapter {
    Missing,
    /// Bluetooth is turned off (or the radio is disabled).
    Off,
    /// It can't broadcast at all (no peripheral role).
    CantAdvertise,
    On,
}

fn adapter() -> Adapter {
    let Ok(adapter) = BluetoothAdapter::GetDefaultAsync().and_then(|op| op.join()) else {
        return Adapter::Missing;
    };
    if !adapter.IsPeripheralRoleSupported().unwrap_or(false) {
        return Adapter::CantAdvertise;
    }
    match adapter.GetRadioAsync().and_then(|op| op.join()).and_then(|radio| radio.State()) {
        Ok(RadioState::On) => Adapter::On,
        Ok(_) => Adapter::Off,
        Err(_) => Adapter::Missing,
    }
}

/// How a publisher is doing, as the beacon checks it at every tick.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Status {
    /// Started, not yet on the air (or Windows hasn't said).
    Starting,
    /// On the air.
    Started,
    /// Windows stopped it on its own: after sleep and resume, or Bluetooth
    /// turned off and on. Such a publisher never starts again, so it's
    /// replaced. Carries why, for the log.
    Ended(String),
}

/// What the beacon needs from a running broadcast.
trait Advert {
    fn status(&self) -> Status;
    fn stop(&self);
}

type Publish<A> = Box<dyn FnMut(&[u8; FRAME_LEN]) -> Result<A, String>>;

struct Beacon<A: Advert = Publisher> {
    publisher: Option<A>,
    frame: Option<[u8; FRAME_LEN]>,
    last_error: Option<String>,
    /// When a broadcast was last tried.
    tried: Option<Instant>,
    publish: Publish<A>,
}

impl Default for Beacon<Publisher> {
    fn default() -> Self {
        Self::with(Box::new(|frame: &[u8; FRAME_LEN]| {
            Publisher::start(frame, None).map_err(|e| e.to_string())
        }))
    }
}

impl Beacon<Publisher> {
    fn with_wake(wake: Stop) -> Self {
        Self::with(Box::new(move |frame: &[u8; FRAME_LEN]| {
            Publisher::start(frame, Some(wake.clone())).map_err(|e| e.to_string())
        }))
    }
}

impl<A: Advert> Beacon<A> {
    fn with(publish: Publish<A>) -> Self {
        Self { publisher: None, frame: None, last_error: None, tried: None, publish }
    }

    /// Broadcasts `wanted` if the adapter can. Returns what phones are told,
    /// and how long the next check can wait.
    fn check(
        &mut self,
        wanted: Option<[u8; FRAME_LEN]>,
        adapter: Adapter,
        now: Instant,
    ) -> (PcBeacon, Duration) {
        if wanted.is_some() && adapter != Adapter::On {
            // Windows would stop it at once. Published when the adapter is back.
            if let Some(publisher) = self.publisher.take()
                && !matches!(publisher.status(), Status::Ended(_))
            {
                publisher.stop();
            }
            self.frame = None;
            self.last_error = None;
            return (self.health(adapter), CHECK_EVERY);
        }
        // Windows ending a broadcast wakes the worker at once. One that ends as
        // soon as it starts would be started over and over without this.
        let since = self.tried.map(|tried| now.saturating_duration_since(tried));
        if wanted.is_some()
            && wanted == self.frame
            && let Some(left) = since.and_then(|since| CHECK_EVERY.checked_sub(since))
            && !left.is_zero()
        {
            if let Some(Status::Ended(why)) = self.publisher.as_ref().map(Advert::status) {
                self.publisher = None;
                self.note_error(why);
            }
            if self.publisher.is_none() {
                return (self.health(adapter), left);
            }
        }
        self.show(wanted);
        let state = self.health(adapter);
        let wait = match (wanted, state) {
            (None, _) => IDLE_CHECK,
            (_, PcBeacon::Broadcasting) => BROADCASTING_CHECK,
            _ => CHECK_EVERY,
        };
        (state, wait)
    }

    /// Broadcasts `frame`, or nothing.
    fn show(&mut self, frame: Option<[u8; FRAME_LEN]>) {
        // A publisher Windows stopped stays stopped, so without this the
        // beacon would be silent until the next window's frame.
        let ended = match self.publisher.as_ref().map(Advert::status) {
            Some(Status::Ended(why)) => {
                self.note_error(why);
                true
            }
            Some(Status::Started) => {
                self.last_error = None;
                false
            }
            _ => false,
        };
        if ended {
            self.publisher = None;
        } else if frame == self.frame && (frame.is_none() || self.publisher.is_some()) {
            return;
        }
        if let Some(publisher) = self.publisher.take() {
            publisher.stop();
        }
        self.frame = frame;
        let Some(frame) = frame else {
            tracing::info!("not broadcasting the Bluetooth beacon: no paired phone needs it");
            return;
        };
        self.tried = Some(Instant::now());
        match (self.publish)(&frame) {
            Ok(publisher) => self.publisher = Some(publisher),
            Err(error) => self.note_error(error),
        }
    }

    /// What phones are told about this PC's beacon (`pc.beacon_state`). A
    /// failed or ended broadcast counts as "can't advertise" until one is on
    /// the air again.
    fn health(&self, adapter: Adapter) -> PcBeacon {
        match adapter {
            Adapter::Missing => PcBeacon::NoAdapter,
            Adapter::Off => PcBeacon::BtOff,
            Adapter::CantAdvertise => PcBeacon::CantAdvertise,
            Adapter::On => match self.publisher.as_ref().map(Advert::status) {
                Some(Status::Started) => PcBeacon::Broadcasting,
                _ if self.last_error.is_some() => PcBeacon::CantAdvertise,
                _ => PcBeacon::Ready,
            },
        }
    }

    /// Tried again at every check (Bluetooth may come back on), so each
    /// reason is said once until the beacon is on the air again.
    fn note_error(&mut self, error: String) {
        if self.last_error.as_ref() != Some(&error) {
            // Phones find this PC by it ("Wake when PC is nearby").
            tracing::warn!(%error, "this PC can't broadcast its Bluetooth beacon");
            self.last_error = Some(error);
        }
    }
}

/// A WinRT publisher and the reason Windows gave if it stopped it.
struct Publisher {
    inner: BluetoothLEAdvertisementPublisher,
    aborted: Arc<Mutex<Option<String>>>,
}

impl Publisher {
    fn start(frame: &[u8; FRAME_LEN], wake: Option<Stop>) -> windows::core::Result<Self> {
        let writer = DataWriter::new()?;
        writer.WriteBytes(frame)?;
        let buffer = writer.DetachBuffer()?;

        let mfg_data = BluetoothLEManufacturerData::Create(COMPANY_ID, &buffer)?;
        let inner = BluetoothLEAdvertisementPublisher::new()?;
        inner.Advertisement()?.ManufacturerData()?.Append(&mfg_data)?;
        // Windows can accept Start and stop a moment later (an adapter that
        // can't advertise, Bluetooth turned off, sleep): keep why, and the
        // next check starts a new one.
        let aborted = Arc::new(Mutex::new(None));
        let slot = aborted.clone();
        inner.StatusChanged(&TypedEventHandler::<
            BluetoothLEAdvertisementPublisher,
            BluetoothLEAdvertisementPublisherStatusChangedEventArgs,
        >::new(move |_, args| {
            if let Some(args) = args.as_ref() {
                let status = args.Status()?;
                if status == BluetoothLEAdvertisementPublisherStatus::Aborted {
                    *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(format!("{:?}", args.Error()?));
                }
                if matches!(
                    status,
                    BluetoothLEAdvertisementPublisherStatus::Started
                        | BluetoothLEAdvertisementPublisherStatus::Aborted
                        | BluetoothLEAdvertisementPublisherStatus::Stopped
                ) && let Some(stop) = wake.as_ref()
                {
                    let (ctrl, cv) = &**stop;
                    let mut guard = ctrl.lock().unwrap_or_else(|e| e.into_inner());
                    guard.wake_gen = guard.wake_gen.wrapping_add(1);
                    cv.notify_all();
                }
            }
            Ok(())
        }))?;
        inner.Start()?;
        tracing::debug!("broadcasting the Bluetooth beacon");
        Ok(Self { inner, aborted })
    }
}

impl Advert for Publisher {
    fn status(&self) -> Status {
        let why = || self.aborted.lock().unwrap_or_else(|e| e.into_inner()).clone();
        match self.inner.Status() {
            Ok(BluetoothLEAdvertisementPublisherStatus::Started) => Status::Started,
            Ok(BluetoothLEAdvertisementPublisherStatus::Aborted) => {
                Status::Ended(why().unwrap_or_else(|| "aborted".into()))
            }
            // Nothing here stops it but `stop`, which drops it first.
            Ok(BluetoothLEAdvertisementPublisherStatus::Stopped) => {
                Status::Ended(why().unwrap_or_else(|| "stopped".into()))
            }
            Ok(_) => Status::Starting,
            Err(e) => Status::Ended(e.to_string()),
        }
    }

    fn stop(&self) {
        let _ = self.inner.Stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn nothing_is_broadcast_without_a_frame() {
        let mut beacon = Beacon::<Publisher>::default();
        beacon.show(None);
        assert!(beacon.publisher.is_none());
        assert_eq!(beacon.frame, None);
    }

    #[test]
    fn start_asks_for_the_frame_and_stop_ends_it() {
        let asked = Arc::new(AtomicUsize::new(0));
        let counter = asked.clone();
        start_with(
            move || {
                counter.fetch_add(1, Ordering::SeqCst);
                None
            },
            |_| {},
        );
        // A second start while running is ignored.
        start_with(|| panic!("only one beacon runs"), |_| panic!("only one beacon runs"));
        for _ in 0..200 {
            if asked.load(Ordering::SeqCst) > 0 {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        stop();
        stop();
        assert_eq!(asked.load(Ordering::SeqCst), 1);
    }

    /// A publisher whose status the test sets.
    struct Fake {
        status: Arc<Mutex<Status>>,
        stopped: Arc<AtomicUsize>,
    }

    impl Advert for Fake {
        fn status(&self) -> Status {
            self.status.lock().unwrap().clone()
        }
        fn stop(&self) {
            self.stopped.fetch_add(1, Ordering::SeqCst);
        }
    }

    struct Radio {
        status: Arc<Mutex<Status>>,
        published: Arc<AtomicUsize>,
        stopped: Arc<AtomicUsize>,
    }

    fn fake() -> (Beacon<Fake>, Radio) {
        let radio = Radio {
            status: Arc::new(Mutex::new(Status::Starting)),
            published: Arc::new(AtomicUsize::new(0)),
            stopped: Arc::new(AtomicUsize::new(0)),
        };
        let (status, published, stopped) =
            (radio.status.clone(), radio.published.clone(), radio.stopped.clone());
        let beacon = Beacon::with(Box::new(move |_: &[u8; FRAME_LEN]| {
            published.fetch_add(1, Ordering::SeqCst);
            // Each new publisher starts out starting.
            *status.lock().unwrap() = Status::Starting;
            Ok(Fake { status: status.clone(), stopped: stopped.clone() })
        }));
        (beacon, radio)
    }

    #[test]
    fn a_publisher_windows_stopped_is_replaced_at_the_next_check() {
        let (mut beacon, radio) = fake();
        let frame = nectarlink_core::beacon::frame(&[3; 32], 1);
        beacon.show(Some(frame));
        *radio.status.lock().unwrap() = Status::Started;
        beacon.show(Some(frame));
        assert_eq!(radio.published.load(Ordering::SeqCst), 1, "a running beacon is left alone");

        // Sleep and resume, or Bluetooth off and on: Windows aborts it.
        *radio.status.lock().unwrap() = Status::Ended("RadioNotAvailable".into());
        beacon.show(Some(frame));
        assert_eq!(radio.published.load(Ordering::SeqCst), 2, "the same frame is published again");
        assert_eq!(radio.stopped.load(Ordering::SeqCst), 0, "a dead publisher isn't stopped twice");
        assert_eq!(beacon.last_error.as_deref(), Some("RadioNotAvailable"));

        // While Bluetooth stays off every check tries again, saying why once.
        *radio.status.lock().unwrap() = Status::Ended("RadioNotAvailable".into());
        beacon.show(Some(frame));
        assert_eq!(radio.published.load(Ordering::SeqCst), 3);
        // Back on the air: the next failure is reported again.
        *radio.status.lock().unwrap() = Status::Started;
        beacon.show(Some(frame));
        assert_eq!(radio.published.load(Ordering::SeqCst), 3);
        assert_eq!(beacon.last_error, None);
    }

    #[test]
    fn a_broadcast_windows_ends_at_once_is_tried_again_only_after_the_wait() {
        let (mut beacon, radio) = fake();
        let frame = Some(nectarlink_core::beacon::frame(&[3; 32], 1));
        for _ in 0..20 {
            let (_, wait) = beacon.check(frame, Adapter::On, Instant::now());
            assert!(wait <= CHECK_EVERY);
            // Ends as soon as it starts, which wakes the worker at once.
            *radio.status.lock().unwrap() = Status::Ended("RadioNotAvailable".into());
        }
        assert_eq!(radio.published.load(Ordering::SeqCst), 1);
        let (state, _) = beacon.check(frame, Adapter::On, Instant::now());
        assert_eq!(state, PcBeacon::CantAdvertise);

        let later = Instant::now() + CHECK_EVERY;
        beacon.check(frame, Adapter::On, later);
        assert_eq!(radio.published.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn nothing_is_broadcast_until_bluetooth_is_on() {
        let (mut beacon, radio) = fake();
        let frame = Some(nectarlink_core::beacon::frame(&[3; 32], 1));
        let now = Instant::now();
        assert_eq!(beacon.check(frame, Adapter::Off, now), (PcBeacon::BtOff, CHECK_EVERY));
        assert_eq!(radio.published.load(Ordering::SeqCst), 0);
        beacon.check(frame, Adapter::On, now);
        assert_eq!(radio.published.load(Ordering::SeqCst), 1);

        // Off and on again: broadcast as soon as it's back.
        *radio.status.lock().unwrap() = Status::Ended("RadioNotAvailable".into());
        beacon.check(frame, Adapter::Off, now);
        assert_eq!(radio.stopped.load(Ordering::SeqCst), 0, "a dead publisher isn't stopped");
        beacon.check(frame, Adapter::On, now);
        assert_eq!(radio.published.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn phones_are_told_what_this_pcs_bluetooth_can_do() {
        let (mut beacon, radio) = fake();
        assert_eq!(beacon.health(Adapter::Missing), PcBeacon::NoAdapter);
        assert_eq!(beacon.health(Adapter::Off), PcBeacon::BtOff);
        assert_eq!(beacon.health(Adapter::CantAdvertise), PcBeacon::CantAdvertise);
        // Nobody asked for it yet.
        assert_eq!(beacon.health(Adapter::On), PcBeacon::Ready);

        let frame = nectarlink_core::beacon::frame(&[3; 32], 1);
        beacon.show(Some(frame));
        *radio.status.lock().unwrap() = Status::Started;
        assert_eq!(beacon.health(Adapter::On), PcBeacon::Broadcasting);
        // Windows stopped it: "can't advertise" until one is on the air again.
        *radio.status.lock().unwrap() = Status::Ended("RadioNotAvailable".into());
        beacon.show(Some(frame));
        assert_eq!(beacon.health(Adapter::On), PcBeacon::CantAdvertise);
        assert_eq!(beacon.health(Adapter::Off), PcBeacon::BtOff);
        *radio.status.lock().unwrap() = Status::Started;
        beacon.show(Some(frame));
        assert_eq!(beacon.health(Adapter::On), PcBeacon::Broadcasting);
    }

    #[test]
    fn a_stopped_publisher_with_no_frame_wanted_is_just_dropped() {
        let (mut beacon, radio) = fake();
        let frame = nectarlink_core::beacon::frame(&[3; 32], 1);
        beacon.show(Some(frame));
        *radio.status.lock().unwrap() = Status::Ended("aborted".into());
        beacon.show(None);
        assert!(beacon.publisher.is_none());
        assert_eq!(radio.published.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn a_new_frame_stops_the_old_publisher() {
        let (mut beacon, radio) = fake();
        beacon.show(Some(nectarlink_core::beacon::frame(&[3; 32], 1)));
        beacon.show(Some(nectarlink_core::beacon::frame(&[3; 32], 2)));
        assert_eq!(radio.published.load(Ordering::SeqCst), 2);
        assert_eq!(radio.stopped.load(Ordering::SeqCst), 1);
        beacon.show(None);
        assert_eq!(radio.stopped.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn a_failed_publish_is_tried_again() {
        let tries = Arc::new(AtomicUsize::new(0));
        let counter = tries.clone();
        let mut beacon: Beacon<Fake> = Beacon::with(Box::new(move |_: &[u8; FRAME_LEN]| {
            counter.fetch_add(1, Ordering::SeqCst);
            Err("no adapter".into())
        }));
        let frame = nectarlink_core::beacon::frame(&[3; 32], 1);
        beacon.show(Some(frame));
        beacon.show(Some(frame));
        assert_eq!(tries.load(Ordering::SeqCst), 2);
        assert_eq!(beacon.last_error.as_deref(), Some("no adapter"));
    }

    #[test]
    #[ignore = "sends a real Bluetooth beacon"]
    fn a_frame_never_panics_with_or_without_a_radio() {
        let mut beacon = Beacon::<Publisher>::default();
        let frame = nectarlink_core::beacon::frame(&[3; 32], 1);
        beacon.show(Some(frame));
        assert_eq!(beacon.frame, Some(frame));
        beacon.show(None);
        assert!(beacon.publisher.is_none());
    }
}
