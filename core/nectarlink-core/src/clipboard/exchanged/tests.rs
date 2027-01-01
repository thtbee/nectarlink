// SPDX-License-Identifier: MPL-2.0

use super::*;
use crate::clipboard::picture::tests::{A_MINUTE_LATER, AS_JPEG, COPIED};

const PC: DeviceId = DeviceId([1; 32]);
const PHONE: DeviceId = DeviceId([2; 32]);
const MAC: DeviceId = DeviceId([3; 32]);

fn copied(bytes: &[u8]) -> Copied {
    Copied { file: blake3::hash(bytes), picture: Picture::read(bytes).map(Arc::new) }
}

fn secs(seconds: u64) -> Duration {
    Duration::from_secs(seconds)
}

#[test]
fn a_received_picture_isnt_sent_on_to_anyone() {
    let (mut memory, start) = (Memory::default(), Instant::now());
    memory.received(&copied(COPIED), MAC, start);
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
    memory.has_text(PC);
    assert!(memory.send(&copied(COPIED), PC, true, start + secs(20)).is_some(), "after text");
    assert!(memory.send(&copied(COPIED), PC, true, start + secs(40)).is_none(), "it's still there");
    // Another app is quicker than that, and only what went to the same device counts.
    memory.has_text(PHONE);
    assert!(memory.send(&copied(AS_JPEG), PC, true, start + secs(50)).is_none());
    memory.has_text(PC);
    assert!(memory.send(&copied(AS_JPEG), PC, true, start + secs(52)).is_none());

    // A received one too.
    memory.received(&copied(COPIED), PHONE, start + secs(60));
    assert!(memory.send(&copied(COPIED), PC, true, start + secs(80)).is_none(), "nothing went since");
    memory.has_text(PC);
    assert!(memory.send(&copied(COPIED), PC, true, start + secs(100)).is_some());
}

/// Something came from the device the picture had gone to: it has that now.
#[test]
fn a_picture_goes_again_after_something_came_from_the_device() {
    let start = Instant::now();
    for by_text in [true, false] {
        let mut memory = Memory::default();
        assert!(memory.send(&copied(COPIED), PHONE, true, start).is_some());
        assert!(memory.send(&copied(COPIED), MAC, true, start).is_some());
        if by_text {
            memory.has_text(PHONE);
        } else {
            memory.received(&copied(A_MINUTE_LATER), PHONE, start + secs(5));
        }
        // The Mac still has it, as far as is known, and its turn comes first.
        assert!(memory.send(&copied(COPIED), MAC, true, start + secs(12)).is_none());
        assert!(memory.send(&copied(COPIED), PHONE, true, start + secs(12)).is_some(), "text: {by_text}");
        assert!(memory.send(&copied(AS_JPEG), PHONE, true, start + secs(18)).is_none(), "it's there again");
    }
}

/// What came from one device doesn't undo that text went to another.
#[test]
fn a_picture_that_came_leaves_what_is_known_of_the_others() {
    let (mut memory, start) = (Memory::default(), Instant::now());
    assert!(memory.send(&copied(COPIED), MAC, true, start).is_some());
    memory.has_text(MAC);
    memory.received(&copied(A_MINUTE_LATER), PHONE, start + secs(5));
    assert!(memory.send(&copied(COPIED), MAC, true, start + secs(12)).is_some(), "text or the other picture");
    // The one that came may be on the Mac too.
    assert!(memory.send(&copied(A_MINUTE_LATER), PC, true, start + secs(12)).is_none());
}

/// A picture that came from the phone, then text to the phone, then the picture again.
#[test]
fn a_device_that_doesnt_get_a_picture_doesnt_keep_it_from_another() {
    let start = Instant::now();
    for order in [[MAC, PHONE], [PHONE, MAC]] {
        let mut memory = Memory::default();
        memory.received(&copied(COPIED), PHONE, start);
        memory.has_text(PHONE);
        // Too soon for either, and that puts neither off for the other.
        for peer in order {
            assert!(memory.send(&copied(COPIED), peer, true, start + secs(3)).is_none());
        }
        for peer in order {
            let went = memory.send(&copied(COPIED), peer, true, start + secs(20)).is_some();
            assert_eq!(went, peer == PHONE, "{order:?}");
        }
    }
}

/// An app here puts a picture back every 7 seconds, the phone sends it back each time it
/// gets it, and its user copies text there in between.
#[test]
fn text_from_a_device_doesnt_keep_a_loop_going() {
    let (mut memory, start) = (Memory::default(), Instant::now());
    memory.received(&copied(COPIED), PHONE, start);
    let mut went = 0;
    for round in 1..100u64 {
        memory.has_text(PHONE);
        if memory.send(&copied(AS_JPEG), PHONE, true, start + secs(round * 7)).is_some() {
            went += 1;
            memory.received(&copied(COPIED), PHONE, start + secs(round * 7 + 1));
        }
    }
    assert_eq!(went, 2);
}

/// Three devices paired with each other. On each, an app puts a picture that came back on
/// the clipboard `delay` seconds later, in another format. The user copies a picture on
/// the first, another on the second and, with `texts`, text on the third every 9 seconds.
/// Gives how many times a picture was sent in half an hour.
fn sent_between_three(delay: u64, texts: bool) -> usize {
    const END: u64 = 30 * 60;
    let devices = [PC, MAC, PHONE];
    let start = Instant::now();
    let mut memories = devices.map(|_| Memory::default());
    // The first and the second picture, as copied and as the app has it.
    let files = [[copied(COPIED), copied(AS_JPEG)], [copied(A_MINUTE_LATER), copied(A_MINUTE_LATER)]];
    // The device, the picture, and whether the app put it there, by the second.
    let mut copies = vec![Vec::<(usize, usize, bool)>::new(); (END + delay + 1) as usize];
    copies[0].push((0, 0, false));
    copies[2].push((1, 1, false));
    let mut sent = 0;
    for second in 0..END {
        let now = start + secs(second);
        if texts && second % 9 == 5 {
            for other in [0, 1] {
                memories[2].has_text(devices[other]);
                memories[other].has_text(PHONE);
            }
        }
        for (from, picture, by_app) in std::mem::take(&mut copies[second as usize]) {
            let file = &files[picture][usize::from(by_app)];
            for to in (0..devices.len()).filter(|to| *to != from) {
                if memories[from].send(file, devices[to], true, now).is_some() {
                    sent += 1;
                    memories[to].received(file, devices[from], now);
                    copies[(second + delay) as usize].push((to, picture, true));
                }
            }
        }
    }
    sent
}

#[test]
fn apps_on_three_devices_dont_start_a_loop() {
    for texts in [false, true] {
        for delay in 1..5 {
            assert_eq!(sent_between_three(delay, texts), 4, "each picture to two, {delay} s, {texts}");
        }
        // Slower ones pass for the user at first, and come to an end: one that went on
        // would send at least 180 times.
        for delay in [6, 10] {
            let sent = sent_between_three(delay, texts);
            assert!(sent < 150, "{sent} times, {delay} s, {texts}");
        }
    }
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
    let note = memory.send(&copied(COPIED), PC, true, start).expect("sent");
    memory.not_sent(note);
    let first = memory.send(&copied(COPIED), PC, true, start + secs(1)).expect("tried again");
    assert!(first.sent_before.is_none());
    // A later try that fails doesn't undo the one that arrived.
    let again = memory.send(&copied(COPIED), PC, false, start + secs(2)).expect("sent by hand");
    assert_eq!(again.id, first.id);
    memory.not_sent(again);
    assert!(memory.send(&copied(COPIED), PC, true, start + secs(3)).is_none());
}

#[test]
fn an_earlier_try_that_fails_doesnt_undo_a_newer_one_that_arrived() {
    let (mut memory, start) = (Memory::default(), Instant::now());
    let first = memory.send(&copied(COPIED), PC, true, start).expect("sent");
    let second = memory.send(&copied(COPIED), PC, false, start + secs(1)).expect("sent by hand");
    assert_eq!(second.id, first.id);
    memory.not_sent(first);
    assert!(memory.send(&copied(COPIED), PC, true, start + secs(2)).is_none());
}

/// Another picture that didn't arrive leaves the first where it is.
#[test]
fn a_picture_that_didnt_arrive_replaces_nothing() {
    let (mut memory, start) = (Memory::default(), Instant::now());
    assert!(memory.send(&copied(COPIED), PC, true, start).is_some());
    let other = memory.send(&copied(A_MINUTE_LATER), PC, true, start + secs(1)).expect("sent");
    memory.not_sent(other);
    assert!(memory.send(&copied(COPIED), PC, true, start + secs(10)).is_none(), "it's still there");
    // Text that came meanwhile counts.
    let other = memory.send(&copied(A_MINUTE_LATER), PC, true, start + secs(11)).expect("sent");
    memory.has_text(PC);
    memory.not_sent(other);
    assert!(memory.send(&copied(COPIED), PC, true, start + secs(20)).is_some());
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
    memory.received(&copied(COPIED), PHONE, start + secs(2) + FORGET);
    assert_eq!(memory.pictures.len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_picture_waits_for_the_one_that_is_arriving() {
    let exchanged = Arc::new(Exchanged::default());
    exchanged.received(PHONE, Arc::new(COPIED.to_vec()), ()).await;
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
