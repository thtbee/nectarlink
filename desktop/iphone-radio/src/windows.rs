// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Windows: `Windows.Devices.Bluetooth`, which an app without a package can
//! use too. The link asks Windows to keep the iPhone connected
//! (`GattSession.MaintainConnection`) and shares the iPhone's services with
//! whoever else reads them, as Phone Link does.

#![allow(unsafe_code)]

use std::{
    collections::HashMap,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use nectarlink_iphone_bt::{
    Channel, Service,
    radio::{Adapter, Heard, Link, OpenError, Radio, Tell, address_text, parse_address},
    session::{Fault, Op},
};
use windows::{
    Devices::{
        Bluetooth::{
            BluetoothCacheMode, BluetoothConnectionStatus, BluetoothDevice, BluetoothLEDevice,
            GenericAttributeProfile::{
                GattCharacteristic, GattClientCharacteristicConfigurationDescriptorValue as Cccd,
                GattCommunicationStatus, GattDeviceService, GattOpenStatus, GattProtectionLevel, GattSession,
                GattSharingMode, GattValueChangedEventArgs, GattWriteOption,
            },
        },
        Enumeration::{
            DeviceInformation, DevicePairingKinds, DevicePairingProtectionLevel,
            DevicePairingRequestedEventArgs, DevicePairingResultStatus, DeviceWatcher,
        },
        Radios::{Radio as SystemSwitch, RadioKind, RadioState},
    },
    Foundation::TypedEventHandler,
    Storage::Streams::{DataReader, DataWriter, IBuffer},
    Win32::System::Com::CoIncrementMTAUsage,
    core::{Error, GUID, HSTRING, Result as WinResult},
};

use crate::{PairError, Phone};

pub mod doorbell;
pub mod texts;

/// Keeps COM's multithreaded apartment for the rest of the process: the
/// factories these calls cache must not outlive it.
fn keep_mta() {
    static KEPT: std::sync::Once = std::sync::Once::new();
    KEPT.call_once(|| {
        // SAFETY: no arguments; the cookie is never handed back on purpose.
        if let Err(e) = unsafe { CoIncrementMTAUsage() } {
            tracing::warn!(error = %e, "can't keep COM's multithreaded apartment");
        }
    });
}

/// This PC's Bluetooth.
#[derive(Debug, Default)]
pub struct SystemRadio;

impl SystemRadio {
    pub fn new() -> SystemRadio {
        SystemRadio
    }
}

impl Radio for SystemRadio {
    fn adapter(&mut self) -> Adapter {
        keep_mta();
        let Ok(radios) = SystemSwitch::GetRadiosAsync().and_then(|op| op.join()) else {
            return Adapter::Missing;
        };
        let states: Vec<RadioState> = radios
            .into_iter()
            .filter(|r| r.Kind().is_ok_and(|k| k == RadioKind::Bluetooth))
            .filter_map(|r| r.State().ok())
            .collect();
        match states.as_slice() {
            [] => Adapter::Missing,
            states if states.contains(&RadioState::On) => Adapter::On,
            _ => Adapter::Off,
        }
    }

    fn open(&mut self, address: &str, tell: Tell) -> Result<Box<dyn Link>, OpenError> {
        keep_mta();
        let address = parse_address(address).ok_or(OpenError::NotPaired)?;
        let device = paired_le(address).ok_or(OpenError::NotPaired)?;
        let link = WindowsLink::new(device, tell).map_err(|e| OpenError::Failed(e.to_string()))?;
        Ok(Box::new(link))
    }
}

/// The paired iPhone as Bluetooth Low Energy knows it. A phone paired only the
/// classic way isn't one: it shows its notifications to nobody.
fn paired_le(address: u64) -> Option<BluetoothLEDevice> {
    let selector = BluetoothLEDevice::GetDeviceSelectorFromPairingState(true).ok()?;
    let known = DeviceInformation::FindAllAsyncAqsFilter(&selector).ok()?.join().ok()?;
    for info in known {
        let device = info.Id().and_then(|id| BluetoothLEDevice::FromIdAsync(&id)?.join());
        if let Ok(device) = device
            && device.BluetoothAddress().is_ok_and(|a| a == address)
        {
            return Some(device);
        }
    }
    let device = BluetoothLEDevice::FromBluetoothAddressAsync(address).ok()?.join().ok()?;
    let paired = device.DeviceInformation().and_then(|i| i.Pairing()).and_then(|p| p.IsPaired());
    paired.unwrap_or(false).then_some(device)
}

struct WindowsLink {
    device: BluetoothLEDevice,
    session: GattSession,
    tell: Tell,
    /// For the events' removal: connection, services.
    tokens: [i64; 2],
    services: Vec<GattDeviceService>,
    channels: HashMap<Channel, (GattCharacteristic, Option<i64>)>,
    /// A try to reach the iPhone is going on: Windows gives up after some seconds.
    reaching: Arc<AtomicBool>,
}

impl WindowsLink {
    fn new(device: BluetoothLEDevice, tell: Tell) -> WinResult<WindowsLink> {
        let session = GattSession::FromDeviceIdAsync(&device.BluetoothDeviceId()?)?.join()?;
        // Windows connects whenever the iPhone is near, and stays connected.
        session.SetMaintainConnection(true)?;
        let said = tell.clone();
        let connection = device.ConnectionStatusChanged(&TypedEventHandler::new(
            move |device: windows::core::Ref<'_, BluetoothLEDevice>, _| {
                if let Some(device) = device.as_ref() {
                    said(Heard::Connected(
                        device.ConnectionStatus()? == BluetoothConnectionStatus::Connected,
                    ));
                }
                Ok(())
            },
        ))?;
        let said = tell.clone();
        let changed = device.GattServicesChanged(&TypedEventHandler::new(move |_, _| {
            said(Heard::ServicesChanged);
            Ok(())
        }));
        let changed = match changed {
            Ok(token) => token,
            Err(e) => {
                let _ = device.RemoveConnectionStatusChanged(connection);
                return Err(e);
            }
        };
        Ok(WindowsLink {
            device,
            session,
            tell,
            tokens: [connection, changed],
            services: Vec::new(),
            channels: HashMap::new(),
            reaching: Arc::default(),
        })
    }

    /// Lets go of the services and what was listened to.
    fn forget(&mut self) {
        for (channel, token) in self.channels.drain().map(|(_, c)| c) {
            if let Some(token) = token {
                let _ = channel.RemoveValueChanged(token);
            }
        }
        for service in self.services.drain(..) {
            let _ = service.Close();
        }
    }

    fn service(
        &self,
        service: Service,
        mode: BluetoothCacheMode,
    ) -> Result<Option<GattDeviceService>, Fault> {
        let uuid = GUID::from_u128(service.uuid());
        let found = self
            .device
            .GetGattServicesForUuidWithCacheModeAsync(uuid, mode)
            .and_then(|op| op.join())
            .map_err(fault)?;
        checked(found.Status(), || found.ProtocolError().and_then(|e| e.Value()))?;
        let Some(service) = found.Services().map_err(fault)?.into_iter().next() else { return Ok(None) };
        let opened = service.OpenAsync(GattSharingMode::SharedReadAndWrite).and_then(|op| op.join());
        match opened {
            Ok(GattOpenStatus::Success | GattOpenStatus::AlreadyOpened) => Ok(Some(service)),
            other => {
                tracing::info!(?other, "another app keeps the iPhone's service to itself");
                Ok(None)
            }
        }
    }

    fn listen(&mut self, channel: Channel, on: bool) -> Result<(), Fault> {
        let tell = self.tell.clone();
        let (characteristic, token) = self.channels.get_mut(&channel).ok_or(Fault::Failed)?;
        if on && token.is_none() {
            // First the handler: the iPhone starts talking before the write returns.
            let handler =
                TypedEventHandler::new(move |_, args: windows::core::Ref<'_, GattValueChangedEventArgs>| {
                    if let Some(args) = args.as_ref() {
                        tell(Heard::Value(channel, bytes(&args.CharacteristicValue()?)?));
                    }
                    Ok(())
                });
            *token = Some(characteristic.ValueChanged(&handler).map_err(fault)?);
        }
        let value = if on { Cccd::Notify } else { Cccd::None };
        let result = characteristic
            .WriteClientCharacteristicConfigurationDescriptorWithResultAsync(value)
            .and_then(|op| op.join())
            .map_err(fault)?;
        checked(result.Status(), || result.ProtocolError().and_then(|e| e.Value()))
    }
}

impl Link for WindowsLink {
    fn is_connected(&self) -> bool {
        self.device.ConnectionStatus().is_ok_and(|s| s == BluetoothConnectionStatus::Connected)
    }

    fn reach(&mut self) {
        if self.reaching.swap(true, Ordering::SeqCst) {
            return;
        }
        // Asking the iPhone itself makes Windows connect. It can take a while
        // to give up, and an answered call or a closed app mustn't wait for that.
        let (device, reaching) = (self.device.clone(), self.reaching.clone());
        let spawned = std::thread::Builder::new().name("iphone-bt-reach".into()).spawn(move || {
            let _ = device
                .GetGattServicesForUuidWithCacheModeAsync(
                    GUID::from_u128(Service::Battery.uuid()),
                    BluetoothCacheMode::Uncached,
                )
                .and_then(|op| op.join());
            reaching.store(false, Ordering::SeqCst);
        });
        if spawned.is_err() {
            self.reaching.store(false, Ordering::SeqCst);
        }
    }

    fn look(&mut self, fresh: bool) -> Result<Vec<Channel>, Fault> {
        if !self.is_connected() {
            self.forget();
            return Err(Fault::Gone);
        }
        // The iPhone starts over only when it's told anew.
        let listening: Vec<Channel> =
            self.channels.iter().filter(|(_, (_, token))| token.is_some()).map(|(c, _)| *c).collect();
        for channel in listening {
            let _ = self.listen(channel, false);
        }
        self.forget();
        let mode = if fresh { BluetoothCacheMode::Uncached } else { BluetoothCacheMode::Cached };
        for wanted in Service::ALL {
            let Some(service) = self.service(wanted, mode)? else { continue };
            let found = service.GetCharacteristicsWithCacheModeAsync(mode).and_then(|op| op.join());
            // Kept before anything can fail, so it's let go of in the end.
            self.services.push(service);
            let found = found.map_err(fault)?;
            checked(found.Status(), || found.ProtocolError().and_then(|e| e.Value()))?;
            for characteristic in found.Characteristics().map_err(fault)? {
                let Ok(uuid) = characteristic.Uuid() else { continue };
                let channel = Channel::ALL
                    .into_iter()
                    .find(|c| c.service() == wanted && GUID::from_u128(c.uuid()) == uuid);
                if let Some(channel) = channel {
                    if wanted != Service::Battery {
                        let _ = characteristic.SetProtectionLevel(GattProtectionLevel::EncryptionRequired);
                    }
                    self.channels.insert(channel, (characteristic, None));
                }
            }
        }
        let mut found: Vec<Channel> = self.channels.keys().copied().collect();
        found.sort();
        Ok(found)
    }

    fn run(&mut self, op: &Op) -> Result<Vec<u8>, Fault> {
        match op {
            Op::Subscribe(channel) => self.listen(*channel, true).map(|()| Vec::new()),
            Op::Unsubscribe(channel) => self.listen(*channel, false).map(|()| Vec::new()),
            Op::Write(channel, value) => {
                let (characteristic, _) = self.channels.get(channel).ok_or(Fault::Failed)?;
                let result = buffer(value)
                    .and_then(|b| {
                        characteristic
                            .WriteValueWithResultAndOptionAsync(&b, GattWriteOption::WriteWithResponse)?
                            .join()
                    })
                    .map_err(fault)?;
                checked(result.Status(), || result.ProtocolError().and_then(|e| e.Value()))?;
                Ok(Vec::new())
            }
            Op::Read(channel) => {
                let (characteristic, _) = self.channels.get(channel).ok_or(Fault::Failed)?;
                let result = characteristic
                    .ReadValueWithCacheModeAsync(BluetoothCacheMode::Uncached)
                    .and_then(|op| op.join())
                    .map_err(fault)?;
                checked(result.Status(), || result.ProtocolError().and_then(|e| e.Value()))?;
                result.Value().and_then(|b| bytes(&b)).map_err(fault)
            }
        }
    }
}

impl Drop for WindowsLink {
    fn drop(&mut self) {
        self.forget();
        let _ = self.device.RemoveConnectionStatusChanged(self.tokens[0]);
        let _ = self.device.RemoveGattServicesChanged(self.tokens[1]);
        let _ = self.session.SetMaintainConnection(false);
        let _ = self.session.Close();
        let _ = self.device.Close();
    }
}

fn checked(
    status: WinResult<GattCommunicationStatus>,
    code: impl FnOnce() -> WinResult<u8>,
) -> Result<(), Fault> {
    match status.map_err(fault)? {
        GattCommunicationStatus::Success => Ok(()),
        GattCommunicationStatus::Unreachable => Err(Fault::Gone),
        GattCommunicationStatus::AccessDenied => Err(Fault::NotAllowed),
        GattCommunicationStatus::ProtocolError => Err(code().map_or(Fault::Failed, Fault::from_att)),
        _ => Err(Fault::Failed),
    }
}

/// A failed call. Some of them carry the attribute protocol's error byte
/// (`E_BLUETOOTH_ATT_*`, 0x806500xx).
fn fault(error: Error) -> Fault {
    match error.code().0 as u32 {
        code @ 0x8065_0001..=0x8065_00FF => Fault::from_att(code as u8),
        // The object was closed; the device isn't connected or isn't ready.
        0x8000_0013 | 0x8007_048F | 0x8007_0015 => Fault::Gone,
        _ => {
            tracing::debug!(%error, "a Bluetooth call failed");
            Fault::Failed
        }
    }
}

fn bytes(buffer: &IBuffer) -> WinResult<Vec<u8>> {
    let mut bytes = vec![0; buffer.Length()? as usize];
    DataReader::FromBuffer(buffer)?.ReadBytes(&mut bytes)?;
    Ok(bytes)
}

fn buffer(bytes: &[u8]) -> WinResult<IBuffer> {
    let writer = DataWriter::new()?;
    writer.WriteBytes(bytes)?;
    writer.DetachBuffer()
}

// ---- Pairing ----

/// A Bluetooth device as a phone, if it is one. Asks Windows; blocks a moment.
fn phone(id: &HSTRING) -> Option<Phone> {
    let device = BluetoothDevice::FromIdAsync(id).ok()?.join().ok()?;
    let class = device.ClassOfDevice().and_then(|c| c.RawValue()).ok()?;
    if !crate::is_phone_class(class) {
        return None;
    }
    let paired = device.DeviceInformation().and_then(|i| i.Pairing()).and_then(|p| p.IsPaired());
    Some(Phone {
        address: address_text(device.BluetoothAddress().ok()?),
        name: device.Name().ok()?.to_string_lossy(),
        paired: paired.unwrap_or(false),
    })
}

/// The phones this PC is paired with over Bluetooth.
pub fn paired_phones() -> Vec<Phone> {
    keep_mta();
    let selector = BluetoothDevice::GetDeviceSelectorFromPairingState(true);
    let known = selector.and_then(|s| DeviceInformation::FindAllAsyncAqsFilter(&s)?.join());
    let Ok(known) = known else { return Vec::new() };
    known.into_iter().filter_map(|info| phone(&info.Id().ok()?)).collect()
}

/// A search for phones near this PC. Ends when dropped.
#[derive(Debug)]
pub struct Search {
    watcher: DeviceWatcher,
    /// Windows looks around for half a minute; it's told to go on until then.
    going: Arc<AtomicBool>,
}

/// Looks for phones that can be paired; `found` is told of each, from any
/// thread. A phone only shows while its Bluetooth page is open.
pub fn search(found: impl Fn(Phone) + Send + Sync + 'static) -> Result<Search, String> {
    keep_mta();
    let start = || -> WinResult<Search> {
        let selector = BluetoothDevice::GetDeviceSelectorFromPairingState(false)?;
        let watcher = DeviceInformation::CreateWatcherAqsFilter(&selector)?;
        watcher.Added(&TypedEventHandler::new(
            move |_, info: windows::core::Ref<'_, DeviceInformation>| {
                if let Some(info) = info.as_ref()
                    && let Some(phone) = phone(&info.Id()?)
                {
                    found(phone);
                }
                Ok(())
            },
        ))?;
        // The first round is over: what it stops at is started again.
        watcher.EnumerationCompleted(&TypedEventHandler::new(
            |watcher: windows::core::Ref<'_, DeviceWatcher>, _| {
                if let Some(watcher) = watcher.as_ref() {
                    watcher.Stop()?;
                }
                Ok(())
            },
        ))?;
        let going = Arc::new(AtomicBool::new(true));
        let on = going.clone();
        watcher.Stopped(&TypedEventHandler::new(
            move |watcher: windows::core::Ref<'_, DeviceWatcher>, _| {
                if on.load(Ordering::SeqCst)
                    && let Some(watcher) = watcher.as_ref()
                {
                    watcher.Start()?;
                }
                Ok(())
            },
        ))?;
        watcher.Start()?;
        Ok(Search { watcher, going })
    };
    start().map_err(|e| e.to_string())
}

impl Drop for Search {
    fn drop(&mut self) {
        self.going.store(false, Ordering::SeqCst);
        let _ = self.watcher.Stop();
    }
}

/// How long the low energy half of a pairing may take to show up.
const LE_WITHIN: Duration = Duration::from_secs(12);

/// Pairs with the phone at `address`. Both show a number: `same` is asked, on
/// another thread, whether it's the same on both, and may take its time.
/// Blocks until the phone's user answered too.
pub fn pair(address: &str, same: impl Fn(&str) -> bool + Send + Sync + 'static) -> Result<(), PairError> {
    keep_mta();
    let address = parse_address(address).ok_or(PairError::NotFound)?;
    let failed = |e: Error| PairError::Failed(e.to_string());
    let same = Arc::new(same);
    let device = BluetoothDevice::FromBluetoothAddressAsync(address)
        .and_then(|op| op.join())
        .map_err(|_| PairError::NotFound)?;
    pair_with(&device.DeviceInformation().map_err(failed)?, same.clone())?;
    // The notifications come over Bluetooth Low Energy, whose keys the two
    // work out from this pairing by themselves.
    let until = Instant::now() + LE_WITHIN;
    while Instant::now() < until {
        if paired_le(address).is_some() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    // They didn't: pair that half too.
    let device = BluetoothLEDevice::FromBluetoothAddressAsync(address)
        .and_then(|op| op.join())
        .map_err(|_| PairError::Failed("no low energy pairing".into()))?;
    pair_with(&device.DeviceInformation().map_err(failed)?, same)
}

fn pair_with(
    info: &DeviceInformation,
    same: Arc<dyn Fn(&str) -> bool + Send + Sync>,
) -> Result<(), PairError> {
    let failed = |e: Error| PairError::Failed(e.to_string());
    let custom = info.Pairing().and_then(|p| p.Custom()).map_err(failed)?;
    let asked = custom
        .PairingRequested(&TypedEventHandler::new(
            move |_, args: windows::core::Ref<'_, DevicePairingRequestedEventArgs>| {
                let Some(args) = args.as_ref() else { return Ok(()) };
                let yes = match args.PairingKind()? {
                    DevicePairingKinds::ConfirmPinMatch => same(&args.Pin()?.to_string_lossy()),
                    DevicePairingKinds::ConfirmOnly => same(""),
                    _ => false,
                };
                if yes { args.Accept() } else { Ok(()) }
            },
        ))
        .map_err(failed)?;
    let result = custom
        .PairWithProtectionLevelAsync(
            DevicePairingKinds::ConfirmPinMatch | DevicePairingKinds::ConfirmOnly,
            DevicePairingProtectionLevel::Encryption,
        )
        .and_then(|op| op.join())
        .and_then(|r| r.Status());
    let _ = custom.RemovePairingRequested(asked);
    match result.map_err(failed)? {
        DevicePairingResultStatus::Paired | DevicePairingResultStatus::AlreadyPaired => Ok(()),
        DevicePairingResultStatus::PairingCanceled
        | DevicePairingResultStatus::RejectedByHandler
        | DevicePairingResultStatus::ConnectionRejected
        | DevicePairingResultStatus::AuthenticationFailure => Err(PairError::Declined),
        DevicePairingResultStatus::AuthenticationTimeout => Err(PairError::TimedOut),
        DevicePairingResultStatus::NotReadyToPair | DevicePairingResultStatus::NotPaired => {
            Err(PairError::NotFound)
        }
        DevicePairingResultStatus::RemoteDeviceHasAssociation => Err(PairError::KnownThere),
        other => Err(PairError::Failed(format!("Windows says {}", other.0))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_call_says_what_the_iphone_said() {
        let error = |code: u32| Error::from_hresult(windows::core::HRESULT(code as i32));
        assert_eq!(fault(error(0x8065_0005)), Fault::NotAllowed);
        assert_eq!(fault(error(0x8065_00A2)), Fault::Code(0xA2));
        assert_eq!(fault(error(0x8000_0013)), Fault::Gone);
        assert_eq!(fault(error(0x8000_4005)), Fault::Failed);
    }

    #[test]
    fn bytes_go_through_windows_buffers_whole() {
        keep_mta();
        for value in [&[][..], &[1], &[0; 512]] {
            assert_eq!(bytes(&buffer(value).unwrap()).unwrap(), value);
        }
    }

    /// Asks this PC for real: whatever it has, nothing fails. A machine without
    /// Bluetooth has no paired phone to link to.
    #[test]
    fn this_pcs_bluetooth_is_read() {
        let adapter = SystemRadio.adapter();
        let phones = paired_phones();
        eprintln!("{adapter:?}, {} phones paired", phones.len());
        let nobody = SystemRadio.open("02:00:00:00:00:01", Arc::new(|_| {}));
        assert!(matches!(nobody, Err(OpenError::NotPaired)));
    }
}
