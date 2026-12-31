// SPDX-License-Identifier: MPL-2.0

use crate::Envelope;
use crate::messages::*;

#[test]
fn secure_desktop_messages_round_trip_and_validate() {
    let hello = SdHostHello {
        session_id: [0x33; 16],
        width: 1920,
        height: 1080,
        host_key: [0x11; 32],
        nonce_h: [0x44; 32],
        eph_pk_h: [0x55; 32],
        sig_h: [0x66; 64],
    };
    assert!(hello.is_valid());
    let back: SdHostHello =
        Envelope::new(types::SD_HELLO, &hello).unwrap().expect_body(types::SD_HELLO).unwrap();
    assert_eq!(back, hello);
    assert!(!SdHostHello { width: 0, ..hello }.is_valid());
    assert!(!SdHostHello { height: 16_385, ..hello }.is_valid());
    // Keys and nonces stay out of logs.
    assert!(!format!("{hello:?}").contains("17"));

    let join = SdPhoneHello {
        session_id: [0x33; 16],
        phone_key: [0x77; 32],
        nonce_p: [0x88; 32],
        eph_pk_p: [0x99; 32],
        max_size: secure_desktop::DEFAULT_FRAME_SIDE,
        sig_p: [0xAA; 64],
    };
    assert!(join.is_valid());
    let back: SdPhoneHello =
        Envelope::new(types::SD_JOIN, &join).unwrap().expect_body(types::SD_JOIN).unwrap();
    assert_eq!(back, join);
    assert!(!SdPhoneHello { max_size: 100, ..join }.is_valid());
    assert!(!SdPhoneHello { max_size: 0, ..join }.is_valid());

    let pkt = SdPacket { session_id: [0x33; 16], seq: 1, ciphertext: vec![0xBB; 32] };
    assert!(pkt.is_valid());
    let back: SdPacket =
        Envelope::new(types::SD_PACKET, &pkt).unwrap().expect_body(types::SD_PACKET).unwrap();
    assert_eq!(back, pkt);
    assert!(!SdPacket { seq: 0, ..pkt.clone() }.is_valid());
    assert!(!SdPacket { ciphertext: vec![0; 15], ..pkt.clone() }.is_valid());
    assert!(!SdPacket { ciphertext: vec![0; secure_desktop::MAX_CIPHERTEXT_BYTES + 1], ..pkt }.is_valid());

    let end = SdEnd { session_id: [0x33; 16], reason: secure_desktop::REASON_DESKTOP_CLOSED.into() };
    assert!(end.is_valid());
    let back: SdEnd = Envelope::new(types::SD_END, &end).unwrap().expect_body(types::SD_END).unwrap();
    assert_eq!(back, end);
    assert!(!SdEnd { session_id: [0; 16], reason: "bad\nline".into() }.is_valid());
    assert!(!SdEnd { session_id: [0; 16], reason: "x".repeat(65) }.is_valid());

    let tiny_jpeg =
        vec![0xFF, 0xD8, 0xFF, 0xC0, 0x00, 0x0B, 8, 0x00, 0x64, 0x00, 0xC8, 1, 1, 0x11, 0, 0xFF, 0xD9];
    let frame = SdHostPayload::Frame { width: 200, height: 100, jpeg: tiny_jpeg };
    assert!(frame.is_valid());
    assert!(!format!("{frame:?}").contains("255, 216"));
    assert_eq!(SdHostPayload::from_cbor(&frame.to_cbor()).unwrap(), frame);
    assert_eq!(SdHostPayload::from_cbor(&SdHostPayload::Tick.to_cbor()).unwrap(), SdHostPayload::Tick);
    assert!(!SdHostPayload::Frame { width: 1, height: 1, jpeg: vec![1, 2, 3] }.is_valid());

    let input = SdPhonePayload::Input { input: SdInput::Key { key: "enter".into() }, ack: 7 };
    assert!(input.is_valid());
    assert_eq!(SdPhonePayload::from_cbor(&input.to_cbor()).unwrap(), input);
    assert!(!SdPhonePayload::Input { input: SdInput::Key { key: "enter".into() }, ack: 0 }.is_valid());
    assert!(SdPhonePayload::Grant { frame_seq: 3 }.is_valid());
    assert!(!SdPhonePayload::Grant { frame_seq: 0 }.is_valid());
    assert!(!SdPhonePayload::Ping { ack: 0 }.is_valid());
}

#[test]
fn secure_desktop_input_is_only_what_a_consent_prompt_needs() {
    for key in ["tab", "enter", "escape", "space", "left", "right", "up", "down"] {
        assert!(SdInput::Key { key: key.into() }.is_valid(), "{key}");
    }
    // No Win, no letters (Alt+Y would need a chord anyway), no function keys,
    // no shortcuts, nothing that could reach the lock or Ctrl+Alt+Del screens.
    for key in ["win", "y", "n", "a", "1", "f4", "delete", "backspace", "lock", "task_view", "copy", ""] {
        assert!(!SdInput::Key { key: key.into() }.is_valid(), "{key}");
    }
    assert!(SdInput::MoveAbs { x: 0.5, y: 0.5 }.is_valid());
    assert!(!SdInput::MoveAbs { x: 1.5, y: 0.5 }.is_valid());
    assert!(!SdInput::MoveAbs { x: f32::NAN, y: 0.5 }.is_valid());
    assert!(!SdInput::MoveRel { dx: f32::INFINITY, dy: 0.0 }.is_valid());
    assert!(!SdInput::Scroll { dx: 0.0, dy: 10_000.0 }.is_valid());
    assert!(SdInput::Button { button: MouseButton::Left, action: ButtonAction::Click }.is_valid());
    assert!(SdInput::Tap { x: 0.5, y: 0.5, button: MouseButton::Left }.is_valid());
    assert!(!SdInput::Tap { x: -0.1, y: 0.5, button: MouseButton::Left }.is_valid());
    assert!(SdInput::ScrollAt { x: 0.5, y: 0.5, dx: 0.0, dy: 3.0 }.is_valid());
    assert!(!SdInput::ScrollAt { x: 0.5, y: 0.5, dx: 0.0, dy: 10_000.0 }.is_valid());
}

#[test]
fn secure_desktop_enrollment_messages_round_trip() {
    let start = SdEnrollStart { session: [1; 16], host_key: [2; 32] };
    let back: SdEnrollStart =
        Envelope::new(types::SD_ENROLL_START, &start).unwrap().expect_body(types::SD_ENROLL_START).unwrap();
    assert_eq!(back, start);
    let phone = SdEnrollPhone { session: [1; 16], phone_key: [3; 32], share: [4; 32] };
    let back: SdEnrollPhone =
        Envelope::new(types::SD_ENROLL_PHONE, &phone).unwrap().expect_body(types::SD_ENROLL_PHONE).unwrap();
    assert_eq!(back, phone);
    let host = SdEnrollHost { session: [1; 16], share: [5; 32], confirm: [6; 32], sig: [7; 64] };
    let back: SdEnrollHost =
        Envelope::new(types::SD_ENROLL_HOST, &host).unwrap().expect_body(types::SD_ENROLL_HOST).unwrap();
    assert_eq!(back, host);
    let done = SdEnrollDone { session: [1; 16], confirm: [8; 32], sig: [9; 64] };
    let back: SdEnrollDone =
        Envelope::new(types::SD_ENROLL_DONE, &done).unwrap().expect_body(types::SD_ENROLL_DONE).unwrap();
    assert_eq!(back, done);
    let end = SdEnrollEnd { session: [1; 16], reason: secure_desktop::REASON_CODE_MISMATCH.into() };
    assert!(end.is_valid());
    let back: SdEnrollEnd =
        Envelope::new(types::SD_ENROLL_END, &end).unwrap().expect_body(types::SD_ENROLL_END).unwrap();
    assert_eq!(back, end);
    assert!(!SdEnrollEnd { session: [1; 16], reason: "a\u{7}b".into() }.is_valid());
}
