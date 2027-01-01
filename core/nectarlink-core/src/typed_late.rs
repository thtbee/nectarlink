// SPDX-License-Identifier: MPL-2.0
//! What's typed on another device is dropped when it gets there late: this device's clock for
//! [`nectarlink_protocol::typed_late`].

use std::{
    sync::{Mutex, PoisonError},
    time::Instant,
};

use nectarlink_protocol::{
    Envelope,
    typed_late::{self, Arrivals},
};

pub use nectarlink_protocol::typed_late::TOO_LATE;

use crate::pointer::clock_ms;

/// Says in `env` that it was typed at `typed`.
pub(crate) fn stamp(env: &mut Envelope, typed: Instant) {
    typed_late::stamp(env, typed.elapsed(), clock_ms());
}

/// Whether what's in `env` comes too late to be typed, going by the `arrivals` in its session.
pub(crate) fn is_too_late(env: &Envelope, arrivals: &Mutex<Arrivals>) -> bool {
    arrivals.lock().unwrap_or_else(PoisonError::into_inner).is_too_late(env, clock_ms())
}
