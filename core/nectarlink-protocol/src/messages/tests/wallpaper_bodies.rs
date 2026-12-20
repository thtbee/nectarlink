// SPDX-License-Identifier: MPL-2.0

#[cfg(test)]
mod tests {
    use crate::Envelope;
    use crate::messages::*;

    #[test]
    fn a_wallpaper_round_trips_and_only_a_small_jpeg_is_kept() {
        let jpeg_dims = |width: u16, height: u16, len: usize| {
            let mut bytes = vec![
                0xFF,
                0xD8,
                0xFF,
                0xC0,
                0x00,
                0x0B,
                8,
                (height >> 8) as u8,
                height as u8,
                (width >> 8) as u8,
                width as u8,
                1,
                1,
                0x11,
                0,
                0xFF,
                0xD9,
            ];
            bytes.resize(len.max(bytes.len()), 7);
            bytes
        };
        let jpeg = |len: usize| jpeg_dims(360, 780, len);
        assert!(wallpaper::is_valid_jpeg(&jpeg(40_000)));
        assert!(wallpaper::is_valid_jpeg(&jpeg(wallpaper::MAX_BYTES)));
        assert!(wallpaper::is_valid_jpeg(&jpeg_dims(
            wallpaper::MAX_SIDE as u16,
            wallpaper::MAX_SIDE as u16,
            17
        )));
        assert!(!wallpaper::is_valid_jpeg(&jpeg(wallpaper::MAX_BYTES + 1)), "too big");
        assert!(
            !wallpaper::is_valid_jpeg(&jpeg_dims(wallpaper::MAX_SIDE as u16 + 1, 100, 17)),
            "width exceeds MAX_SIDE"
        );
        assert!(
            !wallpaper::is_valid_jpeg(&jpeg_dims(100, wallpaper::MAX_SIDE as u16 + 1, 17)),
            "height exceeds MAX_SIDE"
        );
        assert!(!wallpaper::is_valid_jpeg(&jpeg_dims(0, 100, 17)), "zero width");
        assert!(!wallpaper::is_valid_jpeg(&[0xFF, 0xD8, 0xFF, 0xE0, 0, 2]), "missing SOF header");
        assert!(!wallpaper::is_valid_jpeg(&[0xFF, 0xD8, 0xFF]), "too short");
        assert!(!wallpaper::is_valid_jpeg(b"\x89PNG\r\n\x1a\n not a jpeg"), "not a JPEG");

        let picture = Wallpaper::picture(jpeg(20_000));
        let back: Wallpaper = Envelope::new(types::WALLPAPER_IMAGE, &picture)
            .unwrap()
            .expect_body(types::WALLPAPER_IMAGE)
            .unwrap();
        assert_eq!(back, picture);
        assert_eq!(back.clone().sanitized(), picture);
        assert!(!format!("{picture:?}").contains("255, 216"), "never prints the picture");

        for why in wallpaper::WHYS {
            let none = Wallpaper::without(why);
            let back: Wallpaper = Envelope::new(types::WALLPAPER_IMAGE, &none).unwrap().body().unwrap();
            assert_eq!(back.sanitized(), none, "{why}");
        }
        // What a PC can't take reads as "none".
        assert_eq!(Wallpaper::without("melted").sanitized(), Wallpaper::without(wallpaper::NONE));
        assert_eq!(
            Wallpaper::picture(jpeg(wallpaper::MAX_BYTES + 1)).sanitized(),
            Wallpaper::without(wallpaper::NONE)
        );
        assert_eq!(
            Wallpaper::picture(jpeg_dims(wallpaper::MAX_SIDE as u16 + 1, 100, 17)).sanitized(),
            Wallpaper::without(wallpaper::NONE)
        );
        assert_eq!(
            Wallpaper::picture(b"GIF89a....".to_vec()).sanitized(),
            Wallpaper::without(wallpaper::NONE)
        );

        let watch = WallpaperWatch { on: true };
        let back: WallpaperWatch = Envelope::new(types::WALLPAPER_WATCH, &watch).unwrap().body().unwrap();
        assert_eq!(back, watch);
        assert!(
            types::WALLPAPER_WATCH.starts_with("wallpaper.")
                && types::WALLPAPER_IMAGE.starts_with("wallpaper.")
        );
    }

    #[test]
    fn wallpaper_messages_read_from_older_and_newer_peers() {
        // An empty body (or none at all) reads as off and as no picture.
        let watch: WallpaperWatch = Envelope::empty(types::WALLPAPER_WATCH).body().unwrap();
        assert_eq!(watch, WallpaperWatch { on: false });
        let image: Wallpaper = Envelope::empty(types::WALLPAPER_IMAGE).body().unwrap();
        assert_eq!(image.sanitized(), Wallpaper::without(wallpaper::NONE));

        // A newer phone's fields this version doesn't know are skipped.
        use ciborium::Value;
        let newer = Value::Map(vec![
            (Value::Text("jpeg".into()), Value::Bytes(vec![0xFF, 0xD8, 0xFF, 0xDB, 1, 2, 3])),
            (Value::Text("why".into()), Value::Text(String::new())),
            (Value::Text("focus".into()), Value::Array(vec![Value::Float(0.5), Value::Float(0.4)])),
        ]);
        let image: Wallpaper = Envelope::new(types::WALLPAPER_IMAGE, &newer).unwrap().body().unwrap();
        assert_eq!(image.jpeg.as_deref(), Some(&[0xFF, 0xD8, 0xFF, 0xDB, 1, 2, 3][..]));
        let newer_watch = Value::Map(vec![
            (Value::Text("on".into()), Value::Bool(true)),
            (Value::Text("max_side".into()), Value::Integer(720.into())),
        ]);
        let watch: WallpaperWatch =
            Envelope::new(types::WALLPAPER_WATCH, &newer_watch).unwrap().body().unwrap();
        assert!(watch.on);

        // No picture leaves the picture out on the wire, and no reason leaves `why` out.
        let bytes =
            Envelope::new(types::WALLPAPER_IMAGE, &Wallpaper::without(wallpaper::LIVE)).unwrap().to_cbor();
        let value = Envelope::from_cbor(&bytes).unwrap().body_value().unwrap().unwrap();
        assert_eq!(value, Value::Map(vec![(Value::Text("why".into()), Value::Text("live".into()))]));
    }
}
