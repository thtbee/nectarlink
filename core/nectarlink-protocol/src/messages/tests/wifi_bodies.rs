// SPDX-License-Identifier: MPL-2.0

#[cfg(test)]
mod tests {
    use crate::Envelope;
    use crate::messages::*;

    fn offer(ssid: &[u8]) -> WifiOffer {
        WifiOffer { offer: [7; 16], ssid: ssid.to_vec(), sec: wifi::PSK.into(), hidden: false }
    }

    #[test]
    fn a_name_is_1_to_32_bytes_of_anything() {
        assert!(!offer(b"").is_valid());
        assert!(offer(b"x").is_valid());
        assert!(offer(&[0xFF; 32]).is_valid(), "it needn't be text");
        assert!(!offer(&[b'x'; 33]).is_valid());
    }

    #[test]
    fn a_password_is_8_to_63_printable_characters_and_only_where_there_is_one() {
        let fits = |key: Option<&str>, sec: &str| WifiKey { key: key.map(str::to_owned) }.is_valid_for(sec);
        for sec in [wifi::PSK, wifi::SAE] {
            assert!(!fits(Some("1234567"), sec));
            assert!(fits(Some("12345678"), sec));
            assert!(fits(Some(&" ~".repeat(31)), sec));
            assert!(fits(Some(&"x".repeat(63)), sec));
            assert!(!fits(Some(&"a".repeat(64)), sec), "a raw key, not a password");
            assert!(!fits(Some("pässword"), sec));
            assert!(!fits(Some("pass\nword"), sec));
            assert!(!fits(None, sec));
        }
        for sec in [wifi::OPEN, wifi::OWE] {
            assert!(fits(None, sec));
            assert!(!fits(Some("12345678"), sec));
        }
        assert!(!fits(Some("12345678"), "wep") && !fits(None, "wep"));
    }

    #[test]
    fn nothing_prints_the_name_or_the_password() {
        let offer = offer(b"Cafe Lumen");
        assert!(!format!("{offer:?}").contains("Lumen") && !format!("{offer:?}").contains("67, 97"));
        let key = WifiKey { key: Some("correct horse".into()) };
        assert!(!format!("{key:?}").contains("horse"));
        let env = Envelope::new(types::WIFI_KEY, &key).unwrap();
        assert!(!format!("{env:?}").contains("horse"));
    }

    #[test]
    fn an_offer_reads_back_the_same_and_names_no_password() {
        let sent = WifiOffer { hidden: true, ..offer(&[0xF0, 0x9F, 0x90, 0x9D, 0xFF]) };
        let env = Envelope::new(types::WIFI_OFFER, &sent).unwrap();
        let bytes = env.to_cbor();
        assert_eq!(Envelope::from_cbor(&bytes).unwrap().body::<WifiOffer>().unwrap(), sent);
        // An offer of another shape isn't taken for one.
        assert!(Envelope::new("x", &Empty {}).unwrap().body::<WifiOffer>().is_err());
    }
}
