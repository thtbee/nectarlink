// SPDX-License-Identifier: MPL-2.0

#[cfg(test)]
mod tests {
    use crate::messages::*;
    use serde::{Deserialize, Serialize};

    #[test]
    fn crash_frames_travel_both_ways_with_0_1_6_devices() {
        // A 0.1.6 device's DiagCrash, as it was.
        #[derive(Debug, PartialEq, Serialize, Deserialize)]
        struct Old {
            sig: String,
            kind: String,
            location: String,
            message: String,
            version: String,
            at: u64,
        }
        let new = DiagCrash {
            sig: "0123456789ab".into(),
            kind: "exception".into(),
            location: "app.nectarlink.android.X.y".into(),
            message: "java.lang.IllegalStateException".into(),
            version: "0.1.7".into(),
            at: 5,
            frames: Some("app.nectarlink.android.X.y:12".into()),
            cause: Some("android.widget.Toast.<init>:3".into()),
            build: Some(10_700),
            memory: Some("max 256 MB, total 256 MB, free 0 MB".into()),
        };
        let wire = crate::Envelope::new(types::DIAG_PART, &new).unwrap().to_cbor();
        let env = crate::Envelope::from_cbor(&wire).unwrap();
        assert_eq!(env.body::<DiagCrash>().unwrap(), new);
        let old: Old = env.body().unwrap();
        assert_eq!(old.location, new.location);
        // And from a 0.1.6 device: the new fields stay empty.
        let from_old = Old {
            sig: new.sig.clone(),
            kind: new.kind.clone(),
            location: new.location.clone(),
            message: new.message.clone(),
            version: "0.1.6".into(),
            at: 5,
        };
        let wire = crate::Envelope::new(types::DIAG_PART, &from_old).unwrap().to_cbor();
        let read: DiagCrash = crate::Envelope::from_cbor(&wire).unwrap().body().unwrap();
        assert_eq!((read.frames, read.cause, read.build, read.memory), (None, None, None, None));
    }

    #[test]
    fn diag_parts_stay_within_limits() {
        let long = "x".repeat(500);
        let part = DiagPart {
            facts: DiagFacts {
                os: long.clone(),
                hardware: vec![long.clone(); 50],
                extra: vec![(long.clone(), long.clone()); 50],
                ..DiagFacts::default()
            },
            checks: vec![("a".into(), "ok".into()); 40],
            health: vec![DiagDay { day: "2026-11-20".into(), counts: vec![] }; 30],
            crashes: vec![
                DiagCrash {
                    frames: Some(long.clone()),
                    cause: Some(long.clone()),
                    memory: Some(long.clone()),
                    ..DiagCrash::default()
                };
                9
            ],
            log: DiagLogState::Asking,
        }
        .sanitized();
        assert!(part.crashes.iter().all(|c| {
            c.frames.as_ref().is_some_and(|f| f.len() == diag::MAX_TEXT)
                && c.cause.as_ref().is_some_and(|f| f.len() == diag::MAX_TEXT)
                && c.memory.as_ref().is_some_and(|f| f.len() == diag::MAX_TEXT)
        }));
        assert_eq!(part.facts.os.chars().count(), diag::MAX_TEXT);
        assert_eq!(part.facts.hardware.len(), diag::MAX_ITEMS);
        assert!(part.facts.extra.iter().all(|(n, v)| n.len() == diag::MAX_TEXT && v.len() == diag::MAX_TEXT));
        assert_eq!(part.checks.len(), diag::MAX_ITEMS);
        assert_eq!(part.health.len(), diag::MAX_DAYS);
        assert_eq!(part.crashes.len(), diag::MAX_CRASHES);

        let log = DiagLog { ask: 7, declined: false, lines: vec!["line\nE forged".into(); 1000] }.sanitized();
        assert!(log.lines.len() <= diag::MAX_LOG_LINES);
        assert!(log.lines.iter().all(|l| !l.contains('\n')));
        assert!(log.lines.iter().map(|l| l.len() + 1).sum::<usize>() <= diag::MAX_LOG_BYTES);
    }

    #[test]
    fn diag_messages_round_trip_and_tolerate_newer_devices() {
        #[derive(Serialize)]
        struct Newer {
            facts: NewerFacts,
            log: &'static str,
            later: u32,
        }
        #[derive(Serialize)]
        struct NewerFacts {
            app_version: &'static str,
            future: u32,
        }
        let env = crate::Envelope::new(
            types::DIAG_PART,
            &Newer { facts: NewerFacts { app_version: "0.1.6", future: 1 }, log: "something_new", later: 2 },
        )
        .unwrap();
        let part: DiagPart = env.body().unwrap();
        assert_eq!(part.facts.app_version, "0.1.6");
        assert_eq!(part.log, DiagLogState::Unknown);
        #[derive(Serialize)]
        struct Empty {}
        let ask: DiagAsk = crate::Envelope::new(types::DIAG_ASK, &Empty {}).unwrap().body().unwrap();
        assert_eq!(ask, DiagAsk { log: false, just_now: false, nonce: 0 });
        let log = DiagLog { ask: 3, declined: true, lines: vec![] };
        let back: DiagLog = crate::Envelope::new(types::DIAG_LOG, &log).unwrap().body().unwrap();
        assert_eq!(back, log);
    }

    #[test]
    fn link_test_messages_are_bounded_and_round_trip() {
        assert!(LinkTestAsk { ms: 2_000 }.is_valid());
        assert!(LinkTestAsk { ms: diag::LINK_TEST_MAX_MS }.is_valid());
        assert!(!LinkTestAsk { ms: 0 }.is_valid());
        assert!(!LinkTestAsk { ms: diag::LINK_TEST_MAX_MS + 1 }.is_valid());
        let ask = LinkTestAsk { ms: 1_500 };
        let back: LinkTestAsk = crate::Envelope::new(types::DIAG_LINK_ASK, &ask)
            .unwrap()
            .expect_body(types::DIAG_LINK_ASK)
            .unwrap();
        assert_eq!(back, ask);
        let done = LinkTestDone { bytes: 42 << 20 };
        let back: LinkTestDone = crate::Envelope::new(types::DIAG_LINK_DONE, &done)
            .unwrap()
            .expect_body(types::DIAG_LINK_DONE)
            .unwrap();
        assert_eq!(back, done);
        let header = StreamHeader { svc: diag::SERVICE.into(), op: diag::OP_SINK.into(), v: diag::VERSION };
        assert_ne!(header.op, diag::OP_SOURCE);
        assert!(diag::LINK_TEST.starts_with("diag."));
    }
}
