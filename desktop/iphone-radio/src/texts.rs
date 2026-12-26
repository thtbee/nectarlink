// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Links over classic Bluetooth to what an iPhone gives a car: its texts and
//! phone book ([`nectarlink_iphone_texts`]). And the service of this PC's that
//! an iPhone connects to when a text comes. Both live as long as [`Doors`].

use std::sync::Arc;

#[cfg(any(windows, target_os = "linux"))]
pub use crate::system::texts::Doors;

/// An iPhone says that something came. Its address, where the system tells it.
/// Called from any thread.
pub type News = Arc<dyn Fn(Option<&str>) + Send + Sync>;

/// A service's whole UUID, from its short number.
pub const fn uuid(short: u16) -> u128 {
    (short as u128) << 96 | 0x0000_0000_0000_1000_8000_0080_5F9B_34FB
}

/// Listens to an iPhone that connected to this PC, on a thread of its own.
#[cfg(any(windows, target_os = "linux"))]
pub(crate) fn listen_to(
    mut stream: Box<dyn nectarlink_iphone_texts::Stream>,
    address: Option<String>,
    news: News,
) {
    let spawned = std::thread::Builder::new().name("iphone-news".into()).spawn(move || {
        if let Err(e) = nectarlink_iphone_texts::map::hear(&mut stream, || news(address.as_deref())) {
            tracing::debug!(error = %e, "an iPhone that brought news left");
        }
    });
    if let Err(e) = spawned {
        tracing::warn!(error = %e, "can't listen to an iPhone that brings news");
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_short_number_is_the_whole_uuid() {
        assert_eq!(super::uuid(0x1132), 0x0000_1132_0000_1000_8000_0080_5F9B_34FB);
    }
}
