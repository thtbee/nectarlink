// SPDX-License-Identifier: MPL-2.0

use super::*;

#[test]
fn lan_sightings_are_bounded_and_the_oldest_goes_first() {
    let start = std::time::Instant::now();
    let mut seen: HashMap<DeviceId, std::time::Instant> = HashMap::new();
    let id = |n: usize| {
        let mut bytes = [0u8; 32];
        bytes[..8].copy_from_slice(&(n as u64).to_le_bytes());
        DeviceId(bytes)
    };
    for n in 0..MAX_LAN_SIGHTINGS {
        remember_sighting(&mut seen, id(n), start + Duration::from_secs(n as u64 + 1), |at| *at);
    }
    // Heard again: kept, and now the newest.
    remember_sighting(&mut seen, id(0), start + Duration::from_secs(10_000), |at| *at);
    assert_eq!(seen.len(), MAX_LAN_SIGHTINGS);
    // Someone new: the one heard from longest ago makes room.
    remember_sighting(&mut seen, id(MAX_LAN_SIGHTINGS), start + Duration::from_secs(10_001), |at| *at);
    assert_eq!(seen.len(), MAX_LAN_SIGHTINGS);
    assert!(seen.contains_key(&id(0)), "heard again recently");
    assert!(!seen.contains_key(&id(1)), "the oldest went");
    assert!(seen.contains_key(&id(MAX_LAN_SIGHTINGS)));
}
