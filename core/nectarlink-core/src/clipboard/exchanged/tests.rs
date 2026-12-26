// SPDX-License-Identifier: MPL-2.0

use super::*;
use crate::clipboard::picture::tests::{A_MINUTE_LATER, AS_JPEG, COPIED};

const PC: DeviceId = DeviceId([1; 32]);
const PHONE: DeviceId = DeviceId([2; 32]);

fn copied(bytes: &[u8]) -> Copied {
    Copied { file: blake3::hash(bytes), picture: Picture::read(bytes).map(Arc::new) }
}

fn secs(seconds: u64) -> Duration {
    Duration::from_secs(seconds)
}

#[test]
fn a_received_picture_isnt_sent_on_to_anyone() {
    let (mut memory, start) = (Memory::default(), Instant::now());
    memory.received(&copied(COPIED), start);
    for peer in [PC, PHONE] {
        assert!(memory.send(&copied(COPIED), peer, true, start + secs(1)).is_none());
        assert!(memory.send(&copied(AS_JPEG), peer, true, start + secs(60)).is_none(), "as a JPEG");
    }
    // Another picture goes, however alike.
    assert!(memory.send(&copied(A_MINUTE_LATER), PC, true, start + secs(61)).is_some());
    // The user can always send it, and copy it again once it's a while ago.
    assert!(memory.send(&copied(COPIED), PC, false, start + secs(61)).is_some());
    assert!(memory.send(&copied(COPIED), PHONE, true, start + secs(60) + RECEIVED_QUIET).is_some());
}

#[test]
fn one_copy_goes_to_each_device_once() {
    let (mut memory, start) = (Memory::default(), Instant::now());
    assert!(memory.send(&copied(COPIED), PC, true, start).is_some());
    assert!(memory.send(&copied(COPIED), PHONE, true, start).is_some());
    for peer in [PC, PHONE] {
        assert!(memory.send(&copied(AS_JPEG), peer, true, start + secs(5)).is_none());
    }
    // Copied again a bit later.
    assert!(memory.send(&copied(COPIED), PC, true, start + secs(5) + SENT_QUIET).is_some());
}

/// Copied, then something else, then the first again: the other device has to get it.
#[test]
fn a_picture_goes_again_after_something_else_did() {
    let (mut memory, start) = (Memory::default(), Instant::now());
    assert!(memory.send(&copied(COPIED), PC, true, start).is_some());
    assert!(memory.send(&copied(A_MINUTE_LATER), PC, true, start + secs(4)).is_some());
    assert!(memory.send(&copied(COPIED), PC, true, start + secs(8)).is_some(), "after a picture");
    memory.sent_text(PC);
    assert!(memory.send(&copied(COPIED), PC, true, start + secs(20)).is_some(), "after text");
    assert!(memory.send(&copied(COPIED), PC, true, start + secs(40)).is_none(), "it's still there");
    // Another app is quicker than that, and only what went to the same device counts.
    memory.sent_text(PHONE);
    assert!(memory.send(&copied(AS_JPEG), PC, true, start + secs(50)).is_none());
    memory.sent_text(PC);
    assert!(memory.send(&copied(AS_JPEG), PC, true, start + secs(52)).is_none());

    // A received one too.
    memory.received(&copied(COPIED), start + secs(60));
    assert!(memory.send(&copied(COPIED), PC, true, start + secs(80)).is_none(), "nothing went since");
    memory.sent_text(PC);
    assert!(memory.send(&copied(COPIED), PC, true, start + secs(100)).is_some());
}

/// Two pictures that other apps put back by turns.
#[test]
fn two_loops_at_once_come_to_an_end() {
    let (mut memory, start) = (Memory::default(), Instant::now());
    let went = (0..200u64)
        .filter(|round| {
            let file = if round % 2 == 0 { COPIED } else { A_MINUTE_LATER };
            memory.send(&copied(file), PHONE, true, start + secs(round * 5)).is_some()
        })
        .count();
    assert!((2..=8).contains(&went), "{went}");
}

#[test]
fn a_slow_loop_comes_to_an_end() {
    let (mut memory, start) = (Memory::default(), Instant::now());
    // The picture comes back 40 s after each time it went.
    let went = (0..100)
        .take_while(|round| memory.send(&copied(COPIED), PHONE, true, start + secs(round * 40)).is_some())
        .count();
    assert_eq!(went, 2);
}

#[test]
fn a_picture_that_didnt_arrive_can_go_again() {
    let (mut memory, start) = (Memory::default(), Instant::now());
    let (id, before) = memory.send(&copied(COPIED), PC, true, start).expect("sent");
    memory.not_sent(id, PC, before);
    let (id, before) = memory.send(&copied(COPIED), PC, true, start + secs(1)).expect("tried again");
    assert!(before.is_none());
    // A later try that fails doesn't undo the one that arrived.
    let (again, before) = memory.send(&copied(COPIED), PC, false, start + secs(2)).expect("sent by hand");
    assert_eq!(again, id);
    memory.not_sent(again, PC, before);
    assert!(memory.send(&copied(COPIED), PC, true, start + secs(3)).is_none());
}

#[test]
fn only_the_last_pictures_are_remembered_and_only_for_a_while() {
    let (mut memory, start) = (Memory::default(), Instant::now());
    // Not pictures anything can read: known by their bytes.
    for n in 0..=MAX_PICTURES as u8 {
        assert!(memory.send(&copied(&[n]), PC, true, start).is_some());
    }
    assert_eq!(memory.pictures.len(), MAX_PICTURES);
    assert!(memory.send(&copied(&[1]), PC, true, start + secs(1)).is_none());
    assert!(memory.send(&copied(&[0]), PC, true, start + secs(1)).is_some(), "the oldest made room");
    memory.received(&copied(COPIED), start + secs(2) + FORGET);
    assert_eq!(memory.pictures.len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_picture_waits_for_the_one_that_is_arriving() {
    let exchanged = Arc::new(Exchanged::default());
    exchanged.received(Arc::new(COPIED.to_vec())).await;
    // At once, while the received one may still be looked at.
    assert!(exchanged.sending(PC, Arc::new(AS_JPEG.to_vec()), true).await.is_none());
    exchanged.clear();
    let sending =
        exchanged.sending(PC, Arc::new(COPIED.to_vec()), true).await.expect("forgotten, so it goes");
    drop(sending);
    let sending = exchanged.sending(PC, Arc::new(COPIED.to_vec()), true).await.expect("it didn't arrive");
    sending.done();
    assert!(exchanged.sending(PC, Arc::new(COPIED.to_vec()), true).await.is_none());
}
