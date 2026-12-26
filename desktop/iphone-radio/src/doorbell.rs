// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The service iPhones connect to, so this PC can wake their app
//! (docs/protocol/doorbell.md). This is only the Bluetooth: who an iPhone is
//! and when it's rung is for whoever has the [`Desk`]. Windows and Linux are
//! here ([`serve`]); a Mac's is with the app's other Objective-C.

#[cfg(any(windows, target_os = "linux"))]
pub use crate::system::doorbell::serve;

/// The service and its two characteristics, as UUID text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ids {
    pub service: &'static str,
    pub ring: &'static str,
    pub hello: &'static str,
}

/// What's advertised with the service: nothing to read out of it.
pub const SERVICE_DATA: [u8; 1] = [1];

/// Hears what iPhones do. Called from any thread; `from` names a device for as
/// long as it stays connected.
pub trait Desk: Send + Sync {
    /// `from` said which iPhone it is; whether this PC knows it.
    fn hello(&self, from: &str, hello: &[u8]) -> bool;

    /// `from` turned the rings on. Told by Windows alone, and nothing hangs on it: an
    /// iPhone is there once it said hello.
    fn listens(&self, _from: &str) {}

    fn gone(&self, from: &str);

    /// A device wants to pair and shows this number: is it the user's iPhone?
    /// Asked only while this PC can be found, and only where the system doesn't
    /// ask by itself. One that shows none is refused without asking. May take
    /// its time.
    fn may_pair(&self, code: &str) -> bool;

    /// The system stopped asking: the device gave up, or its time was over.
    fn stopped_pairing(&self);
}

/// Why this PC can't have the service now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CantServe {
    /// No Bluetooth, or none that can be connected to.
    Missing,
    Off,
    /// For the log.
    Failed(String),
}

/// The service, for as long as it isn't dropped.
pub trait Bell: Send + Sync {
    /// Whether any device can find this PC by the service, or only those that
    /// know it already can connect.
    fn show(&self, on: bool);

    /// Notifies `to` of `ring`. False when it isn't connected, as far as the
    /// system says. May wait for the system.
    fn ring(&self, to: &str, ring: &[u8]) -> bool;

    /// False once Bluetooth was turned off or started anew: this one is dead,
    /// and another has to be made. Asks the system; blocks a moment.
    fn works(&self) -> bool;
}

/// The Bluetooth address in what [`Desk`] calls a device, where it has one.
pub fn address(from: &str) -> Option<String> {
    // Windows: "BluetoothLE#BluetoothLE<this PC's>-<the device's>".
    // BlueZ: "/org/bluez/hci0/dev_A4_83_E7_12_34_56".
    let text = from.rsplit(['-', '/']).next()?;
    let text = text.strip_prefix("dev_").unwrap_or(text).replace('_', ":").to_uppercase();
    nectarlink_iphone_bt::radio::parse_address(&text).map(nectarlink_iphone_bt::radio::address_text)
}

/// Starts the service where there's no Bluetooth of ours.
#[cfg(not(any(windows, target_os = "linux")))]
pub fn serve(_ids: Ids, _desk: std::sync::Arc<dyn Desk>) -> Result<Box<dyn Bell>, CantServe> {
    Err(CantServe::Missing)
}

#[cfg(test)]
mod tests {
    use super::address;

    #[test]
    fn a_connected_device_has_its_address_in_its_name() {
        let is = Some("A4:83:E7:12:34:56".to_owned());
        assert_eq!(address("BluetoothLE#BluetoothLE00:11:22:33:44:55-a4:83:e7:12:34:56"), is);
        assert_eq!(address("/org/bluez/hci0/dev_A4_83_E7_12_34_56"), is);
        assert_eq!(address("6F1C1A52-0F0B-4C37-9C1E-0E7C2F6F4D11"), None, "a Mac tells none");
        assert_eq!(address(""), None);
    }
}
