// SPDX-License-Identifier: MPL-2.0

#[cfg(test)]
mod tests {
    use crate::Envelope;
    use crate::messages::*;
    use serde::{Deserialize, Serialize};

    #[test]
    fn photos_are_validated() {
        let jpeg = |width: u16, height: u16| {
            vec![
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
                0xff,
                0xd9,
            ]
        };
        let photo = PhotoNew {
            id: "content:42".into(),
            name: "Screenshot_20261006.png".into(),
            size: 1000,
            taken: 1_790_000_000,
            screenshot: true,
            thumb: jpeg(320, 240),
        };
        assert!(photo.is_valid());
        assert!(PhotoNew { thumb: jpeg(512, 512), ..photo.clone() }.is_valid());
        assert!(PhotoNew { thumb: Vec::new(), ..photo.clone() }.is_valid(), "empty previews are intentional");
        // What phones before 0.1.7 sent: Android's thumbnails as they came.
        assert!(PhotoNew { thumb: jpeg(270, 600), ..photo.clone() }.is_valid());
        assert!(PhotoNew { thumb: jpeg(1000, 750), ..photo.clone() }.is_valid());
        assert!(photos::is_valid_thumb(&jpeg(270, 600)));
        assert!(photos::is_valid_thumb(&jpeg(1000, 750)));
        assert!(!PhotoNew { thumb: jpeg(2049, 320), ..photo.clone() }.is_valid());
        assert!(!PhotoNew { thumb: jpeg(320, 2049), ..photo.clone() }.is_valid());
        assert!(!photos::is_valid_thumb(&jpeg(6000, 6000)));
        assert!(!PhotoNew { thumb: vec![0xff, 0xd8], ..photo.clone() }.is_valid());
        assert!(!format!("{photo:?}").contains("Screenshot_"));
        assert!(!PhotoNew { id: String::new(), ..photo.clone() }.is_valid());
        assert!(!PhotoNew { id: "a b".into(), ..photo.clone() }.is_valid());
        assert!(!PhotoNew { id: "../etc/passwd".into(), ..photo.clone() }.is_valid());
        assert!(!PhotoNew { id: "a/b".into(), ..photo.clone() }.is_valid());
        assert!(!PhotoNew { id: "a\\b".into(), ..photo.clone() }.is_valid());
        assert!(!PhotoNew { id: "..".into(), ..photo.clone() }.is_valid());
        assert!(!PhotoNew { name: "../x.png".into(), ..photo.clone() }.is_valid());
        assert!(!PhotoNew { thumb: vec![0; photos::MAX_THUMB_BYTES + 1], ..photo.clone() }.is_valid());

        // A preview over the bounds costs the preview, never the photo.
        let kept =
            PhotoNew { thumb: jpeg(3000, 600), ..photo.clone() }.with_valid_thumb().expect("photo kept");
        assert!(kept.thumb.is_empty());
        let kept =
            PhotoNew { thumb: jpeg(270, 600), ..photo.clone() }.with_valid_thumb().expect("photo kept");
        assert_eq!(kept.thumb, jpeg(270, 600), "an older phone's 600 px preview stays");
        assert_eq!(kept.id, photo.id);
        let kept =
            PhotoNew { thumb: vec![0xff, 0xd8], ..photo.clone() }.with_valid_thumb().expect("photo kept");
        assert!(kept.thumb.is_empty());
        assert_eq!(
            photo.clone().with_valid_thumb().expect("valid").thumb,
            photo.thumb,
            "a good preview stays"
        );
        assert!(PhotoNew { id: "../x".into(), ..photo }.with_valid_thumb().is_none(), "a bad ID still fails");
    }

    #[test]
    fn gallery_messages_round_trip_and_hide_private_fields() {
        let album = PhotoAlbum {
            id: "b1".into(),
            name: "Private Vacation".into(),
            count: 12,
            cover: Some("p1".into()),
        };
        assert!(!format!("{album:?}").contains("Vacation"));
        let env = Envelope::new(types::PHOTOS_ALBUMS_LIST, &PhotoAlbumsList { albums: vec![album.clone()] })
            .unwrap();
        let back: PhotoAlbumsList = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back.albums, vec![album]);

        let item = PhotoItem {
            id: "p1".into(),
            name: "secret_photo.jpg".into(),
            date: 1_790_000_000_000,
            size: 2048,
            width: 1920,
            height: 1080,
            duration: Some(5000),
            album: Some("b1".into()),
            edited: None,
            live: false,
        };
        assert!(!format!("{item:?}").contains("secret_photo"));
        let env =
            Envelope::new(types::PHOTOS_ITEMS, &PhotoItems { items: vec![item.clone()], limited: false })
                .unwrap();
        let back: PhotoItems = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back.items, vec![item]);

        let thumb = PhotoThumb { id: "p1".into(), data: vec![0xff, 0xd8, 0xff] };
        let env = Envelope::new(types::PHOTOS_THUMBS_LIST, &PhotoThumbsList { thumbs: vec![thumb.clone()] })
            .unwrap();
        let back: PhotoThumbsList = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back.thumbs, vec![thumb]);

        let single = PhotoGet { id: "p1".into(), ..Default::default() };
        assert_eq!(single.requested_ids(), vec!["p1".to_owned()]);
        let multi = PhotoGet { ids: vec!["p1".into(), "p2".into()], ..Default::default() };
        assert_eq!(multi.requested_ids(), vec!["p1".to_owned(), "p2".to_owned()]);
    }

    #[test]
    fn a_page_says_when_the_user_chose_the_photos() {
        #[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
        struct Before {
            items: Vec<PhotoItem>,
        }
        let limited = PhotoItems { items: Vec::new(), limited: true };
        let env = Envelope::new(types::PHOTOS_ITEMS, &limited).unwrap();
        let env = Envelope::from_cbor(&env.to_cbor()).unwrap();
        assert_eq!(env.body::<PhotoItems>().unwrap(), limited);
        assert_eq!(env.body::<Before>().unwrap(), Before::default(), "an older PC reads the page");

        // All of them: the same bytes as ever, and an older phone's page reads as all.
        let all = Envelope::new(types::PHOTOS_ITEMS, &PhotoItems::default()).unwrap();
        let old = Envelope::new(types::PHOTOS_ITEMS, &Before::default()).unwrap();
        assert_eq!(all.body_value().unwrap(), old.body_value().unwrap());
        assert!(!old.body::<PhotoItems>().unwrap().limited);
    }

    #[test]
    fn photo_get_says_what_the_pc_shows_and_old_apps_still_read_it() {
        let to_view =
            PhotoGet { id: "p1".into(), shows: vec!["jpg".into(), "png".into()], ..Default::default() };
        let env = Envelope::new(types::PHOTOS_GET, &to_view).unwrap();
        let back: PhotoGet = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back, to_view);

        // A phone from before 0.1.6 reads it as it always did, and sends the file as it is.
        #[derive(Debug, Deserialize)]
        struct Before {
            #[serde(default)]
            id: String,
            #[serde(default)]
            ids: Vec<String>,
        }
        let old: Before = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!((old.id.as_str(), old.ids.len()), ("p1", 0));

        // An older PC's request has no list: the files as they are.
        #[derive(Serialize)]
        struct OldGet {
            id: String,
        }
        let env = Envelope::new(types::PHOTOS_GET, &OldGet { id: "p1".into() }).unwrap();
        let back: PhotoGet = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert!(back.shows.is_empty() && back.shown_formats().is_empty());
        // Asked to be kept, the request is the same bytes it always was.
        let to_keep = PhotoGet { id: "p1".into(), ..Default::default() };
        assert_eq!(
            Envelope::new(types::PHOTOS_GET, &to_keep).unwrap().body_value().unwrap(),
            Envelope::new(types::PHOTOS_GET, &OldGet { id: "p1".into() }).unwrap().body_value().unwrap()
        );

        // As JPEG, for keeping: a phone that doesn't know the word sends the file as it is.
        let as_jpeg = PhotoGet { id: "p1".into(), jpeg: true, ..Default::default() };
        let env = Envelope::new(types::PHOTOS_GET, &as_jpeg).unwrap();
        let back: PhotoGet = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back, as_jpeg);
        let old: Before = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!((old.id.as_str(), old.ids.len()), ("p1", 0));

        let messy = PhotoGet {
            shows: vec![
                " .JPG ".into(),
                "jpg".into(),
                "".into(),
                "../x".into(),
                "a".repeat(17),
                "Png".into(),
            ],
            ..Default::default()
        };
        assert_eq!(messy.shown_formats(), ["jpg", "png"]);
        let many = PhotoGet { shows: (0..100).map(|i| format!("f{i}")).collect(), ..Default::default() };
        assert_eq!(many.shown_formats().len(), photos::MAX_SHOWS);
    }

    #[test]
    fn a_backup_step_from_a_newer_pc_is_read_as_unknown() {
        #[derive(Serialize)]
        struct Newer {
            step: &'static str,
            more: u32,
        }
        let env = Envelope::new(types::PHOTOS_BACKUP_STATE, &Newer { step: "resting", more: 1 }).unwrap();
        let back: PhotoBackupState = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back, PhotoBackupState { step: PhotoBackupStep::Unknown, ..Default::default() });

        let state = PhotoBackupState { step: PhotoBackupStep::Copying, left: 4, ..Default::default() };
        let env = Envelope::new(types::PHOTOS_BACKUP_STATE, &state).unwrap();
        let back: PhotoBackupState = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back, state);
    }

    #[test]
    fn a_range_read_names_one_valid_photo() {
        let read = PhotoRead { id: "video:12".into(), offset: 5, length: photos::MAX_READ };
        let env = Envelope::new(types::PHOTOS_READ, &read).unwrap();
        let back: PhotoRead = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert!(back.is_valid());
        assert_eq!(back, read);
        for id in ["", "../x", "a/b", &"x".repeat(photos::MAX_ID_BYTES + 1)] {
            assert!(!PhotoRead { id: id.into(), offset: 0, length: 1 }.is_valid(), "{id:?}");
        }
        let meta = PhotoReadMeta { size: 10, modified: 1_790_000_000_000, length: 5 };
        let env = Envelope::new(types::PHOTOS_READ_META, &meta).unwrap();
        assert_eq!(Envelope::from_cbor(&env.to_cbor()).unwrap().body::<PhotoReadMeta>().unwrap(), meta);
    }
}
