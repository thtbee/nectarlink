// SPDX-License-Identifier: MPL-2.0

#[cfg(test)]
mod tests {
    use crate::Envelope;
    use crate::messages::*;

    #[test]
    fn clip_set_rich_text_validates_and_round_trips() {
        let plain =
            ClipSet { text: "Hello".into(), html: None, rtf: None, sensitive: false, no_history: false };
        assert!(plain.is_valid());
        let env_plain = Envelope::new(types::CLIP_SET, &plain).unwrap();
        let debug_b = format!("{:?}", env_plain.body_value().unwrap());
        assert!(!debug_b.contains("html"));
        assert!(!debug_b.contains("rtf"));
        assert!(!debug_b.contains("no_history"));
        let back_plain: ClipSet = Envelope::from_cbor(&env_plain.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back_plain, plain);

        let rich = ClipSet {
            text: "Hello world".into(),
            html: Some("<b>Hello</b> world".into()),
            rtf: Some(r"{\rtf1\ansi\b Hello\b0  world}".into()),
            sensitive: false,
            no_history: false,
        };
        assert!(rich.is_valid());
        assert!(!format!("{rich:?}").contains("Hello"));
        let env_rich = Envelope::new(types::CLIP_SET, &rich).unwrap();
        let back_rich: ClipSet = Envelope::from_cbor(&env_rich.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back_rich, rich);

        let oversized = ClipSet {
            text: "a".repeat(CLIP_MAX_BYTES),
            html: Some("<b>a</b>".into()),
            rtf: None,
            sensitive: false,
            no_history: false,
        };
        assert!(!oversized.is_valid());

        let secret = ClipSet { text: "x".into(), html: None, rtf: None, sensitive: true, no_history: false };
        let env_secret = Envelope::new(types::CLIP_SET, &secret).unwrap();
        let back_secret: ClipSet = Envelope::from_cbor(&env_secret.to_cbor()).unwrap().body().unwrap();
        assert!(back_secret.sensitive);
        assert!(!back_secret.no_history);

        let no_hist =
            ClipSet { text: "sync me".into(), html: None, rtf: None, sensitive: false, no_history: true };
        let env_no_hist = Envelope::new(types::CLIP_SET, &no_hist).unwrap();
        let back_no_hist: ClipSet = Envelope::from_cbor(&env_no_hist.to_cbor()).unwrap().body().unwrap();
        assert!(back_no_hist.no_history);
        assert!(!back_no_hist.sensitive);

        let img_default = ClipImage { mime: "image/png".into(), size: 128, no_history: false };
        let env_img_default = Envelope::new(clip::IMAGE, &img_default).unwrap();
        assert!(!format!("{:?}", env_img_default.body_value().unwrap()).contains("no_history"));
        let back_img_default: ClipImage =
            Envelope::from_cbor(&env_img_default.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back_img_default, img_default);

        let img_no_hist = ClipImage { mime: "image/png".into(), size: 128, no_history: true };
        let env_img_no_hist = Envelope::new(clip::IMAGE, &img_no_hist).unwrap();
        let back_img_no_hist: ClipImage =
            Envelope::from_cbor(&env_img_no_hist.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back_img_no_hist, img_no_hist);
    }
}
