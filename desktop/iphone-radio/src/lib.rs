// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Bluetooth on Windows and Linux for [`nectarlink_iphone_bt`]: a link to an
//! iPhone this PC is paired with ([`SystemRadio`]), and pairing one
//! ([`search`], [`pair`]). A Mac needs none of it: there, iPhones are looked
//! after by the system itself. The other way round, [`doorbell`] is a service
//! of this PC's that iPhones connect to.

pub mod calls;
pub mod doorbell;
#[cfg(target_os = "linux")]
mod linux;
pub mod texts;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "linux")]
use linux as system;
#[cfg(windows)]
use windows as system;

#[cfg(any(windows, target_os = "linux"))]
pub use system::{Search, SystemRadio, pair, paired_phones, search};

/// Whether this system can have a bridge to an iPhone at all.
pub const SUPPORTED: bool = cfg!(any(windows, target_os = "linux"));

/// A phone Bluetooth knows, paired or near.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Phone {
    /// Its Bluetooth address, as text.
    pub address: String,
    pub name: String,
    pub paired: bool,
}

/// Why pairing didn't work.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PairError {
    /// Someone said no, here or on the phone.
    Declined,
    /// Nobody answered in time.
    TimedOut,
    /// It isn't near, or left its Bluetooth page.
    NotFound,
    /// The phone still has a pairing with this PC that this PC forgot: it must
    /// be removed there first.
    KnownThere,
    /// For the log.
    Failed(String),
}

/// Whether a device class is a phone's or a tablet's: an iPad says it is a computer.
#[cfg(any(windows, target_os = "linux"))]
fn is_phone_class(class: u32) -> bool {
    let (major, minor) = (class >> 8 & 0x1F, class >> 2 & 0x3F);
    major == 2 || (major == 1 && minor == 7)
}

#[cfg(all(test, any(windows, target_os = "linux")))]
mod tests {
    #[test]
    fn phones_and_tablets_are_told_from_other_devices() {
        // A smartphone, a tablet, a laptop, a headset.
        assert!(super::is_phone_class(0x007A_020C));
        assert!(super::is_phone_class(0x0000_011C));
        assert!(!super::is_phone_class(0x0000_010C));
        assert!(!super::is_phone_class(0x0024_0404));
    }
}
