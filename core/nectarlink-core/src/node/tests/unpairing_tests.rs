// SPDX-License-Identifier: MPL-2.0
//! What [`Shared`] keeps for each device goes when that device is unpaired. The lists of what
//! goes are written by hand, so this reads the source: a new field with a device in its type
//! has to be in one of them, or here with the reason why not.

/// Fields that go through a method of theirs, with the call that does it.
const BY_A_CALL: &[(&str, &str)] = &[
    ("call_audio_carried", "self.sound_not_carried("),
    ("call_audio_tests", "self.stop_call_audio_test("),
    ("mirror_sends", "self.end_mirror_sends("),
    ("mirror_stops", "self.stop_showing_all("),
    ("mic_stops", "self.stop_mic("),
    ("outgoing_mirror_sessions", "self.stop_outgoing_mirrors("),
    ("pc_control_sessions", "self.lose_one_time_view("),
    ("pc_mirror_sessions", "self.lose_one_time_view("),
    ("usb_helpers", "crate::elevated_usb::stop_for_peer("),
    ("webcam_stops", "self.stop_webcam("),
];

/// Fields that stay as they are when a device is unpaired, and why.
const STAYS: &[(&str, &str)] = &[
    ("id", "this device's own"),
    ("discovered", "devices nearby that aren't paired"),
    ("incoming_turns", "goes with its guard, once the receiver has stopped"),
    ("incoming_targets", "a receiver that's stopping still cleans up by it; the rest go after a day"),
    ("handshakes", "goes with its guard; one that ends after unpairing is refused"),
    ("call_audio_stops", "goes with its stream, which ends with the connection"),
    ("link_tests", "goes with its guard, when the connection ends"),
    ("pending_photo_fetches", "goes with its guard, when the request ends"),
    ("queue_active_peers", "goes with its guard, when the worker stops"),
    ("queue_going_on", "goes with its guard, when the send is over"),
    ("chat_senders", "goes with its task, which ends without a connection"),
    ("last_clip_suggestion", "about the newest clip, which stays in the history too"),
    ("unlock_prompts", "a PC can unpair by itself, and must not get round the pause that way"),
    ("usb_bridge_ports", "goes with the tunnel; the cable is still in"),
    ("usb_peers", "goes with the tunnel; pairing again over the cable needs it"),
    ("usb_serials", "goes with the tunnel; the cable is still in"),
    ("usb_inbound", "goes with the tunnel; the cable is still in"),
    ("usb_manual_pair", "goes with the tunnel; about pairing over it"),
];

/// Types with a device in them that don't say so by name.
const ALSO_BY_DEVICE: &[&str] = &["MirrorStop", "MirrorRuns"];

/// `source` without its comments and attributes.
fn code(source: &str) -> String {
    let kept = |line: &&str| {
        let line = line.trim_start();
        !line.starts_with("//") && !line.starts_with("#[")
    };
    source.lines().filter(kept).collect::<Vec<_>>().join("\n")
}

/// From `start` to the first `end` after it.
fn part<'a>(code: &'a str, start: &str, end: &str) -> &'a str {
    let from = code.find(start).unwrap_or_else(|| panic!("no {start:?}"));
    let rest = &code[from..];
    &rest[..rest.find(end).unwrap_or_else(|| panic!("no end of {start:?}"))]
}

/// The fields of [`super::Shared`], each with its type.
fn fields(code: &str) -> Vec<(String, String)> {
    let shared = part(code, "pub(crate) struct Shared {", "\n}");
    let inside = shared.split_once('{').unwrap().1.split_whitespace().collect::<Vec<_>>().join(" ");
    let (mut found, mut depth, mut from) = (Vec::new(), 0i32, 0);
    for (at, c) in inside.char_indices() {
        match c {
            '<' | '(' | '[' => depth += 1,
            '>' | ')' | ']' => depth -= 1,
            ',' if depth == 0 => {
                let (name, kind) = inside[from..at].split_once(": ").unwrap();
                found.push((name.split(' ').next_back().unwrap().to_owned(), kind.to_owned()));
                from = at + 1;
            }
            _ => {}
        }
    }
    found
}

/// Whether `code` names the field `field` of `self`.
fn names(code: &str, field: &str) -> bool {
    let field = format!("self.{field}");
    code.match_indices(&field)
        .any(|(at, _)| !code[at + field.len()..].starts_with(|c: char| c.is_alphanumeric() || c == '_'))
}

#[test]
fn whatever_is_kept_for_a_device_goes_when_its_unpaired() {
    let peers = code(include_str!("../shared/peers.rs"));
    let sessions = code(include_str!("../shared/sessions.rs"));
    let end = "\n    }\n";
    let lists = [
        part(&peers, "fn forget_peer(", end),
        part(&sessions, "fn forget_session_state(", end),
        part(&sessions, "fn stop_session_streams(", end),
    ]
    .concat();
    let fields = fields(&code(include_str!("../mod.rs")));
    let of_devices: Vec<&str> = fields
        .iter()
        .filter(|(_, kind)| kind.contains("DeviceId") || ALSO_BY_DEVICE.iter().any(|t| kind.contains(t)))
        .map(|(name, _)| name.as_str())
        .collect();
    assert!(fields.len() > 140 && of_devices.len() > 40, "the fields weren't read: {fields:?}");

    let calls = |field: &str| BY_A_CALL.iter().find(|(name, _)| *name == field).map(|(_, call)| *call);
    let stays = |field: &str| STAYS.iter().any(|(name, _)| *name == field);
    let forgotten: Vec<&str> = of_devices
        .iter()
        .copied()
        .filter(|field| {
            let goes = names(&lists, field) || calls(field).is_some_and(|call| lists.contains(call));
            !(goes || stays(field))
        })
        .collect();
    assert!(
        forgotten.is_empty(),
        "unpairing leaves {forgotten:?}: clear it in `forget_peer`, `forget_session_state` or \
         `stop_session_streams`, or say in this file why it stays"
    );

    // What's listed here is still true.
    for (field, _) in BY_A_CALL.iter().chain(STAYS) {
        assert!(of_devices.contains(field), "{field} isn't a field with a device in it any more");
        assert!(!names(&lists, field), "{field} is cleared by name now: take it off the list here");
        assert!(calls(field).is_none() || !stays(field), "{field} is listed twice");
    }
}
