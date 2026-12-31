// SPDX-License-Identifier: MPL-2.0

#[cfg(test)]
mod tests {
    use crate::Envelope;
    use crate::messages::*;
    use serde::{Deserialize, Serialize};

    #[test]
    fn backup_rows_and_pages_are_bounded() {
        let cols = |pairs: &[(&str, &str)]| -> BackupColumns {
            pairs.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect()
        };
        let row = BackupRow {
            id: 7,
            cols: cols(&[("address", "+15550100"), ("body", "hi"), ("date", "1700000000000")]),
            addrs: vec![cols(&[("address", "+15550100"), ("type", "137")])],
            parts: vec![BackupPartRow { id: 3, cols: cols(&[("ct", "image/jpeg")]) }],
        };
        assert!(row.is_valid());
        let env = crate::Envelope::new(types::BACKUP_LIST, &BackupList { rows: vec![row.clone()] }).unwrap();
        let back = crate::Envelope::from_cbor(&env.to_cbor()).unwrap();
        assert_eq!(back.expect_body::<BackupList>(types::BACKUP_LIST).unwrap().rows, vec![row.clone()]);
        // Texts don't carry addresses or parts on the wire.
        let text = BackupRow { addrs: Vec::new(), parts: Vec::new(), ..row.clone() };
        let wire =
            crate::Envelope::new(types::BACKUP_LIST, &BackupList { rows: vec![text] }).unwrap().to_cbor();
        assert!(!wire.windows(5).any(|w| w == b"addrs") && !wire.windows(5).any(|w| w == b"parts"));

        assert!(!BackupRow { id: 0, ..row.clone() }.is_valid());
        assert!(!BackupRow { cols: cols(&[("", "x")]), ..row.clone() }.is_valid());
        assert!(!BackupRow { cols: cols(&[("a\nb", "x")]), ..row.clone() }.is_valid());
        let long = "x".repeat(backup::MAX_VALUE_BYTES + 1);
        assert!(!BackupRow { cols: cols(&[("body", &long)]), ..row.clone() }.is_valid());
        let many: BackupColumns =
            (0..=backup::MAX_COLUMNS).map(|i| (format!("c{i}"), String::new())).collect();
        assert!(!BackupRow { cols: many, ..row.clone() }.is_valid());
        assert!(
            !BackupRow { parts: vec![BackupPartRow { id: -1, cols: BackupColumns::new() }], ..row }
                .is_valid()
        );

        assert!(BackupListGet { set: BackupSet::Calls, after: 0, limit: 500 }.is_valid());
        assert!(!BackupListGet { set: BackupSet::Calls, after: 0, limit: 501 }.is_valid());
        assert!(!BackupListGet { set: BackupSet::Sms, after: 0, limit: 0 }.is_valid());
        assert!(!BackupListGet { set: BackupSet::Mms, after: -1, limit: 10 }.is_valid());
        assert!(BackupPartGet { id: 1, offset: 0 }.is_valid());
        assert!(!BackupPartGet { id: 0, offset: 0 }.is_valid());
        assert!(BackupPartData { size: 10, data: vec![0; 10] }.is_valid());
        assert!(!BackupPartData { size: 10, data: vec![0; backup::MAX_CHUNK + 1] }.is_valid());
        assert!(!BackupPartData { size: backup::MAX_PART_BYTES + 1, data: Vec::new() }.is_valid());

        // The set travels as a short word, and an older body without `after` starts at the beginning.
        let get = crate::Envelope::new(
            types::BACKUP_LIST,
            &BackupListGet { set: BackupSet::Mms, after: 0, limit: 5 },
        );
        let wire = get.unwrap().to_cbor();
        assert!(wire.windows(3).any(|w| w == b"mms"));
        #[derive(Serialize)]
        struct Bare {
            set: BackupSet,
            limit: u32,
        }
        let bare = crate::Envelope::new(types::BACKUP_LIST, &Bare { set: BackupSet::Sms, limit: 3 }).unwrap();
        let read: BackupListGet = bare.body().unwrap();
        assert_eq!(read, BackupListGet { set: BackupSet::Sms, after: 0, limit: 3 });
    }

    #[test]
    fn marking_read_names_a_conversation_by_its_number_alone() {
        let mark = |thread: &str| SmsMarkRead { thread: thread.into() };
        assert!(mark("128").is_valid());
        assert!(mark("123456789012345678").is_valid());
        for bad in ["", "12a", "-1", "1 OR 1=1", "1;reboot", "1234567890123456789", "١٢٣"] {
            assert!(!mark(bad).is_valid(), "{bad:?}");
        }
    }

    #[test]
    fn marking_unread_and_deleting_name_numbers_alone() {
        let unread = |thread: &str, message: Option<&str>| SmsMarkUnread {
            thread: thread.into(),
            message: message.map(Into::into),
        };
        assert!(unread("128", None).is_valid());
        assert!(unread("128", Some("sms:77")).is_valid());
        assert!(unread("128", Some("mms:77")).is_valid());
        for bad in [
            "",
            "77",
            "7 OR 1=1",
            "mms:",
            "mms:x",
            "sms:7 OR 1=1",
            "-1",
            "sms:7;reboot",
            "mms:1234567890123456789",
            "mms:mms:7",
        ] {
            assert!(!unread("128", Some(bad)).is_valid(), "{bad:?}");
        }
        assert!(!unread("1 OR 1=1", None).is_valid());

        let delete = |thread: &str, messages: &[&str]| SmsDelete {
            thread: thread.into(),
            messages: messages.iter().map(|m| m.to_string()).collect(),
            before: None,
        };
        assert!(delete("128", &["sms:1", "mms:2"]).is_valid());
        assert!(!delete("1;2", &["sms:1"]).is_valid());
        assert!(!delete("128", &["sms:1", "mms:2) OR (1=1"]).is_valid());
        assert!(!delete("128", &["1"]).is_valid());
        let many: Vec<String> = (1..=sms::MAX_DELETE + 1).map(|n| format!("sms:{n}")).collect();
        assert!(!SmsDelete { thread: "128".into(), messages: many.clone(), before: None }.is_valid());
        assert!(
            SmsDelete { thread: "128".into(), messages: many[..sms::MAX_DELETE].to_vec(), before: None }
                .is_valid()
        );
        // A whole conversation needs its bound: there is no unbounded delete.
        let bounded = |before| SmsDelete { thread: "128".into(), messages: vec![], before };
        assert!(bounded(Some(1_700_000_000_000)).is_valid());
        assert!(!bounded(None).is_valid());
        assert!(!bounded(Some(0)).is_valid());
        assert!(!bounded(Some(-5)).is_valid());
        assert!(
            !SmsDelete { thread: "1;2".into(), messages: vec![], before: Some(1_700_000_000_000) }.is_valid()
        );
        // Named messages are exact: a bound with them is a mistake.
        assert!(
            !SmsDelete {
                thread: "128".into(),
                messages: vec!["sms:1".into()],
                before: Some(1_700_000_000_000)
            }
            .is_valid()
        );
    }

    #[test]
    fn marking_unread_and_deleting_round_trip_on_the_wire() {
        use crate::Envelope;
        let unread = SmsMarkUnread { thread: "3".into(), message: None };
        let env = Envelope::new(types::SMS_MARK_UNREAD, &unread).unwrap().with_id(1);
        let back = Envelope::from_cbor(&env.to_cbor()).unwrap();
        assert_eq!(back.expect_body::<SmsMarkUnread>(types::SMS_MARK_UNREAD).unwrap(), unread);
        // Without `messages`, a whole conversation with its bound; the empty list isn't on the wire.
        let bounded = SmsDelete { thread: "3".into(), messages: vec![], before: Some(1_700_000_000_000) };
        let env = Envelope::new(types::SMS_DELETE, &bounded).unwrap();
        let Some(ciborium::Value::Map(fields)) = env.body_value().unwrap() else { panic!("not a map") };
        assert_eq!(fields.len(), 2);
        let back = Envelope::from_cbor(&env.to_cbor()).unwrap();
        assert_eq!(back.expect_body::<SmsDelete>(types::SMS_DELETE).unwrap(), bounded);
        let some =
            SmsDelete { thread: "3".into(), messages: vec!["sms:1".into(), "mms:2".into()], before: None };
        let env = Envelope::new(types::SMS_DELETE, &some).unwrap();
        let back = Envelope::from_cbor(&env.to_cbor()).unwrap();
        assert_eq!(back.expect_body::<SmsDelete>(types::SMS_DELETE).unwrap(), some);
    }

    #[test]
    fn pages_go_on_where_one_ended_also_when_dates_repeat() {
        let place = |date, id: &str| SmsPlace { date, id: id.into() };
        let last = place(100, "12");
        assert!(last.is_followed_by(99, "500"));
        assert!(last.is_followed_by(100, "9"), "by number, not as text");
        assert!(!last.is_followed_by(100, "12") && !last.is_followed_by(100, "13"));
        assert!(!last.is_followed_by(101, "1"));
        // A picture message comes before a text of its date.
        assert!(place(100, "mms:1").is_followed_by(100, "sms:7"));
        assert!(!place(100, "sms:7").is_followed_by(100, "mms:1"));
    }

    #[test]
    fn what_older_conversations_and_a_search_ask_is_checked() {
        let threads = |before: Option<SmsPlace>, with: &[&str]| SmsThreadsGet {
            limit: 60,
            before,
            with: with.iter().map(|w| w.to_string()).collect(),
        };
        let place = |id: &str| Some(SmsPlace { date: 1, id: id.into() });
        assert!(threads(None, &[]).is_valid());
        assert!(threads(place("7"), &[]).is_valid());
        assert!(threads(None, &["+1 555 0100", "sam@example.com"]).is_valid());
        assert!(!threads(place("7 OR 1=1"), &[]).is_valid());
        assert!(!threads(place("7"), &["+15550100"]).is_valid());
        assert!(!threads(None, &[" "]).is_valid());
        assert!(!threads(None, &["1"; sms::MAX_RECIPIENTS + 1]).is_valid());

        let search = |text: &str, before| SmsSearch { text: text.into(), before, limit: 50 };
        assert!(search("100% ' _", None).is_valid());
        assert!(search("tea", place("mms:3")).is_valid());
        assert!(!search("tea", place("3")).is_valid());
        assert!(!search("  ", None).is_valid());
        assert!(!search("a\nb", None).is_valid());
        assert!(!search(&"x".repeat(sms::MAX_SEARCH_BYTES + 1), None).is_valid());
    }

    #[test]
    fn the_latest_conversations_are_asked_for_as_before() {
        use crate::Envelope;
        let env = Envelope::new(types::SMS_THREADS, &SmsThreadsGet { limit: 60, ..Default::default() });
        let Some(ciborium::Value::Map(fields)) = env.unwrap().body_value().unwrap() else {
            panic!("not a map")
        };
        assert_eq!(fields.len(), 1, "older phones get what they always did");
    }

    #[test]
    fn what_is_looked_for_and_found_never_prints() {
        let search = SmsSearch { text: "secret".into(), before: None, limit: 5 };
        let found = SmsFound {
            thread: "3".into(),
            message: "sms:1".into(),
            date: 1,
            outgoing: false,
            text: "a secret".into(),
        };
        let results = SmsResults { found: vec![found], threads: Vec::new() };
        let with = SmsThreadsGet { limit: 5, before: None, with: vec!["+15550100".into()] };
        let printed = format!("{search:?} {results:?} {with:?}");
        assert!(!printed.contains("secret") && !printed.contains("5550100"), "{printed}");
    }

    #[test]
    fn texts_to_send_are_checked() {
        let send = SmsSend {
            to: vec!["+15550100".into()],
            body: "On my way".into(),
            attachments: Vec::new(),
            sim: None,
            group: false,
        };
        assert!(send.is_valid());
        assert!(!format!("{send:?}").contains("way"));
        // On a SIM the phone listed (#474); an empty or control-character id isn't one.
        assert!(SmsSend { sim: Some("2".into()), ..send.clone() }.is_valid());
        assert!(!SmsSend { sim: Some(String::new()), ..send.clone() }.is_valid());
        assert!(!SmsSend { sim: Some("1\n".into()), ..send.clone() }.is_valid());
        // A phone from before SIMs reads a PC's text with one as it always did.
        let env = Envelope::new(types::SMS_SEND, &SmsSend { sim: Some("2".into()), ..send.clone() }).unwrap();
        #[derive(Deserialize)]
        struct Old {
            to: Vec<String>,
            body: String,
        }
        let old: Old = env.body().unwrap();
        assert_eq!((old.to, old.body.as_str()), (send.to.clone(), "On my way"));
        assert!(!SmsSend { to: vec![], ..send.clone() }.is_valid());
        assert!(!SmsSend { body: "  ".into(), ..send.clone() }.is_valid());
        assert!(!SmsSend { body: "x".repeat(sms::MAX_SEND_BYTES + 1), ..send.clone() }.is_valid());
        assert!(!SmsSend { to: vec!["1".into(); sms::MAX_RECIPIENTS + 1], ..send.clone() }.is_valid());
        // Control characters would corrupt the NUL-terminated MMS recipient headers.
        assert!(!SmsSend { to: vec!["+1\u{0}555".into()], ..send.clone() }.is_valid());
        assert!(!SmsSend { to: vec!["+1\n555".into()], ..send.clone() }.is_valid());
        let with_image = SmsSend {
            body: String::new(),
            attachments: vec![SmsAttachment { mime: "image/png".into(), data: vec![1, 2, 3] }],
            ..send.clone()
        };
        assert!(with_image.is_valid(), "an image attachment can be sent without body text");
        let bad_mime = SmsSend {
            attachments: vec![SmsAttachment { mime: "text/plain".into(), data: vec![1] }],
            ..send.clone()
        };
        assert!(!bad_mime.is_valid());
        let oversized = SmsSend {
            attachments: vec![SmsAttachment {
                mime: "image/jpeg".into(),
                data: vec![0; sms::MAX_ATTACHMENT_BYTES + 1],
            }],
            ..send
        };
        assert!(!oversized.is_valid());
    }

    #[test]
    fn a_group_text_reads_the_same_to_a_phone_from_before_it() {
        let one = SmsSend {
            to: vec!["+15550100".into(), "+15550199".into()],
            body: "Dinner at 8".into(),
            attachments: Vec::new(),
            sim: None,
            group: false,
        };
        // Not a group: the same bytes as before `group` existed.
        let plain = Envelope::new(types::SMS_SEND, &one).unwrap();
        let back: SmsSend = plain.body().unwrap();
        assert!(!back.group);
        #[derive(Serialize)]
        struct Before {
            to: Vec<String>,
            body: String,
        }
        let before =
            Envelope::new(types::SMS_SEND, &Before { to: one.to.clone(), body: one.body.clone() }).unwrap();
        assert_eq!(plain.to_cbor(), before.to_cbor(), "group: false isn't written");
        // A group survives the trip, and a phone from before reads the rest.
        let group = SmsSend { group: true, ..one.clone() };
        assert!(group.is_valid());
        let env = Envelope::new(types::SMS_SEND, &group).unwrap();
        assert!(env.body::<SmsSend>().unwrap().group);
        #[derive(Deserialize)]
        struct Old {
            to: Vec<String>,
            body: String,
        }
        let old: Old = env.body().unwrap();
        assert_eq!((old.to, old.body), (one.to, one.body));
    }
}
