// SPDX-License-Identifier: MPL-2.0

use super::*;

mod network_change_tests;
mod new_socket_tests;

#[cfg(test)]
mod clipboard_expiry_tests;

#[cfg(test)]
mod sighting_tests;

/// Reading mDNS packets goes on after one that can't be read.
#[cfg(test)]
mod mdns_reading_tests;

/// The endpoint's sockets come back after a network change.
#[cfg(test)]
mod socket_rebind_tests;

/// A connection stays while the other device reads nothing for a moment.
#[cfg(test)]
mod paused_reader_tests;

#[cfg(test)]
mod bonjour_tests;

#[cfg(test)]
mod seen_on_lan_tests;

#[cfg(test)]
mod dial_step_tests;

#[cfg(test)]
mod asleep_tests;

#[cfg(test)]
mod doorbell_tests;

#[cfg(test)]
mod wake_tests;

#[cfg(test)]
mod send_helper_tests;

/// An incoming transfer whose receive attempt has ended still ends its row
/// on Cancel, whatever the sender knows of it (#1055).
#[cfg(test)]
mod stuck_incoming_tests;
mod switch_read_tests;

/// Editing a clip changes what its Timeline row shows and matches.
#[cfg(test)]
mod clip_edit_tests;

#[cfg(test)]
mod local_capability_tests;

#[cfg(test)]
mod queue_persist_tests;

#[cfg(test)]
mod photo_mark_tests;

#[cfg(test)]
mod open_source_tests;

/// Unpairing leaves nothing of a device behind that isn't meant to stay.
#[cfg(test)]
mod unpairing_tests;
