// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use nectarlink_core::DeviceId;

use super::*;

const LEFT: DeviceId = DeviceId([1; 32]);
const RIGHT: DeviceId = DeviceId([2; 32]);
const THIRD: DeviceId = DeviceId([3; 32]);

#[test]
fn one_mouse_at_a_time() {
    let owner = MouseOwner::new();
    assert!(owner.let_in(LEFT) && owner.guest() == Some(LEFT));
    assert!(!owner.let_in(THIRD), "the first keeps it");
    assert!(!owner.go_away(), "nor does this one's leave under it");
    assert!(owner.let_in(LEFT), "the same one again");
    owner.let_out(THIRD);
    owner.come_back();
    assert_eq!(owner.guest(), Some(LEFT), "neither of them has a say");
    owner.let_out(LEFT);
    assert!(owner.go_away());
    assert!(!owner.let_in(LEFT));
    assert!(owner.go_away(), "on from one device to the next");
    owner.come_back();
    assert!(owner.let_in(THIRD));
}

/// Two computers beside each other, each pushed at the other's edge at once, a
/// thousand times: never is each one's mouse on the other.
#[test]
fn two_that_reach_for_each_other_never_swap_their_mice() {
    for _ in 0..1000 {
        let (left, right) = (MouseOwner::new(), MouseOwner::new());
        let start = std::sync::Barrier::new(2);
        let reach = |mine: &MouseOwner, me: DeviceId, theirs: &MouseOwner| {
            start.wait();
            mine.go_away() && theirs.let_in(me)
        };
        let (a, b) = std::thread::scope(|s| {
            let a = s.spawn(|| reach(&left, LEFT, &right));
            let b = s.spawn(|| reach(&right, RIGHT, &left));
            (a.join().unwrap(), b.join().unwrap())
        });
        assert!(!(a && b));
    }
}

#[test]
fn the_user_hears_of_a_guest_once_a_visit() {
    let owner = MouseOwner::new();
    assert!(!owner.tell_of_guest());
    for _ in 0..2 {
        assert!(owner.let_in(LEFT));
        assert!(owner.tell_of_guest());
        assert!(owner.let_in(LEFT), "it moves on over there, and comes in anew");
        assert!(!owner.tell_of_guest());
        owner.let_out(LEFT);
    }
    assert!(owner.go_away() && !owner.tell_of_guest());
}

/// This computer's mouse goes to the one whose mouse is here, and to no other.
#[test]
fn the_guests_own_computer_can_be_gone_to() {
    let owner = MouseOwner::new();
    assert!(owner.let_in(LEFT));
    assert!(!owner.go_to(THIRD));
    assert!(owner.go_to(LEFT));
    assert!(!owner.let_in(LEFT) && !owner.let_in(THIRD) && !owner.go_away());
    // It doesn't take it: the guest is still here, and can still go.
    owner.come_back();
    assert_eq!(owner.guest(), Some(LEFT));
    // It does: its mouse goes home first, or after.
    assert!(owner.go_to(LEFT));
    owner.let_out(LEFT);
    assert_eq!(owner.guest(), None);
    assert!(!owner.let_in(THIRD), "this one's is away");
    owner.come_back();
    assert!(owner.let_in(THIRD));
}
