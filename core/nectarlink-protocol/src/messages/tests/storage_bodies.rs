// SPDX-License-Identifier: MPL-2.0

#[cfg(test)]
mod tests {
    use crate::Envelope;
    use crate::messages::*;
    use serde::{Deserialize, Serialize};

    #[test]
    fn storage_paths_and_messages_validate_and_round_trip() {
        assert!(is_valid_storage_dir_path(""));
        assert!(!is_valid_storage_path(""));
        for good in ["DCIM", "DCIM/Camera/IMG_001.jpg", "Download/Report (2026) ✓.pdf", ".hidden/file.txt"]
        {
            assert!(is_valid_storage_path(good), "{good}");
            assert!(is_valid_storage_dir_path(good), "{good}");
        }
        for bad in [
            "/",
            "/DCIM",
            "DCIM/",
            "DCIM//Camera",
            ".",
            "..",
            "../etc/passwd",
            "DCIM/../secret",
            "DCIM/.",
            "DCIM\\Camera",
            "C:\\Windows",
            "bad\0name",
            "bad\nname",
        ] {
            assert!(!is_valid_storage_path(bad), "{bad}");
            assert!(!is_valid_storage_dir_path(bad), "{bad}");
        }
        let deep = vec!["a"; storage::MAX_SEGMENTS + 1].join("/");
        assert!(!is_valid_storage_path(&deep));
        let long_seg = "x".repeat(storage::MAX_NAME_BYTES + 1);
        assert!(!is_valid_storage_path(&long_seg));

        let entry = StorageEntry {
            name: "photo.jpg".into(),
            size: 123_456,
            modified: 1_750_000_000_000,
            is_dir: false,
        };
        assert!(entry.is_valid());
        assert!(!format!("{entry:?}").contains("photo.jpg"));
        let dir_entry =
            StorageEntry { name: "DCIM".into(), size: 999, modified: -5, is_dir: true }.sanitized().unwrap();
        assert_eq!(dir_entry.size, 0);
        assert_eq!(dir_entry.modified, 0);

        let entries =
            StorageEntries { entries: vec![entry, dir_entry], more: false, storage: None, space: None };
        let env = Envelope::new(types::STORAGE_ENTRIES, &entries).unwrap();
        let back: StorageEntries = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back, entries);

        let read = StorageRead { path: "DCIM/photo.jpg".into(), offset: 4096, length: Some(65536) };
        assert!(read.is_valid());
        assert!(!format!("{read:?}").contains("photo.jpg"));
        let env = Envelope::new(types::STORAGE_READ, &read).unwrap();
        assert_eq!(Envelope::from_cbor(&env.to_cbor()).unwrap().body::<StorageRead>().unwrap(), read);

        let write = StorageWriteOffer {
            id: "up-1".into(),
            path: "Download/notes.txt".into(),
            size: 512,
            modified: Some(1_750_000_000_000),
            blake3: None,
            replaces: None,
        };
        assert!(write.is_valid());
        assert!(!format!("{write:?}").contains("notes.txt"));
        let env = Envelope::new(types::STORAGE_WRITE, &write).unwrap();
        assert_eq!(Envelope::from_cbor(&env.to_cbor()).unwrap().body::<StorageWriteOffer>().unwrap(), write);

        // What it may replace. "Nothing" arrives as that, not as left out, and
        // peers before 0.1.8 read the rest as ever.
        #[derive(Debug, PartialEq, Serialize, Deserialize)]
        struct Before018 {
            id: String,
            path: String,
            size: u64,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            modified: Option<i64>,
        }
        let old =
            Before018 { id: "up-1".into(), path: "Download/notes.txt".into(), size: 512, modified: Some(9) };
        let version = StorageVersion { size: 7, modified: 1_750_000_000_000 };
        for replaces in [vec![], vec![version]] {
            let write =
                StorageWriteOffer { modified: Some(9), replaces: Some(replaces.clone()), ..write.clone() };
            assert!(write.is_valid());
            let env = Envelope::new(types::STORAGE_WRITE, &write).unwrap().to_cbor();
            let env = Envelope::from_cbor(&env).unwrap();
            assert_eq!(env.body::<StorageWriteOffer>().unwrap().replaces, Some(replaces));
            assert_eq!(env.body::<Before018>().unwrap(), old);
        }
        let env = Envelope::new(types::STORAGE_WRITE, &old).unwrap().to_cbor();
        let from_old = Envelope::from_cbor(&env).unwrap().body::<StorageWriteOffer>().unwrap();
        assert_eq!(from_old.replaces, None, "it replaces whatever is there, as before");
        assert!(!StorageWriteOffer { replaces: Some(vec![version; 9]), ..write }.is_valid());

        // A write's answer says whether its date is the file's own. Peers
        // before 0.1.6 leave that out, and read the new answer as before.
        #[derive(Debug, PartialEq, Serialize, Deserialize)]
        struct Before016 {
            size: u64,
            modified: i64,
        }
        let done = StorageWriteDone { size: 512, modified: 1_750_000_000_000, actual: true };
        let env =
            Envelope::from_cbor(&Envelope::new(types::STORAGE_WRITE_DONE, &done).unwrap().to_cbor()).unwrap();
        assert_eq!(env.body::<StorageWriteDone>().unwrap(), done);
        assert_eq!(env.body::<Before016>().unwrap(), Before016 { size: 512, modified: 1_750_000_000_000 });
        let old = Before016 { size: 512, modified: 1_750_000_000_000 };
        let env =
            Envelope::from_cbor(&Envelope::new(types::STORAGE_WRITE_DONE, &old).unwrap().to_cbor()).unwrap();
        assert!(!env.body::<StorageWriteDone>().unwrap().actual);

        let rename = StorageRename { from: "a.txt".into(), to: "b.txt".into(), replace: false };
        assert!(rename.is_valid());
        assert!(!StorageRename { from: "a.txt".into(), to: "a.txt".into(), replace: true }.is_valid());
        // A rename from before `replace` reads as one that never replaces, and
        // one that doesn't replace looks the same as before on the wire.
        #[derive(Serialize, Deserialize, PartialEq, Debug)]
        struct Before017 {
            from: String,
            to: String,
        }
        let old = Before017 { from: "a.txt".into(), to: "b.txt".into() };
        let env =
            Envelope::from_cbor(&Envelope::new(types::STORAGE_RENAME, &old).unwrap().to_cbor()).unwrap();
        assert_eq!(env.body::<StorageRename>().unwrap(), rename);
        let env =
            Envelope::from_cbor(&Envelope::new(types::STORAGE_RENAME, &rename).unwrap().to_cbor()).unwrap();
        assert_eq!(env.body::<Before017>().unwrap(), old);
        let replacing = StorageRename { replace: true, ..rename };
        let env = Envelope::from_cbor(&Envelope::new(types::STORAGE_RENAME, &replacing).unwrap().to_cbor())
            .unwrap();
        assert!(env.body::<StorageRename>().unwrap().replace);
    }

    #[test]
    fn storage_thumb_round_trips_and_validates() {
        let req = StorageThumb { path: "DCIM/Camera/IMG_001.jpg".into() };
        assert!(req.is_valid());
        assert!(!format!("{req:?}").contains("IMG_001"), "never prints the path");
        assert!(!StorageThumb { path: String::new() }.is_valid());
        assert!(!StorageThumb { path: "../secret.jpg".into() }.is_valid());
        assert!(!StorageThumb { path: "/DCIM/IMG_001.jpg".into() }.is_valid());

        let env = Envelope::new(types::STORAGE_THUMB, &req).unwrap().with_id(7);
        let decoded: StorageThumb =
            Envelope::from_cbor(&env.to_cbor()).unwrap().expect_body(types::STORAGE_THUMB).unwrap();
        assert_eq!(decoded, req);

        let jpeg = |width: u16, height: u16| {
            let mut out = vec![
                0xff,
                0xd8,
                0xff,
                0xc0,
                0x00,
                0x0b,
                8,
                (height >> 8) as u8,
                height as u8,
                (width >> 8) as u8,
                width as u8,
                1,
                1,
                0x11,
                0,
            ];
            out.extend_from_slice(&[0xff, 0xd9]);
            out
        };
        let resp = StorageThumbData { data: jpeg(256, 144) };
        assert!(resp.is_valid());
        assert!(!format!("{resp:?}").contains("255, 216"), "never prints thumbnail bytes");
        assert!(!StorageThumbData { data: Vec::new() }.is_valid());
        assert!(StorageThumbData { data: jpeg(144, 256) }.is_valid());
        assert!(!StorageThumbData { data: jpeg(257, 144) }.is_valid());
        assert!(!StorageThumbData { data: jpeg(6000, 6000) }.is_valid(), "small bytes, huge picture");
        assert!(!StorageThumbData { data: vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10] }.is_valid());
        let mut padded = jpeg(256, 256);
        padded.resize(storage::MAX_THUMB_BYTES, 0);
        assert!(StorageThumbData { data: padded.clone() }.is_valid());
        padded.push(0);
        assert!(!StorageThumbData { data: padded }.is_valid());

        let reply = Envelope::new(types::STORAGE_THUMB_DATA, &resp).unwrap().reply_to(Some(7));
        let back: StorageThumbData =
            Envelope::from_cbor(&reply.to_cbor()).unwrap().expect_body(types::STORAGE_THUMB_DATA).unwrap();
        assert_eq!(back, resp);
    }
}
