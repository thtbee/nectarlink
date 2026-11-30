// SPDX-License-Identifier: GPL-3.0-or-later
//! The PC's Bluetooth beacon (`nectarlink_core::beacon`): a manufacturer-data
//! frame (`COMPANY_ID = 0xFFFF`) that a paired phone set to "Wake when PC is
//! nearby" recognises. It's broadcast only while a paired phone needs it, and
//! what it carries changes every 15 minutes, so it doesn't identify the PC to
//! anyone else.

use std::{
    sync::{Arc, Condvar, Mutex},
    thread::JoinHandle,
    time::Duration,
};

use nectarlink_core::beacon::FRAME_LEN;
use windows::{
    Devices::Bluetooth::Advertisement::{
        BluetoothLEAdvertisementPublisher, BluetoothLEAdvertisementPublisherStatus,
        BluetoothLEAdvertisementPublisherStatusChangedEventArgs, BluetoothLEManufacturerData,
    },
    Foundation::TypedEventHandler,
    Storage::Streams::DataWriter,
};

/// Bluetooth SIG test/internal company identifier used for NectarLink beacon frames.
pub const COMPANY_ID: u16 = 0xFFFF;
/// How often the frame is checked: whether one is needed (a phone setting
/// up "Wake when PC is nearby" asks just before Android looks for it), and
/// the window's new tag (every 15 minutes).
const CHECK_EVERY: Duration = Duration::from_secs(5);

type Stop = Arc<(Mutex<bool>, Condvar)>;

static WORKER: Mutex<Option<(Stop, JoinHandle<()>)>> = Mutex::new(None);

/// Keeps the beacon as `node` says ([`nectarlink_core::Node::beacon_frame`]):
/// on with the current frame while a paired phone needs it, off otherwise.
pub fn start(node: nectarlink_core::Node) {
    start_with(move || node.beacon_frame());
}

fn start_with(frame: impl Fn() -> Option<[u8; FRAME_LEN]> + Send + 'static) {
    let mut worker = WORKER.lock().unwrap_or_else(|e| e.into_inner());
    if worker.is_some() {
        return;
    }
    let stop: Stop = Arc::new((Mutex::new(false), Condvar::new()));
    let flag = stop.clone();
    let spawned = std::thread::Builder::new().name("ble-beacon".into()).spawn(move || {
        let mut beacon = Beacon::default();
        loop {
            beacon.show(frame());
            let (stopped, wake) = &*flag;
            let guard = stopped.lock().unwrap_or_else(|e| e.into_inner());
            let (guard, _) =
                wake.wait_timeout_while(guard, CHECK_EVERY, |s| !*s).unwrap_or_else(|e| e.into_inner());
            if *guard {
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

#[derive(Default)]
struct Beacon {
    publisher: Option<BluetoothLEAdvertisementPublisher>,
    frame: Option<[u8; FRAME_LEN]>,
    last_error: Option<String>,
}

impl Beacon {
    /// Broadcasts `frame`, or nothing.
    fn show(&mut self, frame: Option<[u8; FRAME_LEN]>) {
        if frame == self.frame && (frame.is_none() || self.publisher.is_some()) {
            return;
        }
        if let Some(publisher) = self.publisher.take() {
            let _ = publisher.Stop();
        }
        self.frame = frame;
        let Some(frame) = frame else {
            tracing::info!("not broadcasting the Bluetooth beacon: no paired phone needs it");
            return;
        };
        match publish(&frame) {
            Ok(publisher) => {
                self.publisher = Some(publisher);
                self.last_error = None;
            }
            Err(e) => {
                // Tried again at every check (Bluetooth may come back on), so say it once.
                let error = e.to_string();
                if self.last_error.as_ref() != Some(&error) {
                    // Phones find this PC by it ("Wake when PC is nearby").
                    tracing::warn!(%error, "this PC can't broadcast its Bluetooth beacon");
                    self.last_error = Some(error);
                }
            }
        }
    }
}

fn publish(frame: &[u8; FRAME_LEN]) -> windows::core::Result<BluetoothLEAdvertisementPublisher> {
    let writer = DataWriter::new()?;
    writer.WriteBytes(frame)?;
    let buffer = writer.DetachBuffer()?;

    let mfg_data = BluetoothLEManufacturerData::Create(COMPANY_ID, &buffer)?;
    let publisher = BluetoothLEAdvertisementPublisher::new()?;
    publisher.Advertisement()?.ManufacturerData()?.Append(&mfg_data)?;
    // Windows can accept Start and stop a moment later (an adapter that can't
    // advertise, Bluetooth turned off), so log why it stops.
    publisher.StatusChanged(&TypedEventHandler::<
        BluetoothLEAdvertisementPublisher,
        BluetoothLEAdvertisementPublisherStatusChangedEventArgs,
    >::new(|_, args| {
        if let Some(args) = args.as_ref()
            && args.Status()? == BluetoothLEAdvertisementPublisherStatus::Aborted
        {
            tracing::warn!(error = ?args.Error()?, "the Bluetooth beacon stopped");
        }
        Ok(())
    }))?;
    publisher.Start()?;
    tracing::debug!("broadcasting the Bluetooth beacon");
    Ok(publisher)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn nothing_is_broadcast_without_a_frame() {
        let mut beacon = Beacon::default();
        beacon.show(None);
        assert!(beacon.publisher.is_none());
        assert_eq!(beacon.frame, None);
    }

    #[test]
    fn start_asks_for_the_frame_and_stop_ends_it() {
        let asked = Arc::new(AtomicUsize::new(0));
        let counter = asked.clone();
        start_with(move || {
            counter.fetch_add(1, Ordering::SeqCst);
            None
        });
        // A second start while running is ignored.
        start_with(|| panic!("only one beacon runs"));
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

    #[test]
    fn a_frame_never_panics_with_or_without_a_radio() {
        let mut beacon = Beacon::default();
        let frame = nectarlink_core::beacon::frame(&[3; 32], 1);
        beacon.show(Some(frame));
        assert_eq!(beacon.frame, Some(frame));
        beacon.show(None);
        assert!(beacon.publisher.is_none());
    }
}
