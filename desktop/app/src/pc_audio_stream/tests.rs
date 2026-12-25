// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::pick_target;
use nectarlink_core::DeviceId;

#[test]
fn sound_never_moves_to_a_phone_that_did_not_ask() {
    let (a, b) = (DeviceId([1; 32]), DeviceId([2; 32]));
    assert_eq!(pick_target(Some(a), &[b, a]), Some(a));
    assert_eq!(pick_target(Some(a), &[b]), None);
    assert_eq!(pick_target(None, &[b, a]), Some(b));
    assert_eq!(pick_target(None, &[]), None);
}

#[test]
fn target_switch_requires_changed_and_currently_online_peer() {
    use super::should_switch_target;
    let (a, b, unknown) = (DeviceId([1; 32]), DeviceId([2; 32]), DeviceId([9; 32]));
    // Newly online phone requesting audio switches even if it wasn't in the initial peer list.
    assert!(should_switch_target(Some(a), Some(b), &[a, b]));
    assert!(should_switch_target(None, Some(b), &[a, b]));
    // Offline or unknown requested target must not displace working playback.
    assert!(!should_switch_target(Some(a), Some(b), &[a]));
    assert!(!should_switch_target(Some(a), Some(unknown), &[a]));
    // Unchanged or cleared target does not trigger a switch.
    assert!(!should_switch_target(Some(a), Some(a), &[a, b]));
    assert!(!should_switch_target(Some(a), None, &[a, b]));
    assert!(!should_switch_target(None, None, &[a, b]));
}

#[test]
fn a_recorder_that_gives_no_sound_hands_over_to_the_next() {
    use super::{RecorderPick, Run};
    let mut pick = RecorderPick::default();
    assert_eq!(pick.current, 0);
    assert_eq!(pick.ran(Run::Failed), None);
    assert_eq!(pick.current, 1);
    // Sound from the second keeps it, and clears the count.
    assert_eq!(pick.ran(Run::Done), None);
    assert_eq!(pick.current, 1);
    assert_eq!(pick.ran(Run::NoPhone), None);
    assert_eq!(pick.current, 1);
    assert_eq!(pick.failed, 0);
}

#[test]
fn with_no_recorder_installed_it_gives_up_and_says_so() {
    use super::{GiveUp, RECORDERS, RecorderPick, Run};
    let mut pick = RecorderPick::default();
    let tries = RecorderPick::TRIES_EACH * RECORDERS.len();
    for _ in 1..tries {
        assert_eq!(pick.ran(Run::Missing), None);
    }
    assert_eq!(pick.ran(Run::Missing), Some(GiveUp::NotInstalled));
}

#[test]
fn recorders_that_start_but_give_nothing_are_given_up_on() {
    use super::{GiveUp, RECORDERS, RecorderPick, Run};
    let mut pick = RecorderPick::default();
    let tries = RecorderPick::TRIES_EACH * RECORDERS.len();
    // parec missing, pw-record starting and ending at once.
    for i in 1..tries {
        assert_eq!(pick.ran(if i % 2 == 1 { Run::Missing } else { Run::Failed }), None);
    }
    assert_eq!(pick.ran(Run::Failed), Some(GiveUp::NoSound));
    // A phone that comes and goes in between never counts.
    let mut pick = RecorderPick::default();
    for _ in 0..10 {
        assert_eq!(pick.ran(Run::NoPhone), None);
    }
    assert_eq!(pick.failed, 0);
}

#[test]
fn subtraction_selection_handles_mixers_shells_and_shared_trees() {
    use super::mixer::select_subtraction_pids;
    use std::collections::HashMap;

    // explorer (100) launches both NectarLink (200 -> child 201) and FxSound (400 -> helper 401).
    let parents = HashMap::from([(200, 100), (201, 200), (400, 100), (401, 400)]);

    // NectarLink ancestor/parent (100), self (200), and child (201) are skipped
    // so process-tree loopback never subtracts NectarLink itself;
    // duplicate PIDs (400) and PID 0 are skipped;
    // nested FxSound helper (401) deduplicates under FxSound (400).
    let selected = select_subtraction_pids(200, &[100, 200, 201, 400, 401, 400, 0], &parents);
    assert_eq!(selected, vec![400]);
}

#[test]
fn quantum_mixer_aligns_late_subtractors_and_prunes_stale_packets() {
    use super::mixer::QuantumMixer;
    use std::collections::HashSet;
    use std::time::{Duration, Instant};

    let mut mixer = QuantumMixer::new();
    let t0 = Instant::now();
    mixer.retain_refs(&HashSet::from([42]));

    // A newly added ref that has emitted no packets yet must not stall main packets.
    mixer.push_main(900_000, vec![0.4, -0.4], t0);
    assert_eq!(mixer.pop_ready(t0), Some(vec![0.4, -0.4]));

    // Early main packet before subtractor 42 starts emitting stale/newer packets:
    // stale packet on ref (850_000 < 1_000_000 - tol) is discarded, and ref packet
    // at 1_100_000 (> q + tol) proves ref started later.
    mixer.push_main(1_000_000, vec![0.5, -0.5], t0);
    mixer.push_ref(42, 850_000, vec![9.0, 9.0], t0);
    mixer.push_ref(42, 1_100_000, vec![0.25, -0.25], t0);
    assert_eq!(mixer.pop_ready(t0), Some(vec![0.5, -0.5]));

    // Matching QPC within half quantum (1_102_000 vs 1_100_000) cancels out subtractor signal.
    mixer.push_main(1_102_000, vec![0.75, -0.75], t0 + Duration::from_millis(10));
    assert_eq!(mixer.pop_ready(t0 + Duration::from_millis(10)), Some(vec![0.5, -0.5]));

    // Once subtractor has emitted packets, a temporary stall waits up to 20ms, then unblocks.
    mixer.push_main(1_200_000, vec![0.3, -0.3], t0 + Duration::from_millis(20));
    assert!(mixer.pop_ready(t0 + Duration::from_millis(25)).is_none());
    assert_eq!(mixer.pop_ready(t0 + Duration::from_millis(45)), Some(vec![0.3, -0.3]));

    // Mismatched ref packet length skips subtraction safely.
    mixer.push_main(1_300_000, vec![0.2, -0.2], t0 + Duration::from_millis(50));
    mixer.push_ref(42, 1_300_000, vec![0.1], t0 + Duration::from_millis(50));
    assert_eq!(mixer.pop_ready(t0 + Duration::from_millis(50)), Some(vec![0.2, -0.2]));
}

#[test]
fn a_silent_main_stream_leaves_a_bounded_queue_of_subtracted_sound() {
    use super::mixer::QuantumMixer;
    use std::{collections::HashSet, time::Instant};

    let mut mixer = QuantumMixer::new();
    let t0 = Instant::now();
    mixer.retain_refs(&HashSet::from([42]));
    for n in 0..10_000u64 {
        mixer.push_ref(42, n * 100_000, vec![0.1, -0.1], t0);
    }
    assert_eq!(mixer.waiting_refs(42), 64);
    // The main stream comes back: the newest subtracted sound still lines up.
    mixer.push_main(9_999 * 100_000, vec![0.5, -0.5], t0);
    assert_eq!(mixer.pop_ready(t0), Some(vec![0.4, -0.4]));
}
