// SPDX-License-Identifier: MPL-2.0
//! Keeps test nodes on this computer: their sockets bind to `127.0.0.1`
//! instead of every address, and they neither announce nor search on the
//! network. Every new test program is a new app to Windows Firewall, which
//! asks about each one that listens on the network.
//!
//! On by default in this crate's own test builds (the `test-support` feature).
//! Other debug builds turn it on with `NECTARLINK_LOOPBACK_ONLY=1`, or from a
//! test with [`stay_on_loopback`]; `NECTARLINK_LOOPBACK_ONLY=0` turns it off
//! for the tests that need a real network. A release build has none of this:
//! it never reads the variable, and [`stay_on_loopback`] does nothing.

use std::net::{IpAddr, Ipv4Addr};

#[cfg(any(feature = "test-support", debug_assertions))]
mod setting {
    use std::sync::OnceLock;

    static ONLY: OnceLock<bool> = OnceLock::new();

    fn from_env() -> Option<bool> {
        super::parse(std::env::var("NECTARLINK_LOOPBACK_ONLY").ok().as_deref())
    }

    /// Settled at the first look, so every socket of a process gets the same answer.
    pub(super) fn only() -> bool {
        *ONLY.get_or_init(|| from_env().unwrap_or(cfg!(feature = "test-support")))
    }

    pub(super) fn turn_on() {
        let on = *ONLY.get_or_init(|| from_env().unwrap_or(true));
        if !on {
            tracing::debug!("NECTARLINK_LOOPBACK_ONLY=0: staying on the real network");
        }
    }
}

#[cfg(any(feature = "test-support", debug_assertions))]
fn parse(value: Option<&str>) -> Option<bool> {
    match value?.trim() {
        "1" => Some(true),
        "0" => Some(false),
        _ => None,
    }
}

/// Whether this process keeps to `127.0.0.1`. Always false in a release build.
#[cfg(any(feature = "test-support", debug_assertions))]
pub(crate) fn only() -> bool {
    setting::only()
}

#[cfg(not(any(feature = "test-support", debug_assertions)))]
pub(crate) const fn only() -> bool {
    false
}

/// For tests outside this crate that start nodes: keeps this process on
/// `127.0.0.1`. Call it before the first [`Node::start`](crate::Node::start).
/// Does nothing in a release build.
#[doc(hidden)]
pub fn stay_on_loopback() {
    #[cfg(any(feature = "test-support", debug_assertions))]
    setting::turn_on();
}

/// The IPv4 address to bind a socket to that other devices reach.
pub(crate) fn any_v4() -> Ipv4Addr {
    if only() { Ipv4Addr::LOCALHOST } else { Ipv4Addr::UNSPECIFIED }
}

/// Whether a socket bound to `ip` is one other devices reach.
pub(crate) fn is_open_to_others(ip: IpAddr) -> bool {
    ip.is_unspecified() || (only() && ip.is_loopback())
}

/// Whether `ip` is this computer itself, so never where another device is.
/// Test nodes on one computer do reach each other there.
pub(crate) fn is_this_computer(ip: IpAddr) -> bool {
    ip.to_canonical().is_loopback() && !only()
}

#[cfg(all(test, any(feature = "test-support", debug_assertions)))]
mod tests {
    use super::*;

    #[test]
    fn only_1_and_0_are_answers() {
        assert_eq!(parse(Some("1")), Some(true));
        assert_eq!(parse(Some(" 0 ")), Some(false));
        for other in [None, Some(""), Some("yes")] {
            assert_eq!(parse(other), None, "{other:?}");
        }
    }

    #[test]
    fn a_wildcard_socket_is_always_open_and_a_real_address_never_counts_as_this_computer() {
        let ip = |s: &str| s.parse::<IpAddr>().unwrap();
        assert!(is_open_to_others(ip("0.0.0.0")) && is_open_to_others(ip("::")));
        assert!(!is_open_to_others(ip("192.168.1.20")));
        assert!(!is_this_computer(ip("192.168.1.20")));
        // One answer for the process: loopback is where others are, or it's this computer.
        assert_ne!(is_open_to_others(ip("127.0.0.1")), is_this_computer(ip("127.0.0.1")));
        assert_eq!(any_v4().is_loopback(), only());
    }
}
