// SPDX-License-Identifier: MPL-2.0
//! One Wi-Fi network: what may be shared, how its name is shown, and the text of a
//! Wi-Fi QR code.

use nectarlink_protocol::messages::wifi;
use zeroize::Zeroizing;

/// How a network is protected. Work and school networks (802.1X), WEP and raw keys have
/// no place here: they're never shared.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WifiSecurity {
    /// WPA2, or WPA2 and WPA3 mixed.
    Psk,
    /// WPA3 only.
    Sae,
    Open,
    /// Without a password, but encrypted (Enhanced Open).
    Owe,
}

impl WifiSecurity {
    pub fn as_wire(self) -> &'static str {
        match self {
            WifiSecurity::Psk => wifi::PSK,
            WifiSecurity::Sae => wifi::SAE,
            WifiSecurity::Open => wifi::OPEN,
            WifiSecurity::Owe => wifi::OWE,
        }
    }

    pub(super) fn from_wire(sec: &str) -> Option<Self> {
        Some(match sec {
            wifi::PSK => WifiSecurity::Psk,
            wifi::SAE => WifiSecurity::Sae,
            wifi::OPEN => WifiSecurity::Open,
            wifi::OWE => WifiSecurity::Owe,
            _ => return None,
        })
    }

    pub fn has_key(self) -> bool {
        matches!(self, WifiSecurity::Psk | WifiSecurity::Sae)
    }
}

/// Why a network can't be shared.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum WifiRefusal {
    #[error("not a Wi-Fi network")]
    NotWifi,
    /// Its name is empty or longer than 32 bytes.
    #[error("not a network name")]
    Name,
    /// Not 8 to 63 printable ASCII characters.
    #[error("not a Wi-Fi password")]
    Password,
    /// It has a person's own work or school login.
    #[error("a work or school network")]
    Work,
    /// WEP, the old security.
    #[error("a network with WEP")]
    Wep,
    /// It holds the 64-digit key made from the password, not the password.
    #[error("a raw key instead of a password")]
    RawKey,
}

/// A network with what it takes to join it. The password is wiped from memory once
/// this goes, and nothing here prints it or the name.
#[derive(Clone, PartialEq, Eq)]
pub struct WifiNetwork {
    ssid: Vec<u8>,
    security: WifiSecurity,
    hidden: bool,
    key: Option<Zeroizing<String>>,
}

impl std::fmt::Debug for WifiNetwork {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WifiNetwork").field("security", &self.security).finish_non_exhaustive()
    }
}

impl WifiNetwork {
    /// `key` is left out for a network without a password, whatever it holds.
    pub fn new(
        ssid: Vec<u8>,
        security: WifiSecurity,
        hidden: bool,
        key: Option<Zeroizing<String>>,
    ) -> Result<Self, WifiRefusal> {
        if !(1..=wifi::MAX_SSID_BYTES).contains(&ssid.len()) {
            return Err(WifiRefusal::Name);
        }
        let key = match key.filter(|_| security.has_key()) {
            Some(key) if wifi::is_valid_key(&key) => Some(key),
            Some(key) if is_raw_key(&key) => return Err(WifiRefusal::RawKey),
            None if !security.has_key() => None,
            _ => return Err(WifiRefusal::Password),
        };
        Ok(WifiNetwork { ssid, security, hidden, key })
    }

    /// The network a Wi-Fi QR code holds: `WIFI:T:WPA;S:name;P:password;H:true;;`, as
    /// Android, Windows and routers write it. The text comes from anyone's code.
    pub fn from_qr(text: &str) -> Result<Self, WifiRefusal> {
        let head = text.get(..5).filter(|head| head.eq_ignore_ascii_case("WIFI:"));
        let fields = qr_fields(&text[head.ok_or(WifiRefusal::NotWifi)?.len()..]);
        let field = |name: &str| fields.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, v)| v);
        let kind = field("T").map(|t| t.to_ascii_uppercase()).unwrap_or_default();
        // An EAP method or an identity is a login of one's own, whatever the type says.
        if kind.contains("EAP")
            || ["E", "I", "A", "PH2"].iter().any(|n| field(n).is_some_and(|v| !v.is_empty()))
        {
            return Err(WifiRefusal::Work);
        }
        let key = field("P").map(|key| Zeroizing::new(unquoted(key).to_owned()));
        let security = match kind.as_str() {
            "WPA" | "WPA2" | "WPA/WPA2" => WifiSecurity::Psk,
            "SAE" | "WPA3" => WifiSecurity::Sae,
            "WEP" => return Err(WifiRefusal::Wep),
            // Some codes leave the type out and still hold a password.
            "" if key.as_ref().is_some_and(|key| !key.is_empty()) => WifiSecurity::Psk,
            "" | "NOPASS" => WifiSecurity::Open,
            "OWE" => WifiSecurity::Owe,
            _ => return Err(WifiRefusal::NotWifi),
        };
        let ssid = field("S").map(|name| unquoted(name).as_bytes().to_vec()).unwrap_or_default();
        let hidden = field("H").is_some_and(|h| h.eq_ignore_ascii_case("true"));
        WifiNetwork::new(ssid, security, hidden, key)
    }

    pub fn ssid(&self) -> &[u8] {
        &self.ssid
    }

    pub fn security(&self) -> WifiSecurity {
        self.security
    }

    pub fn hidden(&self) -> bool {
        self.hidden
    }

    pub fn key(&self) -> Option<&str> {
        self.key.as_ref().map(|key| key.as_str())
    }

    pub(super) fn into_key(self) -> Option<Zeroizing<String>> {
        self.key
    }

    /// Its name as it's safe to show ([`shown_ssid`]).
    pub fn shown_name(&self) -> String {
        shown_ssid(&self.ssid)
    }
}

/// 64 hexadecimal digits: the key itself, which Android's own window doesn't take.
fn is_raw_key(key: &str) -> bool {
    key.len() == 64 && key.bytes().all(|b| b.is_ascii_hexdigit())
}

/// The `name:value` pairs of a code's text, up to the empty one that ends it. `\` keeps
/// the character after it from ending a value.
fn qr_fields(text: &str) -> Vec<(String, Zeroizing<String>)> {
    let mut fields = Vec::new();
    let mut chars = text.chars();
    let mut name = String::new();
    while let Some(c) = chars.next() {
        match c {
            ';' if name.is_empty() => break,
            // A word without a value.
            ';' => name.clear(),
            ':' => {
                let mut value = Zeroizing::new(String::new());
                while let Some(c) = chars.next() {
                    match c {
                        ';' => break,
                        '\\' => value.extend(chars.next()),
                        c => value.push(c),
                    }
                }
                fields.push((std::mem::take(&mut name), value));
            }
            c => name.push(c),
        }
    }
    fields
}

/// A value that's all hexadecimal digits may come in quotes, to say it's text.
fn unquoted(value: &str) -> &str {
    let inner = value.strip_prefix('"').and_then(|v| v.strip_suffix('"'));
    inner.filter(|v| !v.is_empty() && v.bytes().all(|b| b.is_ascii_hexdigit())).unwrap_or(value)
}

/// A network's name as it's safe to show: on one line, with a mark for each character that
/// can't be seen or that turns the text around, and for a space at either end, so it can't
/// pass for another name.
pub fn shown_ssid(ssid: &[u8]) -> String {
    let name = String::from_utf8_lossy(ssid);
    let inner = name.trim_start_matches(' ').len();
    let from = name.len() - inner;
    let to = name.trim_end_matches(' ').len();
    let at_an_end = |at: usize| at < from || at >= to;
    name.char_indices().map(|(at, c)| if is_unseen(c) || at_an_end(at) { '\u{FFFD}' } else { c }).collect()
}

fn is_unseen(c: char) -> bool {
    c.is_control()
        || (c.is_whitespace() && c != ' ')
        || matches!(
            c,
            '\u{AD}'
                | '\u{34F}'
                | '\u{61C}'
                | '\u{115F}'
                | '\u{1160}'
                | '\u{180B}'..='\u{180F}'
                | '\u{200B}'..='\u{200F}'
                | '\u{202A}'..='\u{202E}'
                | '\u{2060}'..='\u{206F}'
                | '\u{2800}'
                | '\u{3164}'
                | '\u{FE00}'..='\u{FE0F}'
                | '\u{FEFF}'
                | '\u{FFA0}'
                | '\u{FFF9}'..='\u{FFFB}'
                | '\u{E0000}'..='\u{E0FFF}'
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn qr(text: &str) -> Result<(String, WifiSecurity, bool, Option<String>), WifiRefusal> {
        WifiNetwork::from_qr(text)
            .map(|n| (n.shown_name(), n.security(), n.hidden(), n.key().map(str::to_owned)))
    }

    fn plain(
        name: &str,
        security: WifiSecurity,
        key: Option<&str>,
    ) -> (String, WifiSecurity, bool, Option<String>) {
        (name.to_owned(), security, false, key.map(str::to_owned))
    }

    #[test]
    fn reads_the_codes_android_windows_and_routers_write() {
        use WifiSecurity::{Open, Psk, Sae};
        for (text, want) in [
            ("WIFI:T:WPA;S:Cafe Lumen;P:correct horse;;", plain("Cafe Lumen", Psk, Some("correct horse"))),
            (
                "WIFI:S:Cafe Lumen;T:SAE;P:correct horse;H:false;;",
                plain("Cafe Lumen", Sae, Some("correct horse")),
            ),
            ("wifi:t:wpa;s:Cafe;p:12345678;;", plain("Cafe", Psk, Some("12345678"))),
            ("WIFI:S:Cafe;P:12345678;;", plain("Cafe", Psk, Some("12345678"))),
            ("WIFI:T:nopass;S:Station;P:;;", plain("Station", Open, None)),
            ("WIFI:S:Station;;", plain("Station", Open, None)),
            (
                r#"WIFI:T:WPA;S:a\;b\:c\,d\\e\";P:1\;2\:3\,4\\5;;"#,
                plain("a;b:c,d\\e\"", Psk, Some("1;2:3,4\\5")),
            ),
            ("WIFI:T:WPA;S:\"CAFE\";P:\"12345678\";;", plain("CAFE", Psk, Some("12345678"))),
            ("WIFI:T:WPA;S:\"Lumen\";P:12345678;;", plain("\"Lumen\"", Psk, Some("12345678"))),
            ("WIFI:x;T:WPA;S:Cafe;P:12345678;;", plain("Cafe", Psk, Some("12345678"))),
            // Without its end, and with more after it.
            ("WIFI:T:WPA;S:Cafe;P:12345678", plain("Cafe", Psk, Some("12345678"))),
            ("WIFI:T:WPA;S:Cafe;P:12345678;;S:Other;", plain("Cafe", Psk, Some("12345678"))),
        ] {
            assert_eq!(qr(text), Ok(want), "{text}");
        }
        assert!(qr("WIFI:T:WPA;S:Cafe;P:12345678;H:true;;").unwrap().2);
    }

    #[test]
    fn refuses_what_is_never_shared_and_broken_codes() {
        for (text, want) in [
            ("", WifiRefusal::NotWifi),
            ("WIFI", WifiRefusal::NotWifi),
            ("é", WifiRefusal::NotWifi),
            ("WIFé:", WifiRefusal::NotWifi),
            ("nectarlink://pair?x=1", WifiRefusal::NotWifi),
            ("WIFI:T:NEW;S:Cafe;P:12345678;;", WifiRefusal::NotWifi),
            ("WIFI:;;", WifiRefusal::Name),
            ("WIFI:T:WPA;P:12345678;;", WifiRefusal::Name),
            ("WIFI:T:WPA;S:Cafe;P:1234567;;", WifiRefusal::Password),
            ("WIFI:T:WPA;S:Cafe;;", WifiRefusal::Password),
            ("WIFI:T:WPA;S:Cafe;P:pässword1;;", WifiRefusal::Password),
            ("WIFI:T:WEP;S:Cafe;P:12345;;", WifiRefusal::Wep),
            ("WIFI:T:WPA2-EAP;S:Office;E:PEAP;I:ann;P:12345678;;", WifiRefusal::Work),
            ("WIFI:T:WPA;S:Office;I:ann;P:12345678;;", WifiRefusal::Work),
        ] {
            assert_eq!(qr(text), Err(want), "{text}");
        }
        assert_eq!(qr(&format!("WIFI:T:WPA;S:{};P:12345678;;", "x".repeat(33))), Err(WifiRefusal::Name));
        assert_eq!(qr(&format!("WIFI:T:WPA;S:Cafe;P:{};;", "aB".repeat(32))), Err(WifiRefusal::RawKey));
        assert_eq!(qr(&format!("WIFI:T:WPA;S:Cafe;P:{};;", "x".repeat(64))), Err(WifiRefusal::Password));
    }

    #[test]
    fn a_network_without_a_password_holds_none() {
        let key = Some(Zeroizing::new("12345678".to_owned()));
        for security in [WifiSecurity::Open, WifiSecurity::Owe] {
            assert_eq!(WifiNetwork::new(b"x".to_vec(), security, false, key.clone()).unwrap().key(), None);
        }
        assert_eq!(
            WifiNetwork::new(b"x".to_vec(), WifiSecurity::Sae, false, None),
            Err(WifiRefusal::Password)
        );
    }

    #[test]
    fn a_name_cant_pass_for_another_one() {
        assert_eq!(shown_ssid("Café 🐝 شبكة".as_bytes()), "Café 🐝 شبكة");
        assert_eq!(shown_ssid(b"Home\nPassword: x"), "Home\u{FFFD}Password: x");
        for hidden in
            ['\u{200B}', '\u{202E}', '\u{2066}', '\u{FEFF}', '\u{A0}', '\u{2028}', '\u{7F}', '\u{E0041}']
        {
            assert_eq!(shown_ssid(format!("Home{hidden}").as_bytes()), "Home\u{FFFD}", "{hidden:?}");
        }
        assert_eq!(shown_ssid(&[b'H', 0xFF]), "H\u{FFFD}");
        // A space at either end, and what only changes how the sign before it is drawn.
        assert_eq!(shown_ssid(b"Home "), "Home\u{FFFD}");
        assert_eq!(shown_ssid(b" My Home"), "\u{FFFD}My Home");
        assert_eq!(shown_ssid(b"  "), "\u{FFFD}\u{FFFD}");
        assert_eq!(shown_ssid("Home\u{FE0F}".as_bytes()), "Home\u{FFFD}");
    }

    #[test]
    fn nothing_prints_the_name_or_the_password() {
        let network = WifiNetwork::from_qr("WIFI:T:WPA;S:Cafe Lumen;P:correct horse;;").unwrap();
        let printed = format!("{network:?}");
        assert!(!printed.contains("Lumen") && !printed.contains("horse") && !printed.contains("67, 97"));
    }
}
