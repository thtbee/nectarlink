// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
use std::{
    io::Write,
    net::Shutdown,
    os::{fd::AsRawFd, unix::net::UnixStream},
    sync::atomic::{AtomicBool, AtomicUsize, Ordering},
    thread,
    time::{Duration, Instant},
};

use nectarlink_protocol::{DeviceId, LinuxUnlockChallenge};
use ring::{
    rand::SystemRandom,
    signature::{ECDSA_P256_SHA256_ASN1_SIGNING, EcdsaKeyPair, KeyPair},
};

use crate::relay::{WaitingLine, read_signature, send_all, verify_signature};

#[test]
fn only_a_signature_over_this_attempt_authenticates() {
    let rng = SystemRandom::new();
    let pkcs8 = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, &rng).unwrap();
    let key = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, pkcs8.as_ref(), &rng).unwrap();
    let challenge =
        LinuxUnlockChallenge { pc: DeviceId([1; 32]), phone: DeviceId([2; 32]), uid: 1000, nonce: [3; 32] };
    let signature = key.sign(&rng, &challenge.signing_bytes()).unwrap();
    let public_key = key.public_key().as_ref();
    assert!(verify_signature(public_key, &challenge, signature.as_ref()));
    assert!(!verify_signature(public_key, &challenge, &[1; 64]));
    let other_attempt = LinuxUnlockChallenge { nonce: [4; 32], ..challenge };
    assert!(!verify_signature(public_key, &other_attempt, signature.as_ref()));
}

#[test]
fn relay_rejects_malformed_messages() {
    for reply in [
        br#"{"version":2,"signature":[1,2]}"#.as_slice(),
        br#"{"version":1,"signature":[1,2]}"#,
        br#"{"version":2,"success":true}"#,
        br#"{"version":2,"signature":[1"#,
    ] {
        let (mut server, mut client) = UnixStream::pair().unwrap();
        server.write_all(reply).unwrap();
        server.shutdown(Shutdown::Write).unwrap();
        let result = read_signature(&mut client, Instant::now() + Duration::from_secs(2));
        if reply == br#"{"version":2,"signature":[1,2]}"# {
            assert_eq!(result.unwrap(), [1, 2]);
        } else {
            assert!(result.is_err());
        }
    }
}

#[test]
fn only_a_start_from_the_relay_begins_an_attempt() {
    let next = |said: &[u8]| {
        let (mut server, client) = UnixStream::pair().unwrap();
        server.write_all(said).unwrap();
        server.shutdown(Shutdown::Write).unwrap();
        let mut line = WaitingLine::over(client);
        [line.next_start().is_ok(), line.next_start().is_ok()]
    };
    let waiting = "{\"version\":2,\"event\":\"waiting\"}\n";
    let start = "{\"version\":2,\"event\":\"start\"}\n";
    assert_eq!(next(format!("{waiting}{start}{start}").as_bytes()), [true, true]);
    // An event of a later NectarLink is no start.
    let later = "{\"version\":2,\"event\":\"near\"}\n";
    assert_eq!(next(format!("{waiting}{later}{start}").as_bytes()), [true, false]);
    for wrong in [
        waiting.to_owned(),
        start.trim_end().to_owned(),
        "{\"version\":2,\"event\":\"replaced\"}\n".to_owned(),
        "{\"version\":3,\"event\":\"start\"}\n".to_owned(),
        "{\"version\":2,\"signature\":[1]}\n".to_owned(),
        format!("{}\n", " ".repeat(5000)),
    ] {
        assert!(!next(wrong.as_bytes())[0], "{wrong:?}");
    }
}

/// The app's word that it holds the line comes at once, or it hangs. Only that has a limit:
/// what follows takes as long as the screen is locked.
#[test]
fn a_relay_that_says_nothing_holds_no_line() {
    let waiting = b"{\"version\":2,\"event\":\"waiting\"}\n";
    let (_server, client) = UnixStream::pair().unwrap();
    let mut line = WaitingLine::over(client);
    let asked = Instant::now();
    let error = line.is_held().unwrap_err();
    assert!(matches!(error.kind(), std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock));
    let took = asked.elapsed();
    assert!((Duration::from_secs(1)..Duration::from_secs(5)).contains(&took), "{took:?}");

    let (mut server, client) = UnixStream::pair().unwrap();
    let mut line = WaitingLine::over(client);
    server.write_all(waiting).unwrap();
    line.is_held().unwrap();
    let phone = thread::spawn(move || {
        thread::sleep(Duration::from_millis(2500));
        server.write_all(b"{\"version\":2,\"event\":\"start\"}\n").unwrap();
    });
    line.next_start().expect("longer than the word may take");
    phone.join().unwrap();

    for other in
        ["{\"version\":2,\"event\":\"replaced\"}\n", "{\"version\":3,\"event\":\"waiting\"}\n", "x\n"]
    {
        let (mut server, client) = UnixStream::pair().unwrap();
        server.write_all(other.as_bytes()).unwrap();
        assert!(WaitingLine::over(client).is_held().is_err(), "{other:?}");
    }
}

#[test]
fn relay_deadline_counts_time_spent_reading_each_fragment() {
    let (mut server, mut client) = UnixStream::pair().unwrap();
    let worker = thread::spawn(move || {
        while server.write_all(b" ").is_ok() {
            thread::sleep(Duration::from_millis(5));
        }
    });
    let deadline = Instant::now() + Duration::from_millis(60);
    let err = read_signature(&mut client, deadline).unwrap_err();
    assert!(matches!(err.kind(), std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock));
    assert!(Instant::now() < deadline + Duration::from_secs(1));
    drop(client);
    worker.join().unwrap();
}

static SIGPIPE_THREAD: AtomicUsize = AtomicUsize::new(0);
static SIGPIPE_RAISED: AtomicBool = AtomicBool::new(false);

extern "C" fn note_sigpipe(_: libc::c_int) {
    if current_thread() == SIGPIPE_THREAD.load(Ordering::SeqCst) {
        SIGPIPE_RAISED.store(true, Ordering::SeqCst);
    }
}

#[allow(unsafe_code)]
fn current_thread() -> usize {
    unsafe { libc::pthread_self() as usize }
}

#[test]
#[allow(unsafe_code)]
fn writing_to_a_relay_that_closed_its_end_returns_an_error_without_sigpipe() {
    // The test harness ignores SIGPIPE, which would hide a raised signal, so note it instead.
    SIGPIPE_THREAD.store(current_thread(), Ordering::SeqCst);
    let mut previous = unsafe { std::mem::zeroed::<libc::sigaction>() };
    unsafe {
        let mut action = std::mem::zeroed::<libc::sigaction>();
        action.sa_sigaction = note_sigpipe as extern "C" fn(libc::c_int) as libc::sighandler_t;
        libc::sigemptyset(&mut action.sa_mask);
        assert_eq!(libc::sigaction(libc::SIGPIPE, &action, &mut previous), 0);
    }

    let (server, client) = UnixStream::pair().unwrap();
    drop(server);
    let error = send_all(&client, &[0; 4096]).unwrap_err();
    let raised_by_send_all = SIGPIPE_RAISED.swap(false, Ordering::SeqCst);

    // A plain write(2) on the same kind of socket does raise it, so the check above is real.
    let (server, client) = UnixStream::pair().unwrap();
    drop(server);
    let plain_write = unsafe { libc::write(client.as_raw_fd(), [0u8; 16].as_ptr().cast(), 16) };
    let raised_by_plain_write = SIGPIPE_RAISED.swap(false, Ordering::SeqCst);

    unsafe { libc::sigaction(libc::SIGPIPE, &previous, std::ptr::null_mut()) };
    assert_eq!(error.kind(), std::io::ErrorKind::BrokenPipe);
    assert!(!raised_by_send_all, "send_all raised SIGPIPE");
    assert_eq!(plain_write, -1);
    assert!(raised_by_plain_write);
}

#[test]
fn send_all_delivers_every_byte_across_short_writes() {
    let (mut server, client) = UnixStream::pair().unwrap();
    client.set_write_timeout(Some(Duration::from_secs(5))).unwrap();
    let payload: Vec<u8> = (0..4 << 20).map(|i: u32| i as u8).collect();
    let reader = thread::spawn(move || {
        let mut received = Vec::new();
        std::io::Read::read_to_end(&mut server, &mut received).unwrap();
        received
    });
    send_all(&client, &payload).unwrap();
    drop(client);
    assert_eq!(reader.join().unwrap(), payload);
}
