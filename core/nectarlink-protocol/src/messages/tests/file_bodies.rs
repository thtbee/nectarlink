// SPDX-License-Identifier: MPL-2.0

#[cfg(test)]
mod tests {
    use crate::Envelope;
    use crate::messages::*;
    use serde::{Deserialize, Serialize};

    #[test]
    fn file_offers_are_validated() {
        let offer = |id: &str, names: &[&str]| FilesOffer {
            id: id.into(),
            files: names
                .iter()
                .map(|n| FileEntry { name: (*n).into(), size: 1, folder: None, blake3: None })
                .collect(),
            recording: false,
            markers: Vec::new(),
            open_on_arrival: false,
            share_on_arrival: false,
        };
        assert!(offer("abcdefghijklmnop", &["photo.jpg", "Résumé (final).pdf"]).is_valid());
        for bad in ["", ".", "..", "a/b", "a\\b", "x\u{0}y", "tab\there"] {
            assert!(!offer("abcdefghijklmnop", &[bad]).is_valid(), "{bad:?}");
        }
        assert!(!offer("short", &["a"]).is_valid(), "IDs are 16+ characters");
        assert!(!offer("abcdefghijklmnop!", &["a"]).is_valid());
        assert!(!offer("abcdefghijklmnop", &[]).is_valid(), "at least one file");
        assert!(!format!("{:?}", offer("abcdefghijklmnop", &["secret.pdf"])).contains("secret"));
    }

    #[test]
    fn file_share_request_is_an_optional_wire_field() {
        #[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
        struct LegacyOffer {
            id: String,
            files: Vec<FileEntry>,
        }

        let legacy = LegacyOffer {
            id: "abcdefghijklmnop".into(),
            files: vec![FileEntry { name: "a.jpg".into(), size: 3, folder: None, blake3: None }],
        };
        let before = Envelope::new(files::OFFER, &legacy).unwrap();
        let mut offer = before.body::<FilesOffer>().unwrap();
        assert!(!offer.share_on_arrival);
        assert_eq!(Envelope::new(files::OFFER, &offer).unwrap().to_cbor(), before.to_cbor());

        offer.share_on_arrival = true;
        let after = Envelope::new(files::OFFER, &offer).unwrap();
        assert_eq!(after.body::<LegacyOffer>().unwrap(), legacy);
        assert_eq!(after.body::<FilesOffer>().unwrap(), offer);
    }

    #[test]
    fn file_blake3_and_control_are_validated() {
        let good_hex = "a".repeat(64);
        let offer_with_hash = |blake3: Option<String>| FilesOffer {
            id: "abcdefghijklmnop".into(),
            files: vec![FileEntry { name: "a.bin".into(), size: 10, folder: None, blake3 }],
            recording: false,
            markers: Vec::new(),
            open_on_arrival: false,
            share_on_arrival: false,
        };
        assert!(offer_with_hash(None).is_valid());
        assert!(offer_with_hash(Some(good_hex)).is_valid());
        assert!(offer_with_hash(Some("0123456789abcdefABCDEF".repeat(2) + &"0".repeat(20))).is_valid());
        for bad in ["", "abcd", &"a".repeat(63), &"a".repeat(65), &(String::from("g") + &"a".repeat(63))] {
            assert!(!offer_with_hash(Some(bad.into())).is_valid(), "{bad:?}");
        }
        assert!(FilesControl { id: "abcdefghijklmnop".into() }.is_valid());
        assert!(FilesPaused { id: "abcdefghijklmnop".into(), have: 5 }.is_valid());
        assert!(!FilesPaused { id: "short".into(), have: 5 }.is_valid());
        assert!(!FilesControl { id: "short".into() }.is_valid());
        assert!(!FilesControl { id: "abcdefghijklmnop!".into() }.is_valid());
    }

    #[test]
    fn open_on_arrival_offers_keep_their_document_shape() {
        let file = |folder| FileEntry { name: "guide.pdf".into(), size: 10, folder, blake3: None };
        let offer = |files, recording| FilesOffer {
            id: "abcdefghijklmnop".into(),
            files,
            recording,
            markers: Vec::new(),
            open_on_arrival: true,
            share_on_arrival: false,
        };
        assert!(offer(vec![file(None)], false).is_valid());
        assert!(!offer(vec![file(None), file(None)], false).is_valid(), "only one document opens on arrival");
        assert!(
            !offer(vec![file(Some("Trip".into()))], false).is_valid(),
            "folder files are not handoff documents"
        );
        assert!(!offer(vec![file(None)], true).is_valid(), "recordings are not handoff documents");
    }

    #[test]
    fn folders_are_validated() {
        let offer = |folder: &str| FilesOffer {
            id: "abcdefghijklmnop".into(),
            files: vec![FileEntry {
                name: "a.jpg".into(),
                size: 1,
                folder: Some(folder.into()),
                blake3: None,
            }],
            recording: false,
            markers: Vec::new(),
            open_on_arrival: false,
            share_on_arrival: false,
        };
        for good in ["Trip", "Trip/Day 1", "Trip/Day 1/raw"] {
            assert!(offer(good).is_valid(), "{good:?}");
        }
        for bad in ["", "/Trip", "Trip/", "Trip//x", "Trip/..", "./x", "a\\b", "x\u{0}"] {
            assert!(!offer(bad).is_valid(), "{bad:?}");
        }
        assert!(!offer(&vec!["d"; files::MAX_FOLDER_DEPTH + 1].join("/")).is_valid());
        // Without a folder or blake3, the fields aren't sent at all.
        let plain = FileEntry { name: "a".into(), size: 1, folder: None, blake3: None };
        let env = Envelope::new("x", &plain).unwrap();
        let debug_b = format!("{:?}", env.body_value().unwrap());
        assert!(!debug_b.contains("folder"));
        assert!(!debug_b.contains("blake3"));
        assert!(!format!("{:?}", offer("Secret")).contains("Secret"));
    }

    #[test]
    fn recording_offers_and_markers_are_validated() {
        let rec = FilesOffer {
            id: "abcdefghijklmnop".into(),
            files: vec![FileEntry { name: "Recording.m4a".into(), size: 4096, folder: None, blake3: None }],
            recording: true,
            markers: vec![
                RecordingMarker { at_ms: 1200, label: None },
                RecordingMarker { at_ms: 5400, label: Some("Action item".into()) },
            ],
            open_on_arrival: false,
            share_on_arrival: false,
        };
        assert!(rec.is_valid());
        assert!(!format!("{:?}", rec.markers[1]).contains("Action item"));
        let env = Envelope::new(files::OFFER, &rec).unwrap();
        let back: FilesOffer = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back, rec);

        // Recordings must be a single file without a folder.
        assert!(
            !FilesOffer {
                files: vec![
                    FileEntry { name: "a.m4a".into(), size: 1, folder: None, blake3: None },
                    FileEntry { name: "b.m4a".into(), size: 1, folder: None, blake3: None },
                ],
                ..rec.clone()
            }
            .is_valid()
        );
        assert!(
            !FilesOffer {
                files: vec![FileEntry {
                    name: "a.m4a".into(),
                    size: 1,
                    folder: Some("dir".into()),
                    blake3: None,
                }],
                ..rec.clone()
            }
            .is_valid()
        );
        // Non-recordings cannot carry markers.
        assert!(!FilesOffer { recording: false, ..rec.clone() }.is_valid());
        // Blank or control-character marker labels are rejected.
        assert!(
            !FilesOffer {
                markers: vec![RecordingMarker { at_ms: 0, label: Some("   ".into()) }],
                ..rec.clone()
            }
            .is_valid()
        );
        assert!(
            !FilesOffer {
                markers: vec![RecordingMarker { at_ms: 0, label: Some("bad\nlabel".into()) }],
                ..rec
            }
            .is_valid()
        );
    }
}
