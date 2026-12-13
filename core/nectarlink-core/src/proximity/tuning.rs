// SPDX-License-Identifier: MPL-2.0
//! Every number proximity awareness runs on, in one place. These are the
//! spec's conservative starting points (#862). The signal levels are
//! placeholders until RSSI traces from real phones and PCs set them; change
//! them here and nowhere else.

/// How long the beacon has to be weak or silent before the phone counts as
/// away. A pocket or a body in the way for a moment isn't leaving.
pub const AWAY_DELAY_MS: u64 = 30_000;

/// How long the session has to stay off this network (a relay, or no path
/// picked yet) before the phone counts as away. A Wi-Fi roam or a path being
/// picked again after a network change takes a few seconds and isn't leaving.
pub const REMOTE_DELAY_MS: u64 = 10_000;

/// Readings older than this don't count.
pub const READINGS_WINDOW_MS: u64 = 15_000;
/// At most this many recent readings are kept (their median is the signal).
pub const MAX_READINGS: usize = 5;

/// "In the same room": near at this level or stronger (dBm).
pub const ROOM_ENTER_DBM: i16 = -80;
/// Once near, away only this far under the enter level (a Schmitt trigger).
pub const HYSTERESIS_DB: i16 = 10;
/// One reading this far over the enter level is enough to be near; else two
/// of the last three at the level.
pub const STRONG_MARGIN_DB: i16 = 6;

/// "At the desk": the enter level is the median measured where the user
/// sits, less this margin...
pub const DESK_MARGIN_DB: i16 = 6;
/// ...kept between these, so a reading taken against the adapter, or far
/// from it, still gives a usable level.
pub const DESK_MIN_DBM: i16 = -85;
pub const DESK_MAX_DBM: i16 = -55;
/// "Measure where I sit" listens this long.
pub const CALIBRATION_MS: u64 = 10_000;

/// "I'm at <PC>" counts as near this long.
pub const OVERRIDE_MS: u64 = 60 * 60 * 1000;

/// The phone's "Allow once?" prompt waits this long for an answer.
pub const ALLOW_ONCE_TIMEOUT_MS: u64 = 60_000;

/// After "Allow once?" goes unallowed (Not now, swiped away, no answer, or
/// nowhere to ask), the phone asks that PC nothing for this long and refuses
/// its trusted requests as away. Two minutes: long enough that a burst of
/// reads, a retrying mounted drive or someone trying again at the PC can't
/// bring the question straight back (asking until someone taps Allow is
/// what this guards against), short enough that an owner who said no by
/// mistake isn't kept waiting. The phone being near ends it sooner.
pub const ALLOW_ONCE_QUIET_MS: u64 = 2 * 60 * 1000;

/// "Lock PC" never runs within this many seconds of keyboard or mouse use on
/// the PC: someone is at it, whatever the phone says.
pub const LOCK_INPUT_GUARD_MS: u32 = 10_000;

/// A "comes back" rule fires only after the phone was away at least this
/// long, so the first reading after connecting doesn't fire it.
pub const COME_BACK_AFTER_MS: u64 = AWAY_DELAY_MS;
