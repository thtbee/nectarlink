// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Windows' Wi-Fi profiles, the XML it keeps each saved network in: what one says about its
//! network, and the one for a network another device gave (#1781). The names in them come
//! from routers and other devices, so nothing is put in as it is.

use nectarlink_core::{WifiNetwork, WifiRefusal, WifiSecurity, Zeroizing, shown_ssid};

/// What a saved network is, as far as sharing it goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Shared(WifiSecurity),
    /// 802.1X: a login of the person's own.
    Work,
    /// WEP, a raw key, or something newer than this.
    ByHand,
}

/// A saved network, without its password.
#[derive(Clone, PartialEq, Eq)]
pub struct Profile {
    pub ssid: Vec<u8>,
    pub kind: Kind,
    pub hidden: bool,
}

/// Never prints the name.
impl std::fmt::Debug for Profile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Profile").field("kind", &self.kind).finish_non_exhaustive()
    }
}

/// Reads a profile. `None` when it isn't one, or it's for several networks.
pub fn read(xml: &str) -> Option<Profile> {
    let values = Values::of(xml)?;
    let mut names = values.all("SSIDConfig/SSID/hex");
    let ssid = match (names.next(), names.next()) {
        (Some(hex), None) => from_hex(hex)?,
        // Windows writes the hexadecimal name; a profile somebody added may leave it out.
        (None, _) => {
            let mut names = values.all("SSIDConfig/SSID/name");
            let name = names.next().filter(|_| names.next().is_none())?;
            name.as_bytes().to_vec()
        }
        _ => return None,
    };
    let hidden = values.one("SSIDConfig/nonBroadcast") == Some("true");
    Some(Profile { ssid, kind: kind(&values), hidden })
}

/// Every network a profile is for, and the kinds it joins: a company's can be for several
/// networks. `None` when it can't be read, or a name in it can't.
fn all_names(xml: &str) -> Option<(Vec<Vec<u8>>, Vec<Kind>)> {
    let values = Values::of(xml)?;
    let mut names: Vec<Option<Vec<u8>>> = Vec::new();
    for (path, text) in &values.0 {
        match path.as_str() {
            "SSIDConfig/SSID" => names.push(None),
            "SSIDConfig/SSID/hex" => *names.last_mut()? = Some(from_hex(text)?),
            // Beside the hexadecimal one it says the same, less exactly.
            "SSIDConfig/SSID/name" => {
                names.last_mut()?.get_or_insert_with(|| text.as_bytes().to_vec());
            }
            _ => {}
        }
    }
    let names: Option<Vec<_>> = names.into_iter().collect();
    let mut kinds = vec![kind(&values)];
    if is_mixed(&values) && kinds[0] == Kind::Shared(WifiSecurity::Psk) {
        kinds.push(Kind::Shared(WifiSecurity::Sae));
    }
    names.filter(|names| !names.is_empty()).map(|names| (names, kinds))
}

/// What's here already for a network.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Here {
    Nothing,
    /// That one, protected the same way.
    Same,
    /// One by that name, protected in another way, or in a way that can't be read.
    Other,
}

/// Compares a network with every saved profile, each its name and its XML, if there's any.
/// One that can't be read counts by its own name, which Windows takes from the network.
pub fn here<'a>(
    profiles: impl IntoIterator<Item = (&'a str, Option<&'a str>)>,
    ssid: &[u8],
    security: WifiSecurity,
) -> Here {
    let shown = shown_ssid(ssid);
    let mut found = Here::Nothing;
    for (profile, xml) in profiles {
        match xml.and_then(all_names) {
            Some((names, kinds)) if names.iter().any(|name| name == ssid) => {
                if kinds.contains(&Kind::Shared(security)) {
                    return Here::Same;
                }
                found = Here::Other;
            }
            None if profile == shown || profile.as_bytes() == ssid => found = Here::Other,
            _ => {}
        }
    }
    found
}

/// Whether it's for WPA2 and WPA3 mixed. Windows 11 writes that as WPA3 with this beside it.
fn is_mixed(values: &Values) -> bool {
    values.one("MSM/security/authEncryption/transitionMode") == Some("true")
        && values.one("MSM/security/authEncryption/authentication") == Some("WPA3SAE")
}

fn kind(values: &Values) -> Kind {
    const SECURITY: &str = "MSM/security/";
    let value = |name: &str| values.one(&format!("{SECURITY}{name}")).unwrap_or_default();
    let authentication = value("authEncryption/authentication");
    if value("authEncryption/useOneX") == "true"
        || values.has(&format!("{SECURITY}OneX"))
        || matches!(authentication, "WPA" | "WPA2" | "WPA3" | "WPA3ENT" | "WPA3ENT192")
    {
        return Kind::Work;
    }
    // Only a password as it was typed: `networkKey` is WEP's, or the 64-digit key.
    let typed = value("sharedKey/keyType") == "passPhrase";
    match authentication {
        "WPA2PSK" | "WPAPSK" if typed => Kind::Shared(WifiSecurity::Psk),
        "WPA3SAE" if typed && is_mixed(values) => Kind::Shared(WifiSecurity::Psk),
        "WPA3SAE" if typed => Kind::Shared(WifiSecurity::Sae),
        "open" if value("authEncryption/encryption") == "none" => Kind::Shared(WifiSecurity::Open),
        "OWE" => Kind::Shared(WifiSecurity::Owe),
        _ => Kind::ByHand,
    }
}

/// Why a profile's network can't be sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoNetwork {
    /// Windows gave the password encrypted, as it does to a program that isn't an
    /// administrator's: the call works all the same.
    Protected,
    Refused(WifiRefusal),
}

/// The network a profile read with its password holds.
pub fn network(xml: &str) -> Result<WifiNetwork, NoNetwork> {
    let refused = NoNetwork::Refused;
    let profile = read(xml).ok_or(refused(WifiRefusal::NotWifi))?;
    let security = match profile.kind {
        Kind::Shared(security) => security,
        Kind::Work => return Err(refused(WifiRefusal::Work)),
        Kind::ByHand => return Err(refused(WifiRefusal::RawKey)),
    };
    let mut key = None;
    if security.has_key() {
        let values = Values::of(xml).ok_or(refused(WifiRefusal::NotWifi))?;
        if values.one("MSM/security/sharedKey/protected") != Some("false") {
            return Err(NoNetwork::Protected);
        }
        key = values.one("MSM/security/sharedKey/keyMaterial").map(|key| key.to_owned().into());
    }
    WifiNetwork::new(profile.ssid, security, profile.hidden, key).map_err(refused)
}

/// The profile that adds `network` under `name`. Windows joins one with a password by itself;
/// one without only when the user picks it, or a stranger's network with a common name would do.
pub fn write(network: &WifiNetwork, name: &str) -> Zeroizing<String> {
    let (authentication, encryption) = match network.security() {
        // Also for WPA2 and WPA3 mixed: before Windows 11, `transitionMode` is passed over, and
        // WPA3 with it would be WPA3 only.
        WifiSecurity::Psk => ("WPA2PSK", "AES"),
        WifiSecurity::Sae => ("WPA3SAE", "AES"),
        WifiSecurity::Open => ("open", "none"),
        WifiSecurity::Owe => ("OWE", "AES"),
    };
    // Room for all of it: growing would leave a copy of the password behind.
    let mut xml = Writer(Zeroizing::new(String::with_capacity(4096)));
    xml.0.push_str("<?xml version=\"1.0\"?>\n");
    xml.0.push_str("<WLANProfile xmlns=\"http://www.microsoft.com/networking/WLAN/profile/v1\">");
    xml.text("name", name);
    xml.within("SSIDConfig", |xml| {
        xml.within("SSID", |xml| xml.text("hex", &to_hex(network.ssid())));
        xml.text("nonBroadcast", if network.hidden() { "true" } else { "false" });
    });
    xml.text("connectionType", "ESS");
    xml.text("connectionMode", if network.security().has_key() { "auto" } else { "manual" });
    xml.within("MSM", |xml| {
        xml.within("security", |xml| {
            xml.within("authEncryption", |xml| {
                xml.text("authentication", authentication);
                xml.text("encryption", encryption);
                xml.text("useOneX", "false");
            });
            if let Some(key) = network.key() {
                xml.within("sharedKey", |xml| {
                    xml.text("keyType", "passPhrase");
                    xml.text("protected", "false");
                    xml.text("keyMaterial", key);
                });
            }
        });
    });
    xml.0.push_str("</WLANProfile>\n");
    xml.0
}

struct Writer(Zeroizing<String>);

impl Writer {
    fn within(&mut self, tag: &str, inside: impl FnOnce(&mut Self)) {
        self.0.extend(["<", tag, ">"]);
        inside(self);
        self.0.extend(["</", tag, ">"]);
    }

    fn text(&mut self, tag: &str, text: &str) {
        self.within(tag, |xml| {
            for c in text.chars() {
                match c {
                    '&' => xml.0.push_str("&amp;"),
                    '<' => xml.0.push_str("&lt;"),
                    '>' => xml.0.push_str("&gt;"),
                    '"' => xml.0.push_str("&quot;"),
                    '\'' => xml.0.push_str("&apos;"),
                    c => xml.0.push(c),
                }
            }
        });
    }
}

fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02X}")).collect()
}

fn from_hex(hex: &str) -> Option<Vec<u8>> {
    let digits = hex.trim().as_bytes();
    if !digits.len().is_multiple_of(2) {
        return None;
    }
    let digit = |d: u8| char::from(d).to_digit(16);
    digits.chunks(2).map(|pair| Some((digit(pair[0])? * 16 + digit(pair[1])?) as u8)).collect()
}

/// The text of every element in a profile, by where it is under the root ("MSM/security").
/// One of them is the password, so all are wiped.
struct Values(Vec<(String, Zeroizing<String>)>);

impl Values {
    /// Reads as much XML as profiles have: elements with text, whose attributes don't matter.
    fn of(xml: &str) -> Option<Self> {
        let mut values = Vec::new();
        // The open elements, each with its place in `values`.
        let mut open: Vec<(String, usize)> = Vec::new();
        let mut rest = xml;
        while let Some(at) = rest.find('<') {
            let text = &rest[..at];
            if let Some((_, place)) = open.last() {
                let value: &mut (String, Zeroizing<String>) = &mut values[*place];
                value.1.push_str(&unescape(text)?);
            }
            rest = &rest[at + 1..];
            if let Some(comment) = rest.strip_prefix("!--") {
                rest = &comment[comment.find("-->")? + 3..];
                continue;
            }
            let end = rest.find('>')?;
            let tag = &rest[..end];
            rest = &rest[end + 1..];
            if tag.starts_with(['?', '!']) {
                continue;
            }
            if let Some(name) = tag.strip_prefix('/') {
                if open.pop()?.0 != name.trim_end() {
                    return None;
                }
                continue;
            }
            let name = tag.split(|c: char| c.is_whitespace() || c == '/').next()?.to_owned();
            let under_root = open.iter().skip(1).map(|(name, _)| name.as_str());
            let path: Vec<&str> = under_root.chain((!open.is_empty()).then_some(name.as_str())).collect();
            values.push((path.join("/"), Zeroizing::new(String::new())));
            if !tag.ends_with('/') {
                open.push((name, values.len() - 1));
            }
        }
        (open.is_empty() && !values.is_empty()).then_some(Values(values))
    }

    fn all<'a>(&'a self, path: &'a str) -> impl Iterator<Item = &'a str> {
        self.0.iter().filter(move |(at, _)| at == path).map(|(_, text)| text.as_str())
    }

    fn one(&self, path: &str) -> Option<&str> {
        self.0.iter().find(|(at, _)| at == path).map(|(_, text)| text.as_str())
    }

    fn has(&self, path: &str) -> bool {
        self.one(path).is_some()
    }
}

fn unescape(text: &str) -> Option<Zeroizing<String>> {
    let mut out = Zeroizing::new(String::with_capacity(text.len()));
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        let end = at + rest[at..].find(';')?;
        out.push(match &rest[at + 1..end] {
            "amp" => '&',
            "lt" => '<',
            "gt" => '>',
            "quot" => '"',
            "apos" => '\'',
            number => {
                let number = number.strip_prefix('#')?;
                let code = match number.strip_prefix(['x', 'X']) {
                    Some(hex) => u32::from_str_radix(hex, 16),
                    None => number.parse(),
                };
                char::from_u32(code.ok()?)?
            }
        });
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn saved(ssid: &str, security: &str) -> String {
        format!(
            r#"<?xml version="1.0"?>
<WLANProfile xmlns="http://www.microsoft.com/networking/WLAN/profile/v1">
	<name>Home 2</name>
	<SSIDConfig>
		<SSID>{ssid}</SSID>
	</SSIDConfig>
	<connectionType>ESS</connectionType>
	<connectionMode>auto</connectionMode>
	<MSM>
		<security>{security}</security>
	</MSM>
	<MacRandomization xmlns="http://www.microsoft.com/networking/WLAN/profile/v3">
		<enableRandomization>false</enableRandomization>
	</MacRandomization>
</WLANProfile>"#
        )
    }

    const HOME: &str = "<hex>486F6D65</hex><name>Home</name>";

    fn auth(authentication: &str, encryption: &str, one_x: bool) -> String {
        format!(
            "<authEncryption><authentication>{authentication}</authentication><encryption>{encryption}</encryption>\
             <useOneX>{one_x}</useOneX></authEncryption>"
        )
    }

    fn key(kind: &str, protected: bool, material: &str) -> String {
        format!(
            "<sharedKey><keyType>{kind}</keyType><protected>{protected}</protected><keyMaterial>{material}</keyMaterial></sharedKey>"
        )
    }

    #[test]
    fn reads_a_saved_network_with_its_password() {
        let xml =
            saved(HOME, &(auth("WPA2PSK", "AES", false) + &key("passPhrase", false, "a&amp;b &lt;cd&#62;")));
        assert_eq!(
            read(&xml).unwrap(),
            Profile { ssid: b"Home".to_vec(), kind: Kind::Shared(WifiSecurity::Psk), hidden: false }
        );
        let network = network(&xml).unwrap();
        assert_eq!((network.shown_name().as_str(), network.key()), ("Home", Some("a&b <cd>")));
    }

    /// Microsoft's "WPA3-Personal with transition mode profile sample".
    const MIXED: &str = r#"<?xml version="1.0"?>
<WLANProfile xmlns="http://www.microsoft.com/networking/WLAN/profile/v1">
    <name>SampleWpa3TransitionProfile</name>
    <SSIDConfig>
        <SSID>
            <name>SampleWpa3TransitionProfile</name>
        </SSID>
    </SSIDConfig>
    <connectionType>ESS</connectionType>
    <connectionMode>auto</connectionMode>
    <MSM>
        <security>
            <authEncryption>
                <authentication>WPA3SAE</authentication>
                <encryption>AES</encryption>
                <useOneX>false</useOneX>
                <transitionMode xmlns="http://www.microsoft.com/networking/WLAN/profile/v4">true</transitionMode>
            </authEncryption>
            <sharedKey>
                <keyType>passPhrase</keyType>
                <protected>false</protected>
                <keyMaterial>TestPassword1!</keyMaterial>
            </sharedKey>
        </security>
    </MSM>
</WLANProfile>"#;

    #[test]
    fn wpa2_and_wpa3_mixed_isnt_wpa3_only() {
        const NAME: &str = "SampleWpa3TransitionProfile";
        let mixed = network(MIXED).unwrap();
        assert_eq!((mixed.security(), mixed.key()), (WifiSecurity::Psk, Some("TestPassword1!")));
        let look = |xml: &str, security| here([(NAME, Some(xml))], NAME.as_bytes(), security);
        // It joins either kind.
        assert_eq!(look(MIXED, WifiSecurity::Psk), Here::Same);
        assert_eq!(look(MIXED, WifiSecurity::Sae), Here::Same);
        assert_eq!(look(MIXED, WifiSecurity::Open), Here::Other);

        let only = MIXED.replace(">true</transitionMode>", ">false</transitionMode>");
        assert_eq!(network(&only).unwrap().security(), WifiSecurity::Sae);
        assert_eq!(look(&only, WifiSecurity::Sae), Here::Same);
        assert_eq!(look(&only, WifiSecurity::Psk), Here::Other);

        // Saved here, every Windows joins it: with WPA2, which it has too.
        let written = write(&mixed, NAME);
        let values = Values::of(&written).unwrap();
        assert_eq!(values.one("MSM/security/authEncryption/authentication"), Some("WPA2PSK"));
        assert_eq!(network(&written), Ok(mixed));
        assert_eq!(look(&written, WifiSecurity::Psk), Here::Same);
    }

    #[test]
    fn an_encrypted_password_is_never_taken_for_the_password() {
        let secret = "01000000D08C9DDF0115D1118C7A00C04FC297EB01000000";
        let xml = saved(HOME, &(auth("WPA2PSK", "AES", false) + &key("passPhrase", true, secret)));
        assert_eq!(network(&xml), Err(NoNetwork::Protected));
        // Nor one that doesn't say.
        let xml = xml.replace("<protected>true</protected>", "");
        assert_eq!(network(&xml), Err(NoNetwork::Protected));
        // Read without it.
        let xml = saved(HOME, &auth("WPA2PSK", "AES", false));
        assert!(network(&xml).is_err());
    }

    #[test]
    fn work_networks_wep_and_raw_keys_stay_here() {
        let one_x =
            "<OneX xmlns=\"http://www.microsoft.com/networking/OneX/v1\"><authMode>user</authMode></OneX>";
        for (security, want) in [
            (auth("WPA2", "AES", true) + one_x, Kind::Work),
            (auth("WPA2PSK", "AES", true), Kind::Work),
            (auth("WPA2PSK", "AES", false) + one_x, Kind::Work),
            (auth("WPA3ENT192", "GCMP256", false), Kind::Work),
            (auth("open", "WEP", false) + &key("networkKey", false, "12345"), Kind::ByHand),
            (auth("shared", "WEP", false) + &key("networkKey", false, "12345"), Kind::ByHand),
            (auth("WPA2PSK", "AES", false) + &key("networkKey", false, &"ab".repeat(32)), Kind::ByHand),
            (auth("WPA9", "AES", false) + &key("passPhrase", false, "12345678"), Kind::ByHand),
            (auth("open", "none", false), Kind::Shared(WifiSecurity::Open)),
            (auth("OWE", "AES", false), Kind::Shared(WifiSecurity::Owe)),
            (
                auth("WPA3SAE", "AES", false) + &key("passPhrase", false, "12345678"),
                Kind::Shared(WifiSecurity::Sae),
            ),
        ] {
            let xml = saved(HOME, &security);
            assert_eq!(read(&xml).unwrap().kind, want, "{security}");
            assert_eq!(network(&xml).is_ok(), matches!(want, Kind::Shared(_)), "{security}");
        }
    }

    #[test]
    fn what_it_writes_reads_back_the_same_whatever_the_name() {
        for ssid in [
            "Cafe Lumen".as_bytes(),
            b"</hex><name>x</name>&amp;",
            "\"Bee's\" 🐝".as_bytes(),
            &[0xFF, 0x00, 0x3C],
        ] {
            for security in [WifiSecurity::Psk, WifiSecurity::Sae, WifiSecurity::Open, WifiSecurity::Owe] {
                let key = security.has_key().then(|| "<&\"'> 12345".to_owned().into());
                let given = WifiNetwork::new(ssid.to_vec(), security, true, key).unwrap();
                let xml = write(&given, &given.shown_name());
                assert_eq!(network(&xml), Ok(given.clone()));
                let values = Values::of(&xml).unwrap();
                assert_eq!(values.one("name"), Some(given.shown_name().as_str()));
                let joins = if security.has_key() { "auto" } else { "manual" };
                assert_eq!(values.one("connectionMode"), Some(joins));
            }
        }
    }

    #[test]
    fn every_name_in_every_profile_counts() {
        let psk = auth("WPA2PSK", "AES", false) + &key("passPhrase", true, "x");
        let home = saved(HOME, &psk);
        let company = saved(
            "<hex>41</hex></SSID><SSID><hex>4F6666696365</hex><name>Office</name></SSID><SSID><name>Guests</name>",
            &auth("WPA2", "AES", true),
        );
        let broken = "<WLANProfile>";
        let all = [
            ("Home 2", Some(home.as_str())),
            ("Staff", Some(&company)),
            ("Lab", Some(broken)),
            ("Attic", None),
        ];
        let look = |ssid: &str, security| here(all, ssid.as_bytes(), security);
        assert_eq!(look("Home", WifiSecurity::Psk), Here::Same);
        assert_eq!(look("Home", WifiSecurity::Open), Here::Other);
        for name in ["A", "Office", "Guests", "Lab", "Attic"] {
            assert_eq!(look(name, WifiSecurity::Psk), Here::Other, "{name}");
        }
        for name in ["Cafe", "Staff", "Home 2"] {
            assert_eq!(look(name, WifiSecurity::Psk), Here::Nothing, "{name}");
        }
    }

    #[test]
    fn what_isnt_one_networks_profile_is_no_network() {
        let two = "<hex>486F6D65</hex></SSID><SSID><hex>41</hex>";
        for xml in [
            "",
            "<",
            "<a>",
            "<a></b>",
            "<a>&nope;</a>",
            "<WLANProfile></WLANProfile>",
            &saved("<hex>486F6D6</hex>", ""),
            &saved("<hex>4é</hex>", ""),
            &saved(two, ""),
        ] {
            assert_eq!(read(xml), None, "{xml}");
        }
        assert_eq!(read(&saved("<name>Home</name>", "")).unwrap().ssid, b"Home");
        let printed = format!("{:?}", read(&saved(HOME, "")).unwrap());
        assert!(!printed.contains("Home") && !printed.contains("72"));
    }
}
