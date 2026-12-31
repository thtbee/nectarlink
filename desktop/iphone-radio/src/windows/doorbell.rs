// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The doorbell's service on Windows (`GattServiceProvider`). Windows asks the
//! user itself when an iPhone wants to pair, and advertises under the PC's own
//! Bluetooth name.

use std::{
    collections::HashSet,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::channel,
    },
    time::{Duration, Instant},
};

use windows::{
    Devices::Bluetooth::{
        BluetoothAdapter, BluetoothError,
        GenericAttributeProfile::{
            GattCharacteristicProperties, GattCommunicationStatus, GattLocalCharacteristic,
            GattLocalCharacteristicParameters, GattProtectionLevel, GattServiceProvider,
            GattServiceProviderAdvertisementStatus as Status, GattServiceProviderAdvertisingParameters,
            GattSession, GattSessionStatus, GattSubscribedClient, GattWriteOption,
            GattWriteRequestedEventArgs,
        },
    },
    Foundation::TypedEventHandler,
    core::{Error, GUID, Ref, Result as WinResult},
};

use super::{SystemRadio, buffer, bytes, keep_mta};
use crate::doorbell::{Bell, CantServe, Desk, Ids, SERVICE_DATA};
use nectarlink_iphone_bt::radio::{Adapter, Radio};

/// The attribute protocol's first error an app may give a meaning: this PC
/// doesn't know the hello.
const UNKNOWN_HELLO: u8 = 0x80;
/// How long Windows may take to stop advertising.
const STOPS_WITHIN: Duration = Duration::from_secs(2);
/// How long it may take to say whether a ring went out.
const SENDS_WITHIN: Duration = Duration::from_secs(5);

/// Starts the service. Blocks a moment.
pub fn serve(ids: Ids, desk: Arc<dyn Desk>) -> Result<Box<dyn Bell>, CantServe> {
    keep_mta();
    match SystemRadio.adapter() {
        Adapter::Missing => return Err(CantServe::Missing),
        Adapter::Off => return Err(CantServe::Off),
        Adapter::On => {}
    }
    let failed = |e: Error| CantServe::Failed(e.to_string());
    let adapter = BluetoothAdapter::GetDefaultAsync().and_then(|op| op.join()).map_err(failed)?;
    if !adapter.IsPeripheralRoleSupported().unwrap_or(false) {
        return Err(CantServe::Missing);
    }
    let result = GattServiceProvider::CreateAsync(guid(ids.service)?).and_then(|op| op.join());
    let result = result.map_err(failed)?;
    let provider = match result.Error().map_err(failed)? {
        BluetoothError::Success => result.ServiceProvider().map_err(failed)?,
        BluetoothError::RadioNotAvailable => return Err(CantServe::Off),
        BluetoothError::NotSupported => return Err(CantServe::Missing),
        other => return Err(CantServe::Failed(format!("Windows says {}", other.0))),
    };
    let ring = characteristic(&provider, ids.ring, GattCharacteristicProperties::Notify)?;
    let hello = characteristic(&provider, ids.hello, GattCharacteristicProperties::Write)?;
    let bell = WindowsBell { provider, ring, hello, tokens: Mutex::default(), found: AtomicBool::new(false) };
    bell.listen(desk).map_err(failed)?;
    bell.advertise(false).map_err(failed)?;
    Ok(Box::new(bell))
}

fn guid(text: &str) -> Result<GUID, CantServe> {
    let plain = text.replace('-', "");
    u128::from_str_radix(&plain, 16).map(GUID::from_u128).map_err(|e| CantServe::Failed(e.to_string()))
}

/// One that only a paired iPhone can use.
fn characteristic(
    provider: &GattServiceProvider,
    id: &str,
    does: GattCharacteristicProperties,
) -> Result<GattLocalCharacteristic, CantServe> {
    let id = guid(id)?;
    let make = || {
        let how = GattLocalCharacteristicParameters::new()?;
        how.SetCharacteristicProperties(does)?;
        how.SetReadProtectionLevel(GattProtectionLevel::EncryptionRequired)?;
        how.SetWriteProtectionLevel(GattProtectionLevel::EncryptionRequired)?;
        provider.Service()?.CreateCharacteristicAsync(id, &how)?.join()?.Characteristic()
    };
    make().map_err(|e| CantServe::Failed(e.to_string()))
}

struct WindowsBell {
    provider: GattServiceProvider,
    ring: GattLocalCharacteristic,
    hello: GattLocalCharacteristic,
    /// For the events' removal: hellos, who listens.
    tokens: Mutex<Option<[i64; 2]>>,
    /// Anyone may find this PC.
    found: AtomicBool,
}

/// What Windows calls the device of a session.
fn device(session: &GattSession) -> WinResult<String> {
    Ok(session.DeviceId()?.Id()?.to_string_lossy())
}

/// Those that listen for a ring and are connected.
fn listeners(ring: &GattLocalCharacteristic) -> WinResult<Vec<(String, GattSubscribedClient)>> {
    let mut listeners = Vec::new();
    for client in ring.SubscribedClients()? {
        let session = client.Session()?;
        if session.SessionStatus()? == GattSessionStatus::Active {
            listeners.push((device(&session)?, client));
        }
    }
    Ok(listeners)
}

fn take(args: &GattWriteRequestedEventArgs, desk: &dyn Desk) -> WinResult<()> {
    let from = device(&args.Session()?)?;
    let request = args.GetRequestAsync()?.join()?;
    let known = request.Offset()? == 0 && desk.hello(&from, &bytes(&request.Value()?)?);
    if request.Option()? != GattWriteOption::WriteWithResponse {
        return Ok(());
    }
    if known { request.Respond() } else { request.RespondWithProtocolError(UNKNOWN_HELLO) }
}

impl WindowsBell {
    fn listen(&self, desk: Arc<dyn Desk>) -> WinResult<()> {
        let hears = desk.clone();
        let hello = self.hello.WriteRequested(&TypedEventHandler::new(
            move |_, args: Ref<'_, GattWriteRequestedEventArgs>| {
                let Some(args) = args.as_ref() else { return Ok(()) };
                // Windows waits for an answer only as long as this isn't completed.
                let deferral = args.GetDeferral()?;
                let taken = take(args, &*hears);
                deferral.Complete()?;
                taken
            },
        ))?;
        let here: Mutex<HashSet<String>> = Mutex::default();
        let who = self.ring.SubscribedClientsChanged(&TypedEventHandler::new(
            move |ring: Ref<'_, GattLocalCharacteristic>, _| {
                let Some(ring) = ring.as_ref() else { return Ok(()) };
                let now: HashSet<String> = listeners(ring)?.into_iter().map(|(from, _)| from).collect();
                let before = {
                    let mut here = here.lock().unwrap_or_else(|e| e.into_inner());
                    std::mem::replace(&mut *here, now.clone())
                };
                before.difference(&now).for_each(|from| desk.gone(from));
                now.difference(&before).for_each(|from| desk.listens(from));
                Ok(())
            },
        ));
        match who {
            Ok(who) => {
                *self.tokens.lock().unwrap_or_else(|e| e.into_inner()) = Some([hello, who]);
                Ok(())
            }
            Err(e) => {
                let _ = self.hello.RemoveWriteRequested(hello);
                Err(e)
            }
        }
    }

    fn is_advertising(&self) -> bool {
        self.provider
            .AdvertisementStatus()
            .is_ok_and(|s| s == Status::Started || s == Status::StartedWithoutAllAdvertisementData)
    }

    fn advertise(&self, find_me: bool) -> WinResult<()> {
        let how = |data: bool| -> WinResult<GattServiceProviderAdvertisingParameters> {
            let how = GattServiceProviderAdvertisingParameters::new()?;
            how.SetIsConnectable(true)?;
            how.SetIsDiscoverable(find_me)?;
            if data {
                how.SetServiceData(&buffer(&SERVICE_DATA)?)?;
            }
            Ok(how)
        };
        if self.is_advertising() {
            // Windows 11 can change it while it goes on.
            if how(true).and_then(|how| self.provider.UpdateAdvertisingParameters(&how)).is_ok() {
                return Ok(());
            }
            self.provider.StopAdvertising()?;
            let until = Instant::now() + STOPS_WITHIN;
            while self.is_advertising() && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(20));
            }
        }
        // An older Windows, or an adapter with little room, takes no data.
        let with_data = how(true).and_then(|how| self.provider.StartAdvertisingWithParameters(&how));
        with_data.or_else(|_| self.provider.StartAdvertisingWithParameters(&how(false)?))
    }
}

impl Bell for WindowsBell {
    fn show(&self, on: bool) {
        if self.found.swap(on, Ordering::SeqCst) == on {
            return;
        }
        if let Err(e) = self.advertise(on) {
            tracing::warn!(error = %e, on, "can't change whether iPhones find this PC");
        }
    }

    fn ring(&self, to: &str, ring: &[u8]) -> bool {
        let send = || -> WinResult<bool> {
            for (from, client) in listeners(&self.ring)? {
                if from == to {
                    let sending = self.ring.NotifyValueForSubscribedClientAsync(&buffer(ring)?, &client)?;
                    let (say, said) = channel();
                    sending.when(move |sent| drop(say.send(sent)))?;
                    // Without an answer it may still be on its way.
                    let Ok(sent) = said.recv_timeout(SENDS_WITHIN) else { return Ok(true) };
                    return Ok(sent?.Status()? != GattCommunicationStatus::Unreachable);
                }
            }
            Ok(false)
        };
        send().unwrap_or_else(|e| {
            tracing::debug!(error = %e, "can't ring over Bluetooth");
            false
        })
    }

    fn works(&self) -> bool {
        // Aborted is what's left when Bluetooth was turned off meanwhile.
        SystemRadio.adapter() == Adapter::On
            && self.provider.AdvertisementStatus().is_ok_and(|s| s != Status::Aborted && s != Status::Stopped)
    }
}

impl Drop for WindowsBell {
    fn drop(&mut self) {
        if let Some([hello, who]) = self.tokens.lock().unwrap_or_else(|e| e.into_inner()).take() {
            let _ = self.hello.RemoveWriteRequested(hello);
            let _ = self.ring.RemoveSubscribedClientsChanged(who);
        }
        let _ = self.provider.StopAdvertising();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Nobody;

    impl Desk for Nobody {
        fn hello(&self, _: &str, _: &[u8]) -> bool {
            false
        }
        fn gone(&self, _: &str) {}
        fn may_pair(&self, _: &str) -> bool {
            false
        }
        fn stopped_pairing(&self) {}
    }

    /// Asks this PC for real: with Bluetooth it starts and stops, without it
    /// says so.
    #[test]
    fn this_pcs_bluetooth_serves_or_says_why_not() {
        let ids = Ids {
            service: "c6d4b8fd-3a1f-4b7a-8a53-0d6f1f0f7c01",
            ring: "c6d4b8fd-3a1f-4b7a-8a53-0d6f1f0f7c02",
            hello: "c6d4b8fd-3a1f-4b7a-8a53-0d6f1f0f7c03",
        };
        match serve(ids, Arc::new(Nobody)) {
            Ok(bell) => assert!(!bell.ring("nobody", &[0; 16])),
            Err(e) => eprintln!("no service: {e:?}"),
        }
        assert!(matches!(guid("not one"), Err(CantServe::Failed(_))));
    }
}
