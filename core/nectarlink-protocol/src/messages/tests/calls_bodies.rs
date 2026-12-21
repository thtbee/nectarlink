// SPDX-License-Identifier: MPL-2.0

#[cfg(test)]
mod tests {
    use crate::Envelope;
    use crate::messages::*;
    use serde::{Deserialize, Serialize};

    #[test]
    fn calls_are_validated() {
        let call = CallState {
            id: "1".into(),
            state: calls::RINGING.into(),
            incoming: true,
            number: Some("+1 555 0100".into()),
            name: Some("Sam".into()),
            photo: Some(vec![0xff, 0xd8]),
            missed: false,
            since: None,
            controls: None,
            app: None,
            quiet: None,
            silenced: false,
        };
        assert!(call.is_valid());
        let shown = format!("{call:?}");
        assert!(!shown.contains("555") && !shown.contains("Sam"), "{shown}");
        assert!(!CallState { state: "on hold".into(), ..call.clone() }.is_valid());
        assert!(!CallState { id: String::new(), ..call.clone() }.is_valid());
        assert!(!CallState { photo: Some(vec![0; calls::MAX_PHOTO_BYTES + 1]), ..call.clone() }.is_valid());
        // Missing fields take their defaults: incoming, not missed.
        let env = Envelope::new("x", &CallState { number: None, name: None, photo: None, ..call }).unwrap();
        let back: CallState = env.body().unwrap();
        assert!(
            back.incoming
                && !back.missed
                && back.number.is_none()
                && back.app.is_none()
                && back.quiet.is_none()
        );
    }

    #[test]
    fn app_calls_name_their_app() {
        let call = CallState {
            id: "app:1".into(),
            state: calls::RINGING.into(),
            incoming: true,
            number: None,
            name: Some("Sam".into()),
            photo: None,
            missed: false,
            since: None,
            controls: None,
            app: Some("WhatsApp".into()),
            quiet: None,
            silenced: false,
        };
        assert!(call.is_valid());
        let back: CallState = Envelope::new("x", &call).unwrap().body().unwrap();
        assert_eq!(back.app.as_deref(), Some("WhatsApp"));
        assert!(!CallState { app: Some("x".repeat(calls::MAX_TEXT_BYTES + 1)), ..call }.is_valid());
    }

    #[test]
    fn a_call_says_whether_dnd_keeps_it_quiet_and_older_peers_read_it() {
        let call = CallState {
            id: "1".into(),
            state: calls::RINGING.into(),
            incoming: true,
            number: Some("+15550100".into()),
            name: None,
            photo: None,
            missed: false,
            since: None,
            controls: None,
            app: None,
            quiet: None,
            silenced: false,
        };
        // Not said: the same bytes as before `quiet` existed (#1058).
        #[derive(Serialize, Deserialize)]
        struct Before {
            id: String,
            state: String,
            incoming: bool,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            number: Option<String>,
            #[serde(default)]
            missed: bool,
        }
        let before = Before {
            id: call.id.clone(),
            state: call.state.clone(),
            incoming: true,
            number: call.number.clone(),
            missed: false,
        };
        let plain = Envelope::new(types::CALL_STATE, &call).unwrap();
        assert_eq!(plain.to_cbor(), Envelope::new(types::CALL_STATE, &before).unwrap().to_cbor());
        // A 0.1.6 phone's call reads as not saying.
        let from_old: CallState = Envelope::new(types::CALL_STATE, &before).unwrap().body().unwrap();
        assert_eq!(from_old.quiet, None);
        for quiet in [false, true] {
            let said = CallState { quiet: Some(quiet), ..call.clone() };
            assert!(said.is_valid());
            let env = Envelope::new(types::CALL_STATE, &said).unwrap();
            assert_eq!(env.body::<CallState>().unwrap().quiet, Some(quiet));
            // A 0.1.6 PC reads the rest of it.
            let old: Before = env.body().unwrap();
            assert_eq!((old.id, old.number), (call.id.clone(), call.number.clone()));
        }
    }

    #[test]
    fn a_silenced_ring_reaches_new_pcs_and_older_peers_read_the_rest() {
        let call = CallState {
            id: "1".into(),
            state: calls::RINGING.into(),
            incoming: true,
            number: Some("+15550100".into()),
            name: None,
            photo: None,
            missed: false,
            since: None,
            controls: None,
            app: None,
            quiet: Some(false),
            silenced: false,
        };
        // Not silenced: the same bytes as before `silenced` existed.
        #[derive(Serialize, Deserialize)]
        struct Before {
            id: String,
            state: String,
            incoming: bool,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            number: Option<String>,
            #[serde(default)]
            missed: bool,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            quiet: Option<bool>,
        }
        let before = Before {
            id: call.id.clone(),
            state: call.state.clone(),
            incoming: true,
            number: call.number.clone(),
            missed: false,
            quiet: Some(false),
        };
        let ringing = Envelope::new(types::CALL_STATE, &call).unwrap();
        assert_eq!(ringing.to_cbor(), Envelope::new(types::CALL_STATE, &before).unwrap().to_cbor());
        // A phone from before it: still ringing.
        let from_old: CallState = Envelope::new(types::CALL_STATE, &before).unwrap().body().unwrap();
        assert!(!from_old.silenced);
        // Silenced: a new PC reads it, an older one reads the rest and ignores it.
        let silenced = CallState { silenced: true, ..call.clone() };
        assert!(silenced.is_valid());
        let env = Envelope::new(types::CALL_STATE, &silenced).unwrap();
        assert!(env.body::<CallState>().unwrap().silenced);
        let old: Before = env.body().unwrap();
        assert_eq!((old.id, old.state, old.number), (call.id, call.state, call.number));
    }

    #[test]
    fn call_log_dial_and_contacts_round_trip_and_hide_private_fields() {
        let dial = CallDial { number: "+1 555 0100".into(), sim: None };
        assert!(dial.is_valid());
        assert!(!format!("{dial:?}").contains("555"));
        assert!(!CallDial { number: "   ".into(), sim: None }.is_valid());
        assert!(!CallDial { number: "1".repeat(calls::MAX_TEXT_BYTES + 1), sim: None }.is_valid());
        // A SIM to dial on: checked, and absent from older phones' messages.
        assert!(CallDial { number: "555".into(), sim: Some("1".into()) }.is_valid());
        assert!(!CallDial { number: "555".into(), sim: Some(String::new()) }.is_valid());
        assert!(!CallDial { number: "555".into(), sim: Some("a\nb".into()) }.is_valid());
        let app = CallAudioAppStart { package: Some("com.example.chat".into()), call: None };
        let env = Envelope::new(types::CALL_AUDIO_APP_START, &app).unwrap();
        assert_eq!(Envelope::from_cbor(&env.to_cbor()).unwrap().body::<CallAudioAppStart>().unwrap(), app);
        assert!(app.is_valid());
        assert!(CallAudioAppStart { package: None, call: Some("app:1".into()) }.is_valid());
        assert!(!CallAudioAppStart::default().is_valid());
        assert!(!CallAudioAppStart { call: Some("app:1".into()), ..app.clone() }.is_valid());
        assert!(!CallAudioAppStart { package: Some("not a package".into()), call: None }.is_valid());
        let one = CallAudioApp { package: "com.example.chat".into(), name: "Chat".into() };
        assert!(CallAudioApps { apps: vec![one.clone()] }.is_valid());
        assert!(!CallAudioApps { apps: vec![one; calls::MAX_AUDIO_APPS + 1] }.is_valid());
        let start = CallAudioStart { id: "7".into() };
        let env = Envelope::new(types::CALL_AUDIO_START, &start).unwrap();
        assert_eq!(Envelope::from_cbor(&env.to_cbor()).unwrap().body::<CallAudioStart>().unwrap(), start);
        assert!(!CallAudioStart { id: String::new() }.is_valid());
        assert!(!CallAudioStart { id: "1".repeat(calls::MAX_ID_BYTES + 1) }.is_valid());
        // `call.audio.stop`: no body from older devices, a reason from newer phones.
        let plain = Envelope::empty(types::CALL_AUDIO_STOP);
        assert!(!plain.body::<CallAudioStop>().unwrap().lost());
        let lost = CallAudioStop::lost_because(None);
        let env = Envelope::new(types::CALL_AUDIO_STOP, &lost).unwrap();
        let read = Envelope::from_cbor(&env.to_cbor()).unwrap().body::<CallAudioStop>().unwrap();
        assert_eq!(read, lost);
        assert!(read.lost());
        assert_eq!(read.detail(), None);
        assert!(!CallAudioStop { reason: Some("later".into()), detail: None }.lost());
        assert!(!CallAudioStop::default().lost());
        // #1429: why the phone lost it, for the PC's log. On one line and cut to size
        // when sent; refused for the log when it isn't.
        let why = CallAudioStop::lost_because(Some(
            " nothing left to hear the call with:\nREDIRECTED: read error -6 ".into(),
        ));
        assert_eq!(why.detail(), Some("nothing left to hear the call with: REDIRECTED: read error -6"));
        let env = Envelope::new(types::CALL_AUDIO_STOP, &why).unwrap();
        let read = Envelope::from_cbor(&env.to_cbor()).unwrap().body::<CallAudioStop>().unwrap();
        assert_eq!(read, why);
        assert!(read.lost());
        let long = CallAudioStop::lost_because(Some("é".repeat(calls::MAX_AUDIO_STOP_DETAIL_BYTES)));
        let cut = long.detail().unwrap();
        assert!(
            cut.len() <= calls::MAX_AUDIO_STOP_DETAIL_BYTES
                && cut.len() >= calls::MAX_AUDIO_STOP_DETAIL_BYTES - 1
        );
        assert_eq!(CallAudioStop::lost_because(Some(" \n ".into())).detail, None);
        let hostile = CallAudioStop { detail: Some("a\nb".into()), ..CallAudioStop::lost_because(None) };
        assert_eq!(hostile.detail(), None);
        let oversized = CallAudioStop {
            detail: Some("a".repeat(calls::MAX_AUDIO_STOP_DETAIL_BYTES + 1)),
            ..CallAudioStop::lost_because(None)
        };
        assert_eq!(oversized.detail(), None);
        // A PC from before the detail reads the same stop: the detail is skipped.
        #[derive(Debug, serde::Deserialize)]
        struct OlderStop {
            #[serde(default)]
            reason: Option<String>,
        }
        let older = Envelope::from_cbor(&env.to_cbor()).unwrap().body::<OlderStop>().unwrap();
        assert_eq!(older.reason.as_deref(), Some(calls::AUDIO_STOP_LOST));
        let old = Envelope::new(types::CALL_DIAL, &CallDial { number: "555".into(), sim: None }).unwrap();
        assert_eq!(old.body::<CallDial>().unwrap().sim, None);
        let sims = CallSims {
            sims: vec![
                CallSim { id: "1".into(), label: "SIM 1 · Airtel".into() },
                CallSim { id: "2".into(), label: "SIM 2 · Jio".into() },
            ],
            default: Some("2".into()),
        };
        assert!(sims.is_valid());
        let env = Envelope::new(types::CALL_SIMS, &sims).unwrap();
        assert_eq!(env.body::<CallSims>().unwrap(), sims);
        assert!(!CallSims { default: Some("3".into()), ..sims.clone() }.is_valid());
        assert!(
            !CallSims { sims: vec![sims.sims[0].clone(); calls::MAX_SIMS + 1], default: None }.is_valid()
        );

        let entry = CallLogEntry {
            id: "10".into(),
            number: "+15550100".into(),
            name: Some("Ada Lovelace".into()),
            direction: calls::DIR_MISSED.into(),
            date: 1_760_000_000_000,
            duration: 0,
            photo: Some(vec![0xff, 0xd8]),
        };
        assert!(!format!("{entry:?}").contains("555") && !format!("{entry:?}").contains("Ada"));
        let env = Envelope::new(types::CALL_LOG, &CallLog { entries: vec![entry.clone()] }).unwrap();
        let back: CallLog = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back.entries, vec![entry]);

        let contact = Contact {
            id: "42".into(),
            name: "Ada Lovelace".into(),
            numbers: vec![ContactNumber { number: "+15550100".into(), label: Some("mobile".into()) }],
            starred: true,
            photo: Some(vec![0xff, 0xd8]),
        };
        assert!(!format!("{contact:?}").contains("Ada") && !format!("{contact:?}").contains("555"));
        let get = ContactsListGet { query: Some("Ada".into()), offset: 0, limit: 50 };
        assert!(!format!("{get:?}").contains("Ada"));
        let env =
            Envelope::new(types::CONTACTS_LIST, &ContactsList { contacts: vec![contact.clone()] }).unwrap();
        let back: ContactsList = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back.contacts, vec![contact]);
    }

    #[test]
    fn the_call_audio_test_has_its_own_names() {
        // A test never shares a stream op, a message or a capability with a call's sound.
        let ops = [calls::OP_DOWNLINK, calls::OP_UPLINK, calls::OP_TEST_DOWNLINK, calls::OP_TEST_UPLINK];
        assert!(ops.iter().enumerate().all(|(i, a)| ops.iter().skip(i + 1).all(|b| a != b)));
        assert_ne!(calls::AUDIO_TEST, calls::AUDIO);
        assert!(types::CALL_AUDIO_TEST_START.starts_with("call.audio."));
        assert!(types::CALL_AUDIO_TEST_STOP.starts_with("call.audio."));
        assert_ne!(types::CALL_AUDIO_TEST_START, types::CALL_AUDIO_START);
    }
}
