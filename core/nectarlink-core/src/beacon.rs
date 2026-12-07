// SPDX-License-Identifier: MPL-2.0
//! The Bluetooth beacon a PC broadcasts so a paired phone wakes when it's
//! nearby ("Wake when PC is nearby" on Android, which asks Android to watch
//! for it).
//!
//! The beacon says nothing that lasts: after the 5-byte header `NCTR\x02` come
//! 8 bytes of a keyed BLAKE3 hash of the current 15-minute window, keyed by a
//! random secret the PC keeps and gives only to its paired phones
//! (`pc.beacon_key`, over the encrypted session). A phone that has the key
//! recognises its PC; anyone else sees a value that changes every window.
//! Removing a phone makes a new secret, so a phone that's gone can't follow
//! the PC any more.
//!
//! The PC broadcasts only while it has a paired phone that asks for it
//! ([`WAKE`]), or one from before this version ([`ROTATING`] missing), which
//! may still rely on it (that second case is for one release only), or while
//! a phone judging nearness by it is connected on this network
//! (`crate::proximity`).
//!
//! A Mac can't put manufacturer data in an advert, only service UUIDs, so it
//! carries the tag as a rotating 128-bit UUID instead ([`uuid`]): a keyed
//! hash of the window with the UUIDv4 version and variant bits set, and no
//! fixed part, so even the app isn't identifiable by it.

use crate::{DeviceId, Result, node::Shared};
use nectarlink_protocol::{Envelope, messages::DeviceKind};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// Header of a beacon frame: `NCTR` and the format, 2 (1 carried a fixed
/// part of the PC's device ID).
pub const MAGIC: &[u8; 5] = b"NCTR\x02";
/// Length of a beacon frame: [`MAGIC`] and the 8-byte tag.
pub const FRAME_LEN: usize = 13;
/// How long one tag lasts.
pub const WINDOW_SECS: u64 = 15 * 60;
/// Offered by phones that understand rotating beacons and take the key.
pub const ROTATING: &str = "beacon.rotating";
/// Offered by phones that want their PC's beacon: they wake when it's near,
/// or Android is looking for it to set that up.
pub const WAKE: &str = "beacon.wake";
/// PC to phone: the beacon's secret. One way, no answer.
pub(crate) const KEY_MSG: &str = "pc.beacon_key";
const CONTEXT: &[u8] = b"nectarlink-beacon-v2";
const UUID_CONTEXT: &[u8] = b"nectarlink-beacon-uuid-v2";
/// Length of the UUID form.
pub const UUID_LEN: usize = 16;

/// Body of `pc.beacon_key`: the 32-byte secret in lowercase hex.
#[derive(Serialize, Deserialize)]
pub(crate) struct BeaconKey {
    pub key: String,
}

/// Never prints the key.
impl std::fmt::Debug for BeaconKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("BeaconKey")
    }
}

/// The 15-minute window `unix_secs` falls in.
#[must_use]
pub fn window_at(unix_secs: u64) -> u64 {
    unix_secs / WINDOW_SECS
}

/// The window now.
#[must_use]
pub fn current_window() -> u64 {
    window_at(u64::try_from(crate::now_unix()).unwrap_or(0))
}

/// The beacon frame for `window` under `key`.
#[must_use]
pub fn frame(key: &[u8; 32], window: u64) -> [u8; FRAME_LEN] {
    let mut hasher = blake3::Hasher::new_keyed(key);
    hasher.update(CONTEXT);
    hasher.update(&window.to_le_bytes());
    let hash = hasher.finalize();
    let mut out = [0u8; FRAME_LEN];
    out[..MAGIC.len()].copy_from_slice(MAGIC);
    out[MAGIC.len()..].copy_from_slice(&hash.as_bytes()[..FRAME_LEN - MAGIC.len()]);
    out
}

/// The frames a phone looks for to recognise its PC around `window`: the one
/// before, this one and the next, so clocks a few minutes apart still match.
#[must_use]
pub fn frames_around(key: &[u8; 32], window: u64) -> Vec<[u8; FRAME_LEN]> {
    [window.saturating_sub(1), window, window.saturating_add(1)].into_iter().map(|w| frame(key, w)).collect()
}

/// The beacon as a service UUID for `window` under `key` (the form a Mac
/// broadcasts), in the order the UUID is written: `BLAKE3-keyed(key,
/// "nectarlink-beacon-uuid-v2" || u64_le(window))[0..16]` with the UUIDv4
/// version and variant bits set.
#[must_use]
pub fn uuid(key: &[u8; 32], window: u64) -> [u8; UUID_LEN] {
    let mut hasher = blake3::Hasher::new_keyed(key);
    hasher.update(UUID_CONTEXT);
    hasher.update(&window.to_le_bytes());
    let mut out = [0u8; UUID_LEN];
    out.copy_from_slice(&hasher.finalize().as_bytes()[..UUID_LEN]);
    out[6] = (out[6] & 0x0f) | 0x40;
    out[8] = (out[8] & 0x3f) | 0x80;
    out
}

/// The UUIDs a phone looks for around `window`, as [`frames_around`].
#[must_use]
pub fn uuids_around(key: &[u8; 32], window: u64) -> Vec<[u8; UUID_LEN]> {
    [window.saturating_sub(1), window, window.saturating_add(1)].into_iter().map(|w| uuid(key, w)).collect()
}

/// `uuid` written the usual way, `xxxxxxxx-xxxx-4xxx-yxxx-xxxxxxxxxxxx`.
#[must_use]
pub fn uuid_string(uuid: &[u8; UUID_LEN]) -> String {
    let hex: String = uuid.iter().map(|b| format!("{b:02x}")).collect();
    format!("{}-{}-{}-{}-{}", &hex[..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..])
}

pub(crate) fn encode_key(key: &[u8; 32]) -> String {
    key.iter().map(|b| format!("{b:02x}")).collect()
}

pub(crate) fn decode_key(hex: &str) -> Option<[u8; 32]> {
    if hex.len() != 64 || !hex.is_ascii() {
        return None;
    }
    let mut key = [0u8; 32];
    for (i, byte) in key.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(key)
}

pub(crate) fn new_key() -> [u8; 32] {
    rand::random()
}

/// Whether a PC should broadcast, from its paired devices as
/// `(kind, capabilities)`: for a phone that asks for it to wake, or one from
/// before rotating beacons that may still rely on it, or when a connected
/// phone judges nearness by it (`for_proximity`, worked out from the
/// sessions by `Shared::proximity_beacon_wanted`). `uuid` is for the UUID
/// form, which only phones offering `beacon.uuid` recognise.
pub(crate) fn wanted<'a>(
    peers: impl IntoIterator<Item = (DeviceKind, &'a std::collections::BTreeSet<String>)>,
    for_proximity: bool,
    uuid: bool,
) -> bool {
    for_proximity
        || peers.into_iter().any(|(kind, caps)| {
            matches!(kind, DeviceKind::Phone | DeviceKind::Tablet)
                && if uuid {
                    caps.contains(WAKE) && caps.contains(crate::proximity::BEACON_UUID_CAP)
                } else {
                    caps.contains(WAKE) || !caps.contains(ROTATING)
                }
        })
}

/// PC side: gives the beacon's secret to `session` if it's a phone that
/// takes it.
pub(crate) async fn send_key(shared: &Arc<Shared>, session: &crate::session::Session) {
    if !shared.offers(&session.peer, ROTATING).unwrap_or(false) {
        return;
    }
    let Ok(key) = shared.beacon_key() else { return };
    if let Ok(env) = Envelope::new(KEY_MSG, &BeaconKey { key: encode_key(&key) }) {
        let _ = session.send(env).await;
    }
}

/// Phone side: keeps the secret `peer` (a PC) sent.
pub(crate) fn receive_key(shared: &Shared, peer: &DeviceId, env: &Envelope) -> Result<()> {
    let body: BeaconKey = env.body()?;
    let Some(key) = decode_key(&body.key) else {
        tracing::debug!(peer = %peer.short(), "ignoring a malformed beacon key");
        return Ok(());
    };
    shared.store.set_peer_beacon_key(peer, &key)?;
    shared.proximity.keys_changed();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn frames_change_every_window_and_depend_on_the_key() {
        let key = [7u8; 32];
        let a = frame(&key, 100);
        assert_eq!(&a[..5], MAGIC);
        assert_eq!(a, frame(&key, 100), "the same window gives the same frame");
        assert_ne!(a, frame(&key, 101));
        assert_ne!(a, frame(&[8u8; 32], 100));
        assert_eq!(window_at(0), window_at(WINDOW_SECS - 1));
        assert_eq!(window_at(WINDOW_SECS), 1);
    }

    #[test]
    fn a_phone_matches_a_window_either_side() {
        let key = [1u8; 32];
        let around = frames_around(&key, 50);
        assert_eq!(around, vec![frame(&key, 49), frame(&key, 50), frame(&key, 51)]);
        assert_eq!(frames_around(&key, 0).len(), 3);
    }

    #[test]
    fn keys_round_trip_and_bad_ones_are_refused() {
        let key = new_key();
        assert_eq!(decode_key(&encode_key(&key)), Some(key));
        assert_ne!(new_key(), key);
        for bad in ["", "00", &"g".repeat(64), &"0".repeat(63), &"0".repeat(65), &"é".repeat(32)] {
            assert_eq!(decode_key(bad), None, "{bad}");
        }
    }

    #[test]
    fn broadcasts_only_for_a_phone_that_wants_it_or_an_older_one() {
        let caps = |list: &[&str]| list.iter().map(|c| (*c).to_owned()).collect::<BTreeSet<_>>();
        let new_off = caps(&[ROTATING]);
        let new_on = caps(&[ROTATING, WAKE]);
        let older = caps(&["clip.write"]);
        let wake = |peers: &[(DeviceKind, &BTreeSet<String>)]| {
            wanted(peers.iter().map(|(k, c)| (*k, *c)), false, false)
        };
        assert!(!wake(&[]), "nothing paired");
        assert!(!wake(&[(DeviceKind::Phone, &new_off)]));
        assert!(wake(&[(DeviceKind::Phone, &new_on)]));
        assert!(wake(&[(DeviceKind::Phone, &new_off), (DeviceKind::Tablet, &new_on)]));
        assert!(wake(&[(DeviceKind::Phone, &older)]), "an older phone may rely on it");
        assert!(
            !wake(&[(DeviceKind::Desktop, &older), (DeviceKind::Laptop, &new_on)]),
            "only phones wake by it"
        );
        // A connected phone judging nearness by it, whatever "Wake" says.
        assert!(wanted([(DeviceKind::Phone, &new_off)], true, false));
        // The UUID form (macOS): only for phones that recognise it.
        let uuid_on = caps(&[ROTATING, WAKE, crate::proximity::BEACON_UUID_CAP]);
        assert!(!wanted([(DeviceKind::Phone, &new_on), (DeviceKind::Phone, &older)], false, true));
        assert!(wanted([(DeviceKind::Phone, &uuid_on)], false, true));
        assert!(wanted([(DeviceKind::Phone, &new_off)], true, true));
    }

    #[test]
    fn the_uuid_form_rotates_carries_the_v4_bits_and_has_no_fixed_part() {
        let key = [9u8; 32];
        let a = uuid(&key, 100);
        assert_eq!(a, uuid(&key, 100));
        assert_ne!(a, uuid(&key, 101));
        assert_ne!(a, uuid(&[8u8; 32], 100));
        for w in 0..64 {
            let u = uuid(&key, w);
            assert_eq!(u[6] >> 4, 4, "version 4");
            assert_eq!(u[8] >> 6, 0b10, "RFC 4122 variant");
        }
        // Apart from those bits, nothing stays the same across windows.
        let firsts: BTreeSet<u8> = (0..64).map(|w| uuid(&key, w)[0]).collect();
        assert!(firsts.len() > 16);
        assert_eq!(uuids_around(&key, 50), vec![uuid(&key, 49), uuid(&key, 50), uuid(&key, 51)]);
        let s = uuid_string(&a);
        assert_eq!(s.len(), 36);
        assert_eq!(&s[14..15], "4");
        // Distinct from the manufacturer-data tag.
        assert_ne!(&a[..8], &frame(&key, 100)[5..]);
    }

    #[test]
    fn a_window_rollover_with_clocks_minutes_apart_still_matches() {
        // The PC's clock runs 4 minutes ahead of the phone's: right at the
        // phone's window boundary, the PC already broadcasts the next window.
        let key = [5u8; 32];
        for phone_secs in
            [WINDOW_SECS * 10 - 1, WINDOW_SECS * 10, WINDOW_SECS * 10 + 1, WINDOW_SECS * 10 + 600]
        {
            for skew in [-240i64, 0, 240] {
                let pc_secs = (phone_secs as i64 + skew) as u64;
                let broadcast = frame(&key, window_at(pc_secs));
                let around = frames_around(&key, window_at(phone_secs));
                assert!(around.contains(&broadcast), "phone {phone_secs} skew {skew}");
                let broadcast = uuid(&key, window_at(pc_secs));
                assert!(uuids_around(&key, window_at(phone_secs)).contains(&broadcast));
            }
        }
    }
}
