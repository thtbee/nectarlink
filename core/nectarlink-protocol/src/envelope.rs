// SPDX-License-Identifier: MPL-2.0
//! The message envelope carried in every frame (protocol §3.1).

use ciborium::Value;
use serde::{Deserialize, Deserializer, Serialize, Serializer, de::DeserializeOwned};

use crate::{
    ErrorCode, ProtocolError,
    error::{decoding_error, value_error},
    messages::{ErrorBody, types},
};

/// `{ t: type, id?: request id, re?: reply-to id, b?: body }`
///
/// A body built here is kept as the CBOR it goes out as, so sending a message
/// doesn't build a `ciborium::Value` tree and then walk it again to write it.
/// The bytes are the ones every release up to 0.1.6 sends for the same
/// message. An envelope read from a peer is decoded exactly as those releases
/// decode it.
#[derive(Clone)]
pub struct Envelope {
    pub t: String,
    pub id: Option<u64>,
    pub re: Option<u64>,
    b: Option<Body>,
}

#[derive(Clone)]
enum Body {
    /// Built here: the CBOR that goes out.
    Encoded(Vec<u8>),
    /// Read from a peer.
    Decoded(Value),
}

/// The envelope as serde sees it, unchanged since the first release: every
/// envelope from a peer is read through this, so what older and newer peers
/// send is accepted or refused exactly as before.
#[derive(Serialize, Deserialize)]
#[serde(rename = "Envelope")]
struct Wire {
    t: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    id: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    re: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    b: Option<Value>,
}

impl From<Wire> for Envelope {
    fn from(wire: Wire) -> Self {
        Envelope { t: wire.t, id: wire.id, re: wire.re, b: wire.b.map(Body::Decoded) }
    }
}

impl Serialize for Envelope {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let b = self.body_value().map_err(serde::ser::Error::custom)?;
        Wire { t: self.t.clone(), id: self.id, re: self.re, b }.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for Envelope {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Wire::deserialize(deserializer).map(Envelope::from)
    }
}

/// Never prints the body, only its size: it can be a text or the clipboard (protocol v0 §11).
impl std::fmt::Debug for Envelope {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut encoded = Vec::new();
        if let Some(Body::Decoded(value)) = &self.b {
            // Writing a `Value` into a `Vec` can't fail.
            let _ = ciborium::into_writer(value, &mut encoded);
        }
        let bytes = match &self.b {
            None => None,
            Some(Body::Encoded(raw)) => Some(raw.len()),
            Some(Body::Decoded(_)) => Some(encoded.len()),
        };
        f.debug_struct("Envelope")
            .field("t", &self.t)
            .field("id", &self.id)
            .field("re", &self.re)
            .field("body_bytes", &bytes)
            .finish()
    }
}

/// Envelopes are equal when their headers and bodies are, however each body
/// is held.
impl PartialEq for Envelope {
    fn eq(&self, other: &Self) -> bool {
        (&self.t, self.id, self.re) == (&other.t, other.id, other.re)
            && matches!((self.body_value(), other.body_value()), (Ok(a), Ok(b)) if a == b)
    }
}

impl Envelope {
    /// A message with a typed body.
    pub fn new<T: Serialize>(t: &str, body: &T) -> Result<Self, ProtocolError> {
        Ok(Envelope { t: t.to_owned(), id: None, re: None, b: Some(Body::Encoded(encode_body(body)?)) })
    }

    /// A message without a body.
    pub fn empty(t: &str) -> Self {
        Envelope { t: t.to_owned(), id: None, re: None, b: None }
    }

    /// An `error` reply.
    pub fn error(code: ErrorCode, msg: impl Into<String>) -> Self {
        let body = ErrorBody { code, msg: Some(msg.into()) };
        Envelope::new(types::ERROR, &body).unwrap_or_else(|_| Envelope {
            t: types::ERROR.to_owned(),
            id: None,
            re: None,
            b: None,
        })
    }

    pub fn with_id(mut self, id: u64) -> Self {
        self.id = Some(id);
        self
    }

    pub fn reply_to(mut self, id: Option<u64>) -> Self {
        self.re = id;
        self
    }

    /// Whether there is a body. A `null` body from a peer counts as none, as
    /// it always has.
    pub fn has_body(&self) -> bool {
        self.b.is_some()
    }

    /// About how much memory the body takes while this envelope is kept, in bytes. For one
    /// from a peer that can be many times what came over the wire.
    pub fn memory(&self) -> usize {
        match &self.b {
            None => 0,
            Some(Body::Encoded(raw)) => raw.capacity(),
            Some(Body::Decoded(value)) => crate::weight::held(value),
        }
    }

    /// The body as a [`ciborium::Value`], for looking at it without a type.
    pub fn body_value(&self) -> Result<Option<Value>, ProtocolError> {
        match &self.b {
            None => Ok(None),
            Some(Body::Decoded(value)) => Ok(Some(value.clone())),
            Some(Body::Encoded(raw)) => self.parse(raw).map(Some),
        }
    }

    /// Decodes the body. A missing body decodes as an empty map, so messages
    /// whose fields are all optional work without one.
    /// Read in place: a large body isn't copied first.
    pub fn body<T: DeserializeOwned>(&self) -> Result<T, ProtocolError> {
        let parsed;
        let value = match &self.b {
            Some(Body::Decoded(value)) => value,
            Some(Body::Encoded(raw)) => {
                parsed = self.parse(raw)?;
                &parsed
            }
            None => {
                parsed = Value::Map(Vec::new());
                &parsed
            }
        };
        value
            .deserialized()
            .map_err(|e| ProtocolError::BadMessage(format!("{}: {}", self.t, value_error(&e))))
    }

    /// A body built here, read back the way a peer reads it.
    fn parse(&self, raw: &[u8]) -> Result<Value, ProtocolError> {
        ciborium::from_reader(raw)
            .map_err(|e| ProtocolError::BadMessage(format!("{}: {}", self.t, decoding_error(&e))))
    }

    /// Adds `key: value` to a map body, as pushing onto its `Value::Map` did
    /// before. A body that isn't a map is left alone.
    pub(crate) fn push_map_entry(&mut self, key: &str, value: u32) {
        match &mut self.b {
            Some(Body::Encoded(raw)) => push_encoded_map_entry(raw, key, value),
            Some(Body::Decoded(Value::Map(fields))) => {
                fields.push((Value::Text(key.into()), Value::Integer(value.into())));
            }
            _ => {}
        }
    }

    /// Checks the message type, turning a peer `error` into
    /// [`ProtocolError::Remote`].
    pub fn expect(&self, expected: &'static str) -> Result<(), ProtocolError> {
        if self.t == expected {
            return Ok(());
        }
        if self.t == types::ERROR {
            let err: ErrorBody = self.body()?;
            return Err(ProtocolError::Remote { code: err.code, msg: err.msg.unwrap_or_default() });
        }
        Err(ProtocolError::UnexpectedType { expected, got: self.t.clone() })
    }

    /// Like [`expect`](Self::expect), then decodes the body.
    pub fn expect_body<T: DeserializeOwned>(&self, expected: &'static str) -> Result<T, ProtocolError> {
        self.expect(expected)?;
        self.body()
    }

    /// Appends the envelope's CBOR to `out`: what serde writes for `Wire`,
    /// a map of the fields that are there, in this order.
    pub fn write_cbor(&self, out: &mut Vec<u8>) {
        let fields =
            1 + u64::from(self.id.is_some()) + u64::from(self.re.is_some()) + u64::from(self.b.is_some());
        put_head(out, MAP, fields);
        put_text(out, "t");
        put_text(out, &self.t);
        if let Some(id) = self.id {
            put_text(out, "id");
            put_head(out, UNSIGNED, id);
        }
        if let Some(re) = self.re {
            put_text(out, "re");
            put_head(out, UNSIGNED, re);
        }
        match &self.b {
            Some(Body::Encoded(raw)) => {
                put_text(out, "b");
                out.extend_from_slice(raw);
            }
            Some(Body::Decoded(value)) => {
                put_text(out, "b");
                // Writing a `Value` into a `Vec` can't fail.
                let _ = ciborium::into_writer(value, &mut *out);
            }
            None => {}
        }
    }

    pub fn to_cbor(&self) -> Vec<u8> {
        let body = match &self.b {
            Some(Body::Encoded(raw)) => raw.len(),
            _ => 0,
        };
        let mut out = Vec::with_capacity(32 + self.t.len() + body);
        self.write_cbor(&mut out);
        out
    }

    /// Reads an envelope from a peer. One that would take far more memory than its bytes is
    /// refused before anything is built.
    pub fn from_cbor(bytes: &[u8]) -> Result<Self, ProtocolError> {
        crate::weight::check(bytes)?;
        ciborium::from_reader::<Wire, _>(bytes)
            .map(Envelope::from)
            .map_err(|e| ProtocolError::BadMessage(decoding_error(&e)))
    }
}

const UNSIGNED: u8 = 0;
const TEXT: u8 = 3;
const MAP: u8 = 5;

/// A CBOR head with the shortest argument, as ciborium writes it.
fn put_head(out: &mut Vec<u8>, major: u8, arg: u64) {
    let major = major << 5;
    if arg < 24 {
        out.push(major | arg as u8);
    } else if let Ok(arg) = u8::try_from(arg) {
        out.extend_from_slice(&[major | 24, arg]);
    } else if let Ok(arg) = u16::try_from(arg) {
        out.push(major | 25);
        out.extend_from_slice(&arg.to_be_bytes());
    } else if let Ok(arg) = u32::try_from(arg) {
        out.push(major | 26);
        out.extend_from_slice(&arg.to_be_bytes());
    } else {
        out.push(major | 27);
        out.extend_from_slice(&arg.to_be_bytes());
    }
}

fn put_text(out: &mut Vec<u8>, text: &str) {
    put_head(out, TEXT, text.len() as u64);
    out.extend_from_slice(text.as_bytes());
}

/// The body older releases send for `body`. ciborium writes it straight from
/// the type unless the type has a sequence or map serde couldn't size up
/// front: ciborium writes that with an indefinite length, where the `Value`
/// older releases went through always wrote one. Such a body (none of ours
/// today) still goes through a `Value`, so the bytes stay the same.
fn encode_body<T: Serialize>(body: &T) -> Result<Vec<u8>, ProtocolError> {
    // Most bodies fit: one allocation instead of growing from empty.
    let mut raw = Vec::with_capacity(128);
    if ciborium::into_writer(body, &mut raw).is_ok() && has_definite_lengths(&raw) {
        return Ok(raw);
    }
    let value = Value::serialized(body).map_err(|e| ProtocolError::BadMessage(e.to_string()))?;
    raw.clear();
    // Writing a `Value` into a `Vec` can't fail.
    let _ = ciborium::into_writer(&value, &mut raw);
    Ok(raw)
}

/// Whether `raw`, CBOR that ciborium wrote here, is exactly one item with no
/// indefinite-length string, array or map in it. Anything unexpected counts
/// as no, which only means taking the `Value` path.
fn has_definite_lengths(raw: &[u8]) -> bool {
    let mut pos = 0usize;
    // Items still to read: the body, then the contents of each container.
    let mut items = 1usize;
    while items > 0 {
        items -= 1;
        let Some(&first) = raw.get(pos) else { return false };
        pos += 1;
        let info = first & 0x1f;
        let arg = match info {
            0..=23 => u64::from(info),
            24..=27 => {
                let width = 1usize << (info - 24);
                let Some(bytes) = raw.get(pos..pos + width) else { return false };
                pos += width;
                bytes.iter().fold(0u64, |acc, &b| (acc << 8) | u64::from(b))
            }
            // Indefinite lengths, breaks and reserved values.
            _ => return false,
        };
        let more = match first >> 5 {
            // Strings: skip their bytes.
            2 | 3 => {
                match usize::try_from(arg).ok().and_then(|len| pos.checked_add(len)) {
                    Some(end) if end <= raw.len() => pos = end,
                    _ => return false,
                }
                0
            }
            4 => match usize::try_from(arg) {
                Ok(n) => n,
                Err(_) => return false,
            },
            5 => match usize::try_from(arg).ok().and_then(|n| n.checked_mul(2)) {
                Some(n) => n,
                None => return false,
            },
            // A tag, then the item it tags.
            6 => 1,
            // Integers, simple values and floats: the head is all of it.
            _ => 0,
        };
        items = match items.checked_add(more) {
            // Every item takes at least a byte.
            Some(n) if n <= raw.len() - pos => n,
            _ => return false,
        };
    }
    pos == raw.len()
}

/// Adds `key: value` to the CBOR map in `raw`, writing the map's new length
/// as ciborium would.
fn push_encoded_map_entry(raw: &mut Vec<u8>, key: &str, value: u32) {
    let Some((count, head_len)) = definite_map_head(raw) else {
        // Bodies built here always have definite lengths; anything else takes
        // the slow path, with the same result.
        if let Ok(Value::Map(mut fields)) = ciborium::from_reader::<Value, _>(raw.as_slice()) {
            fields.push((Value::Text(key.into()), Value::Integer(value.into())));
            raw.clear();
            let _ = ciborium::into_writer(&Value::Map(fields), &mut *raw);
        }
        return;
    };
    let mut head = Vec::with_capacity(9);
    put_head(&mut head, MAP, count + 1);
    if head.len() == head_len {
        raw[..head_len].copy_from_slice(&head);
    } else {
        let entries = raw.split_off(head_len);
        raw.clear();
        raw.extend_from_slice(&head);
        raw.extend_from_slice(&entries);
    }
    put_text(raw, key);
    put_head(raw, UNSIGNED, u64::from(value));
}

/// The entry count and head length of a definite-length CBOR map.
fn definite_map_head(raw: &[u8]) -> Option<(u64, usize)> {
    let (&first, rest) = raw.split_first()?;
    if first >> 5 != MAP {
        return None;
    }
    let info = first & 0x1f;
    let width = match info {
        0..=23 => return Some((u64::from(info), 1)),
        24..=27 => 1usize << (info - 24),
        _ => return None,
    };
    let bytes = rest.get(..width)?;
    let count = bytes.iter().fold(0u64, |acc, &b| (acc << 8) | u64::from(b));
    // A map can't hold more entries than there are bytes.
    (count < raw.len() as u64).then_some((count, 1 + width))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::messages::{Ping, types};

    #[test]
    fn round_trips_through_cbor() {
        let env = Envelope::new(types::PING, &Ping { ts: 42 }).unwrap().with_id(7);
        let decoded = Envelope::from_cbor(&env.to_cbor()).unwrap();
        assert_eq!(decoded, env);
        assert_eq!(decoded.expect_body::<Ping>(types::PING).unwrap().ts, 42);
        assert_eq!(decoded.to_cbor(), env.to_cbor());
    }

    #[test]
    fn ignores_unknown_fields() {
        // A future peer adds an envelope key and a body field.
        let raw = Value::Map(vec![
            (Value::Text("t".into()), Value::Text("ping".into())),
            (Value::Text("future".into()), Value::Bool(true)),
            (
                Value::Text("b".into()),
                Value::Map(vec![
                    (Value::Text("ts".into()), Value::Integer(5.into())),
                    (Value::Text("extra".into()), Value::Text("ignored".into())),
                ]),
            ),
        ]);
        let mut bytes = Vec::new();
        ciborium::into_writer(&raw, &mut bytes).unwrap();
        let env = Envelope::from_cbor(&bytes).unwrap();
        assert_eq!(env.body::<Ping>().unwrap().ts, 5);
    }

    #[test]
    fn remote_errors_surface_through_expect() {
        let env = Envelope::error(ErrorCode::Denied, "nope").reply_to(Some(1));
        match env.expect(types::OK) {
            Err(ProtocolError::Remote { code, msg }) => {
                assert_eq!(code, ErrorCode::Denied);
                assert_eq!(msg, "nope");
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    /// Errors go in the log, and what a message says must not (protocol v0 §11).
    #[test]
    fn an_error_never_quotes_what_the_message_says() {
        #[derive(Debug, Deserialize)]
        #[serde(rename_all = "lowercase")]
        #[allow(dead_code)]
        enum Kind {
            One,
        }
        #[derive(Debug, Deserialize)]
        #[allow(dead_code)]
        struct Odd {
            kind: Kind,
        }
        let told = "see you `at` 7".repeat(1000);
        let number =
            Envelope::new("chat.message", &std::collections::BTreeMap::from([("ts", &told)])).unwrap();
        let variant = Envelope::new("x", &std::collections::BTreeMap::from([("kind", &told)])).unwrap();
        // As built here, and as read from a peer.
        for read in [false, true] {
            let as_read = |env: &Envelope| {
                if read { Envelope::from_cbor(&env.to_cbor()).unwrap() } else { env.clone() }
            };
            let errors =
                [as_read(&number).body::<Ping>().unwrap_err(), as_read(&variant).body::<Odd>().unwrap_err()];
            for error in errors.map(|e| e.to_string()) {
                assert!(!error.contains("see you") && error.len() < 200, "{error}");
            }
        }
        let error = as_error(number.body::<Ping>());
        assert!(error.starts_with("malformed message: chat.message: invalid type: string"), "{error}");
        // The names are ours.
        let error = as_error(Envelope::empty(types::PING).body::<Ping>());
        assert!(error.contains("missing field `ts`"), "{error}");

        // In the envelope itself.
        let mut bytes = Vec::new();
        let odd = Value::Map(vec![
            (Value::Text("t".into()), Value::Text("ping".into())),
            (Value::Text("id".into()), Value::Text(told)),
        ]);
        ciborium::into_writer(&odd, &mut bytes).unwrap();
        let error = as_error(Envelope::from_cbor(&bytes));
        assert!(!error.contains("see you") && error.len() < 200, "{error}");
    }

    fn as_error<T>(result: Result<T, ProtocolError>) -> String {
        result.err().expect("refused").to_string()
    }

    #[test]
    fn garbage_is_a_bad_message() {
        assert!(matches!(Envelope::from_cbor(&[0xff, 0x00, 0x13]), Err(ProtocolError::BadMessage(_))));
    }

    #[test]
    fn a_null_body_is_no_body() {
        let null = [0xa2, 0x61, b't', 0x62, b'o', b'k', 0x61, b'b', 0xf6];
        let env = Envelope::from_cbor(&null).unwrap();
        assert!(!env.has_body());
        assert_eq!(env.body_value().unwrap(), None);
        assert!(Envelope::new(types::OK, &Ping { ts: 1 }).unwrap().has_body());
        assert!(!Envelope::empty(types::OK).has_body());
    }

    #[test]
    fn bodies_serde_cant_size_still_get_lengths() {
        /// A sequence of unknown length, like an iterator without a size.
        struct List;
        impl Serialize for List {
            fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                use serde::ser::SerializeSeq;
                let mut seq = serializer.serialize_seq(None)?;
                seq.serialize_element(&1u8)?;
                seq.serialize_element("two")?;
                seq.end()
            }
        }
        /// A map of unknown length, like `#[serde(flatten)]` writes.
        struct Unsized;
        impl Serialize for Unsized {
            fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                use serde::ser::SerializeMap;
                let mut map = serializer.serialize_map(None)?;
                map.serialize_entry("list", &List)?;
                map.end()
            }
        }
        let mut direct = Vec::new();
        ciborium::into_writer(&Unsized, &mut direct).unwrap();
        assert_eq!(direct[0], 0xbf, "ciborium alone writes an indefinite length");
        let mut old = Vec::new();
        ciborium::into_writer(&Value::serialized(&Unsized).unwrap(), &mut old).unwrap();
        assert_eq!(old[0], 0xa1);
        let env = Envelope::new("x", &Unsized).unwrap();
        let Some(Body::Encoded(raw)) = &env.b else { panic!("a body built here is kept encoded") };
        assert_eq!(raw, &old);
    }

    #[test]
    fn indefinite_lengths_are_spotted() {
        let mut direct = Vec::new();
        ciborium::into_writer(&Ping { ts: 300 }, &mut direct).unwrap();
        assert!(has_definite_lengths(&direct));
        for indefinite in [
            &[0x9f, 0x01, 0xff][..],
            &[0xbf, 0x61, b'a', 0x01, 0xff],
            &[0x7f, 0x61, b'a', 0xff],
            &[0x5f, 0x41, 0x00, 0xff],
            &[0x81, 0x9f, 0xff],
            &[0xa1, 0x61, b'a', 0x9f, 0xff],
        ] {
            assert!(!has_definite_lengths(indefinite), "{indefinite:02x?}");
        }
        // Not exactly one item, or cut short.
        for odd in [&[][..], &[0x01, 0x02], &[0x82, 0x01], &[0x62, b'a'], &[0x19, 0x01], &[0x1c]] {
            assert!(!has_definite_lengths(odd), "{odd:02x?}");
        }
        for fine in [
            &[0x80][..],
            &[0xa0],
            &[0xf6],
            &[0xf9, 0x3c, 0x00],
            &[0xc2, 0x41, 0x01],
            &[0x83, 0x01, 0xa1, 0x61, b'k', 0x40, 0x1b, 0, 0, 0, 0, 0, 0, 0, 1],
        ] {
            assert!(has_definite_lengths(fine), "{fine:02x?}");
        }
    }

    #[test]
    fn map_entries_land_where_the_old_value_push_put_them() {
        // Counts on both sides of each head-size change.
        for count in [0usize, 1, 22, 23, 24, 255, 256] {
            let fields: Vec<(String, u32)> = (0..count).map(|i| (format!("k{i}"), i as u32)).collect();
            let map: std::collections::BTreeMap<String, u32> = fields.iter().cloned().collect();
            for value in [0u32, 23, 24, 70_000, u32::MAX] {
                let mut env = Envelope::new("x", &map).unwrap();
                env.push_map_entry("session", value);
                let mut old = Value::serialized(&map).unwrap();
                if let Value::Map(entries) = &mut old {
                    entries.push((Value::Text("session".into()), Value::Integer(value.into())));
                }
                let mut old_bytes = Vec::new();
                ciborium::into_writer(&old, &mut old_bytes).unwrap();
                let mut new_bytes = Vec::new();
                ciborium::into_writer(&env.body_value().unwrap().unwrap(), &mut new_bytes).unwrap();
                assert_eq!(new_bytes, old_bytes, "{count} entries, value {value}");
                assert_eq!(env.body_value().unwrap(), Some(old.clone()), "{count} entries, value {value}");
            }
        }
        // A body that isn't a map is left alone.
        let mut not_a_map = Envelope::new("x", &5u8).unwrap();
        not_a_map.push_map_entry("session", 1);
        assert_eq!(not_a_map.body_value().unwrap(), Some(Value::Integer(5.into())));
        // A decoded body gets the same entry.
        let mut decoded =
            Envelope::from_cbor(&Envelope::new("x", &Ping { ts: 1 }).unwrap().to_cbor()).unwrap();
        decoded.push_map_entry("session", 2);
        let mut built = Envelope::new("x", &Ping { ts: 1 }).unwrap();
        built.push_map_entry("session", 2);
        assert_eq!(decoded.to_cbor(), built.to_cbor());
    }

    #[test]
    fn debug_shows_the_size_of_the_body_and_not_what_it_says() {
        let env =
            Envelope::new("clip.set", &ErrorBody { code: ErrorCode::Denied, msg: Some("a secret".into()) })
                .unwrap()
                .with_id(4);
        let read = Envelope::from_cbor(&env.to_cbor()).unwrap();
        for env in [env, read] {
            let shown = format!("{env:?}");
            assert!(shown.contains("clip.set") && shown.contains("body_bytes: Some("), "{shown}");
            assert!(!shown.contains("secret") && !shown.contains("DENIED"), "{shown}");
        }
        assert!(format!("{:?}", Envelope::empty("ok")).contains("body_bytes: None"));
    }

    #[test]
    fn fuzz_frame_decode_arbitrary_bytes_10k() {
        let mut seed = 0x243F_6A88_85A3_08D3u64;
        let mut next_u64 = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };

        let mut buf = Vec::with_capacity(256);
        for _ in 0..10_000usize {
            let len = (next_u64() as usize) % 192;
            buf.clear();
            for _ in 0..len {
                buf.push((next_u64() & 0xFF) as u8);
            }
            if let Ok(Some((payload, _))) = crate::frame::decode_frame(&buf)
                && let Ok(env) = Envelope::from_cbor(payload)
            {
                let cbor = env.to_cbor();
                let round_tripped = Envelope::from_cbor(&cbor).unwrap();
                assert_eq!(round_tripped.t, env.t);
            }
            if let Ok(env) = Envelope::from_cbor(&buf) {
                let _ = env.expect(types::OK);
                let _ = env.expect_body::<Ping>(types::PING);
            }
        }
    }
}
