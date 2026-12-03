// SPDX-License-Identifier: MPL-2.0
//! The message envelope carried in every frame (protocol §3.1).

use ciborium::Value;
use serde::{Deserialize, Deserializer, Serialize, Serializer, de::DeserializeOwned};

use crate::{
    ErrorCode, ProtocolError,
    messages::{ErrorBody, types},
};

/// Maximum CBOR nesting depth accepted when scanning an envelope body.
const MAX_CBOR_DEPTH: usize = 128;

/// `{ t: type, id?: request id, re?: reply-to id, b?: body }`
///
/// The body is kept as validated raw CBOR bytes rather than a `ciborium::Value`
/// AST so sending and receiving control messages avoid intermediate tree
/// allocations and double serialization while staying 100% wire-identical.
#[derive(Clone, PartialEq)]
pub struct Envelope {
    pub t: String,
    pub id: Option<u64>,
    pub re: Option<u64>,
    b: Option<Vec<u8>>,
}

impl std::fmt::Debug for Envelope {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Envelope")
            .field("t", &self.t)
            .field("id", &self.id)
            .field("re", &self.re)
            .field("b_bytes", &self.b.as_ref().map(Vec::len))
            .finish()
    }
}

/// Serde compatibility shim for callers that embed `Envelope` in a serde type.
#[derive(Serialize, Deserialize)]
struct SerdeEnvelope {
    t: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    id: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    re: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    b: Option<Value>,
}

impl Serialize for Envelope {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let b = self.body_value().map_err(serde::ser::Error::custom)?;
        SerdeEnvelope { t: self.t.clone(), id: self.id, re: self.re, b }.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for Envelope {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = SerdeEnvelope::deserialize(deserializer)?;
        let b = match raw.b {
            Some(val) => {
                let mut bytes = Vec::new();
                ciborium::into_writer(&val, &mut bytes).map_err(serde::de::Error::custom)?;
                Some(bytes)
            }
            None => None,
        };
        Ok(Envelope { t: raw.t, id: raw.id, re: raw.re, b })
    }
}

impl Envelope {
    /// A message with a typed body.
    pub fn new<T: Serialize>(t: &str, body: &T) -> Result<Self, ProtocolError> {
        let mut b = Vec::new();
        ciborium::into_writer(body, &mut b).map_err(|e| ProtocolError::BadMessage(e.to_string()))?;
        Ok(Envelope { t: t.to_owned(), id: None, re: None, b: Some(b) })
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

    /// Whether the envelope carries a body (`b` present and non-null).
    pub fn has_body(&self) -> bool {
        self.b.is_some()
    }

    /// Decodes the raw CBOR body as a [`ciborium::Value`], if present.
    pub fn body_value(&self) -> Result<Option<Value>, ProtocolError> {
        match &self.b {
            Some(raw) => ciborium::from_reader(raw.as_slice())
                .map(Some)
                .map_err(|e| ProtocolError::BadMessage(format!("{}: {e}", self.t))),
            None => Ok(None),
        }
    }

    /// Appends a `(key, u32)` entry to a CBOR map body without materializing a `Value` AST.
    pub(crate) fn append_map_u32(&mut self, key: &str, val: u32) {
        let Some(raw) = self.b.as_mut() else { return };
        let Some(&first) = raw.first() else { return };
        if (first >> 5) != 5 {
            return;
        }
        let ai = first & 0x1f;
        if ai == 31 {
            // Indefinite-length map: insert before trailing 0xff break byte.
            if raw.last() == Some(&0xff) {
                raw.pop();
                write_cbor_text(raw, key);
                write_cbor_uint(raw, u64::from(val));
                raw.push(0xff);
            }
            return;
        }
        let mut pos = 1usize;
        let Ok(count) = read_cbor_arg(raw, &mut pos, ai) else { return };
        let Some(new_count) = count.checked_add(1) else { return };
        let mut new_head = Vec::with_capacity(9);
        write_cbor_head(&mut new_head, 5, new_count);
        if new_head.len() == pos {
            raw[..pos].copy_from_slice(&new_head);
        } else {
            raw.splice(..pos, new_head);
        }
        write_cbor_text(raw, key);
        write_cbor_uint(raw, u64::from(val));
    }

    /// Decodes the body. A missing body decodes as an empty map, so messages
    /// whose fields are all optional work without one.
    pub fn body<T: DeserializeOwned>(&self) -> Result<T, ProtocolError> {
        let slice = match &self.b {
            Some(raw) => raw.as_slice(),
            None => &[0xa0], // empty CBOR map `{}`
        };
        ciborium::from_reader(slice).map_err(|e| ProtocolError::BadMessage(format!("{}: {e}", self.t)))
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

    /// Appends the wire CBOR representation of this envelope into `out`.
    pub fn write_cbor(&self, out: &mut Vec<u8>) {
        let count = 1u8
            + u8::from(self.id.is_some())
            + u8::from(self.re.is_some())
            + u8::from(self.b.is_some());
        out.push(0xa0 | count);
        out.extend_from_slice(&[0x61, b't']);
        write_cbor_text(out, &self.t);
        if let Some(id) = self.id {
            out.extend_from_slice(&[0x62, b'i', b'd']);
            write_cbor_uint(out, id);
        }
        if let Some(re) = self.re {
            out.extend_from_slice(&[0x62, b'r', b'e']);
            write_cbor_uint(out, re);
        }
        if let Some(body) = &self.b {
            out.extend_from_slice(&[0x61, b'b']);
            out.extend_from_slice(body);
        }
    }

    pub fn to_cbor(&self) -> Vec<u8> {
        let cap = 24 + self.t.len() + self.b.as_ref().map_or(0, Vec::len);
        let mut out = Vec::with_capacity(cap);
        self.write_cbor(&mut out);
        out
    }

    pub fn from_cbor(bytes: &[u8]) -> Result<Self, ProtocolError> {
        let mut pos = 0usize;
        let head = read_byte(bytes, &mut pos)?;
        if (head >> 5) != 5 {
            return Err(bad("envelope must be a CBOR map"));
        }
        let ai = head & 0x1f;
        let indefinite = ai == 31;
        let pairs = if indefinite {
            0usize
        } else {
            let n = usize::try_from(read_cbor_arg(bytes, &mut pos, ai)?)
                .map_err(|_| bad("envelope map length overflow"))?;
            if n > (bytes.len() - pos) / 2 {
                return Err(bad("truncated envelope map"));
            }
            n
        };

        let mut t: Option<String> = None;
        let mut id: Option<u64> = None;
        let mut seen_id = false;
        let mut re: Option<u64> = None;
        let mut seen_re = false;
        let mut b: Option<Vec<u8>> = None;
        let mut seen_b = false;

        let mut idx = 0usize;
        loop {
            if indefinite {
                let next = peek_byte(bytes, pos)?;
                if next == 0xff {
                    break;
                }
            } else {
                if idx == pairs {
                    break;
                }
                idx += 1;
            }

            let key_head = peek_byte(bytes, pos)?;
            let key_major = key_head >> 5;
            if key_major == 3 {
                let key = read_cbor_text_slice_or_owned(bytes, &mut pos)?;
                match key.as_ref() {
                    "t" => {
                        if t.is_some() {
                            return Err(bad("duplicate field `t`"));
                        }
                        t = Some(read_cbor_text_owned(bytes, &mut pos)?);
                    }
                    "id" => {
                        if seen_id {
                            return Err(bad("duplicate field `id`"));
                        }
                        seen_id = true;
                        id = read_optional_u64(bytes, &mut pos)?;
                    }
                    "re" => {
                        if seen_re {
                            return Err(bad("duplicate field `re`"));
                        }
                        seen_re = true;
                        re = read_optional_u64(bytes, &mut pos)?;
                    }
                    "b" => {
                        if seen_b {
                            return Err(bad("duplicate field `b`"));
                        }
                        seen_b = true;
                        if peek_byte(bytes, pos)? == 0xf6 {
                            pos += 1;
                            b = None;
                        } else {
                            let val_start = pos;
                            skip_cbor_item(bytes, &mut pos, 1)?;
                            b = Some(bytes[val_start..pos].to_vec());
                        }
                    }
                    _ => {
                        skip_cbor_item(bytes, &mut pos, 1)?;
                    }
                }
            } else {
                // Unknown non-text key: validate key and value, then ignore.
                skip_cbor_item(bytes, &mut pos, 1)?;
                skip_cbor_item(bytes, &mut pos, 1)?;
            }
        }

        let Some(t) = t else {
            return Err(bad("missing field `t`"));
        };
        Ok(Envelope { t, id, re, b })
    }
}

fn bad(msg: &str) -> ProtocolError {
    ProtocolError::BadMessage(msg.to_owned())
}

fn write_cbor_head(out: &mut Vec<u8>, major: u8, val: u64) {
    let tag = major << 5;
    if val < 24 {
        out.push(tag | (val as u8));
    } else if val <= u64::from(u8::MAX) {
        out.push(tag | 24);
        out.push(val as u8);
    } else if val <= u64::from(u16::MAX) {
        out.push(tag | 25);
        out.extend_from_slice(&(val as u16).to_be_bytes());
    } else if val <= u64::from(u32::MAX) {
        out.push(tag | 26);
        out.extend_from_slice(&(val as u32).to_be_bytes());
    } else {
        out.push(tag | 27);
        out.extend_from_slice(&val.to_be_bytes());
    }
}

fn write_cbor_uint(out: &mut Vec<u8>, val: u64) {
    write_cbor_head(out, 0, val);
}

fn write_cbor_text(out: &mut Vec<u8>, s: &str) {
    write_cbor_head(out, 3, s.len() as u64);
    out.extend_from_slice(s.as_bytes());
}

fn peek_byte(bytes: &[u8], pos: usize) -> Result<u8, ProtocolError> {
    bytes.get(pos).copied().ok_or_else(|| bad("unexpected end of CBOR"))
}

fn read_byte(bytes: &[u8], pos: &mut usize) -> Result<u8, ProtocolError> {
    let b = peek_byte(bytes, *pos)?;
    *pos += 1;
    Ok(b)
}

fn read_slice<'a>(
    bytes: &'a [u8],
    pos: &mut usize,
    len: usize,
    err: &str,
) -> Result<&'a [u8], ProtocolError> {
    let end = (*pos).checked_add(len).ok_or_else(|| bad("length overflow"))?;
    let slice = bytes.get(*pos..end).ok_or_else(|| bad(err))?;
    *pos = end;
    Ok(slice)
}

fn read_cbor_arg(bytes: &[u8], pos: &mut usize, ai: u8) -> Result<u64, ProtocolError> {
    match ai {
        0..=23 => Ok(u64::from(ai)),
        24 => Ok(u64::from(read_byte(bytes, pos)?)),
        25 => {
            let slice = read_slice(bytes, pos, 2, "truncated u16")?;
            Ok(u64::from(u16::from_be_bytes([slice[0], slice[1]])))
        }
        26 => {
            let slice = read_slice(bytes, pos, 4, "truncated u32")?;
            Ok(u64::from(u32::from_be_bytes([slice[0], slice[1], slice[2], slice[3]])))
        }
        27 => {
            let slice = read_slice(bytes, pos, 8, "truncated u64")?;
            Ok(u64::from_be_bytes(slice.try_into().expect("8 bytes")))
        }
        _ => Err(bad("invalid CBOR additional info")),
    }
}

fn read_optional_u64(bytes: &[u8], pos: &mut usize) -> Result<Option<u64>, ProtocolError> {
    let head = read_byte(bytes, pos)?;
    if head == 0xf6 {
        return Ok(None);
    }
    if (head >> 5) != 0 {
        return Err(bad("expected unsigned integer"));
    }
    let ai = head & 0x1f;
    if ai == 31 {
        return Err(bad("indefinite integer"));
    }
    read_cbor_arg(bytes, pos, ai).map(Some)
}

fn read_cbor_text_slice_or_owned<'a>(
    bytes: &'a [u8],
    pos: &mut usize,
) -> Result<std::borrow::Cow<'a, str>, ProtocolError> {
    let head = read_byte(bytes, pos)?;
    debug_assert_eq!(head >> 5, 3);
    let ai = head & 0x1f;
    if ai != 31 {
        let len = usize::try_from(read_cbor_arg(bytes, pos, ai)?).map_err(|_| bad("text length overflow"))?;
        let slice = read_slice(bytes, pos, len, "truncated text string")?;
        let text = std::str::from_utf8(slice).map_err(|_| bad("invalid UTF-8 in text string"))?;
        return Ok(std::borrow::Cow::Borrowed(text));
    }
    let mut out = String::new();
    loop {
        let b = peek_byte(bytes, *pos)?;
        if b == 0xff {
            *pos += 1;
            return Ok(std::borrow::Cow::Owned(out));
        }
        let chunk_head = read_byte(bytes, pos)?;
        let chunk_ai = chunk_head & 0x1f;
        if (chunk_head >> 5) != 3 || chunk_ai == 31 {
            return Err(bad("invalid indefinite text string chunk"));
        }
        let len =
            usize::try_from(read_cbor_arg(bytes, pos, chunk_ai)?).map_err(|_| bad("text length overflow"))?;
        let slice = read_slice(bytes, pos, len, "truncated text chunk")?;
        let text = std::str::from_utf8(slice).map_err(|_| bad("invalid UTF-8 in text chunk"))?;
        out.push_str(text);
    }
}

fn read_cbor_text_owned(bytes: &[u8], pos: &mut usize) -> Result<String, ProtocolError> {
    if (peek_byte(bytes, *pos)? >> 5) != 3 {
        return Err(bad("expected CBOR text string"));
    }
    read_cbor_text_slice_or_owned(bytes, pos).map(std::borrow::Cow::into_owned)
}

fn skip_cbor_item(bytes: &[u8], pos: &mut usize, depth: usize) -> Result<(), ProtocolError> {
    if depth >= MAX_CBOR_DEPTH {
        return Err(bad("CBOR nesting too deep"));
    }
    let head = read_byte(bytes, pos)?;
    let major = head >> 5;
    let ai = head & 0x1f;
    match major {
        0 | 1 => {
            if ai == 31 {
                return Err(bad("indefinite integer"));
            }
            let _ = read_cbor_arg(bytes, pos, ai)?;
            Ok(())
        }
        2 => {
            if ai == 31 {
                loop {
                    let next = peek_byte(bytes, *pos)?;
                    if next == 0xff {
                        *pos += 1;
                        return Ok(());
                    }
                    let ch = read_byte(bytes, pos)?;
                    let cai = ch & 0x1f;
                    if (ch >> 5) != 2 || cai == 31 {
                        return Err(bad("invalid indefinite byte string chunk"));
                    }
                    let len =
                        usize::try_from(read_cbor_arg(bytes, pos, cai)?).map_err(|_| bad("length overflow"))?;
                    if bytes.len() - *pos < len {
                        return Err(bad("truncated byte string chunk"));
                    }
                    *pos += len;
                }
            }
            let len = usize::try_from(read_cbor_arg(bytes, pos, ai)?).map_err(|_| bad("length overflow"))?;
            if bytes.len() - *pos < len {
                return Err(bad("truncated byte string"));
            }
            *pos += len;
            Ok(())
        }
        3 => {
            if ai == 31 {
                loop {
                    let next = peek_byte(bytes, *pos)?;
                    if next == 0xff {
                        *pos += 1;
                        return Ok(());
                    }
                    let ch = read_byte(bytes, pos)?;
                    let cai = ch & 0x1f;
                    if (ch >> 5) != 3 || cai == 31 {
                        return Err(bad("invalid indefinite text string chunk"));
                    }
                    let len =
                        usize::try_from(read_cbor_arg(bytes, pos, cai)?).map_err(|_| bad("length overflow"))?;
                    let slice = read_slice(bytes, pos, len, "truncated text chunk")?;
                    std::str::from_utf8(slice).map_err(|_| bad("invalid UTF-8"))?;
                }
            }
            let len = usize::try_from(read_cbor_arg(bytes, pos, ai)?).map_err(|_| bad("length overflow"))?;
            let slice = read_slice(bytes, pos, len, "truncated text string")?;
            std::str::from_utf8(slice).map_err(|_| bad("invalid UTF-8"))?;
            Ok(())
        }
        4 => {
            if ai == 31 {
                loop {
                    if peek_byte(bytes, *pos)? == 0xff {
                        *pos += 1;
                        return Ok(());
                    }
                    skip_cbor_item(bytes, pos, depth + 1)?;
                }
            }
            let count = usize::try_from(read_cbor_arg(bytes, pos, ai)?).map_err(|_| bad("array overflow"))?;
            if count > bytes.len() - *pos {
                return Err(bad("truncated array"));
            }
            for _ in 0..count {
                skip_cbor_item(bytes, pos, depth + 1)?;
            }
            Ok(())
        }
        5 => {
            if ai == 31 {
                loop {
                    if peek_byte(bytes, *pos)? == 0xff {
                        *pos += 1;
                        return Ok(());
                    }
                    skip_cbor_item(bytes, pos, depth + 1)?;
                    skip_cbor_item(bytes, pos, depth + 1)?;
                }
            }
            let count = usize::try_from(read_cbor_arg(bytes, pos, ai)?).map_err(|_| bad("map overflow"))?;
            if count > (bytes.len() - *pos) / 2 {
                return Err(bad("truncated map"));
            }
            for _ in 0..count {
                skip_cbor_item(bytes, pos, depth + 1)?;
                skip_cbor_item(bytes, pos, depth + 1)?;
            }
            Ok(())
        }
        6 => {
            if ai == 31 {
                return Err(bad("indefinite tag"));
            }
            let _ = read_cbor_arg(bytes, pos, ai)?;
            skip_cbor_item(bytes, pos, depth + 1)
        }
        7 => match ai {
            0..=23 => Ok(()),
            24 => {
                let b = read_byte(bytes, pos)?;
                if b < 32 {
                    return Err(bad("invalid 1-byte simple value"));
                }
                Ok(())
            }
            25 => {
                if bytes.len() - *pos < 2 {
                    return Err(bad("truncated f16"));
                }
                *pos += 2;
                Ok(())
            }
            26 => {
                if bytes.len() - *pos < 4 {
                    return Err(bad("truncated f32"));
                }
                *pos += 4;
                Ok(())
            }
            27 => {
                if bytes.len() - *pos < 8 {
                    return Err(bad("truncated f64"));
                }
                *pos += 8;
                Ok(())
            }
            _ => Err(bad("invalid simple/float additional info")),
        },
        _ => unreachable!(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::messages::{DeviceInfo, DeviceKind, Hello, MirrorInput, Ping, PowerLevel, types};

    #[test]
    fn round_trips_through_cbor() {
        let env = Envelope::new(types::PING, &Ping { ts: 42 }).unwrap().with_id(7);
        let decoded = Envelope::from_cbor(&env.to_cbor()).unwrap();
        assert_eq!(decoded, env);
        assert_eq!(decoded.expect_body::<Ping>(types::PING).unwrap().ts, 42);
    }

    #[test]
    fn wire_bytes_match_ciborium_value_envelope() {
        #[derive(Serialize)]
        struct LegacyEnvelope {
            t: String,
            #[serde(skip_serializing_if = "Option::is_none")]
            id: Option<u64>,
            #[serde(skip_serializing_if = "Option::is_none")]
            re: Option<u64>,
            #[serde(skip_serializing_if = "Option::is_none")]
            b: Option<Value>,
        }

        let hello = Hello {
            proto: 0,
            min: 0,
            app: "0.1.7".into(),
            device: DeviceInfo {
                name: "Pixel".into(),
                kind: DeviceKind::Phone,
                os: "android".into(),
                os_ver: "15".into(),
                model: Some("Pixel 9".into()),
                accent: Some(0xFF112233),
                screen: None,
                install_id: None,
            },
            caps: vec!["core.ping".into(), "files.transfer".into()],
            power: PowerLevel::Elevated,
            localsend: None,
        };
        let env = Envelope::new(types::HELLO, &hello).unwrap().with_id(42).reply_to(Some(9));
        let legacy = LegacyEnvelope {
            t: types::HELLO.to_owned(),
            id: Some(42),
            re: Some(9),
            b: Some(Value::serialized(&hello).unwrap()),
        };
        let mut legacy_bytes = Vec::new();
        ciborium::into_writer(&legacy, &mut legacy_bytes).unwrap();
        assert_eq!(env.to_cbor(), legacy_bytes);

        let empty = Envelope::empty(types::OK).reply_to(Some(3));
        let legacy_empty =
            LegacyEnvelope { t: types::OK.to_owned(), id: None, re: Some(3), b: None };
        let mut legacy_empty_bytes = Vec::new();
        ciborium::into_writer(&legacy_empty, &mut legacy_empty_bytes).unwrap();
        assert_eq!(empty.to_cbor(), legacy_empty_bytes);

        // Also check mirror_input_envelope with session != 0.
        let touch = MirrorInput::Touch { action: crate::messages::TouchAction::Down, x: 0.5, y: 0.25 };
        let mi = crate::messages::mirror_input_envelope(&touch, 7).unwrap();
        let mut legacy_b = Value::serialized(&touch).unwrap();
        if let Value::Map(fields) = &mut legacy_b {
            fields.push((Value::Text("session".into()), Value::Integer(7.into())));
        }
        let legacy_mi = LegacyEnvelope {
            t: types::MIRROR_INPUT.to_owned(),
            id: None,
            re: None,
            b: Some(legacy_b),
        };
        let mut legacy_mi_bytes = Vec::new();
        ciborium::into_writer(&legacy_mi, &mut legacy_mi_bytes).unwrap();
        assert_eq!(mi.to_cbor(), legacy_mi_bytes);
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

    #[test]
    fn garbage_is_a_bad_message() {
        assert!(matches!(Envelope::from_cbor(&[0xff, 0x00, 0x13]), Err(ProtocolError::BadMessage(_))));
        // Deeply nested arrays must be rejected without overflowing the stack.
        let mut deep = vec![0xa2, 0x61, b't', 0x61, b'x', 0x61, b'b'];
        deep.extend(std::iter::repeat_n(0x81, 200));
        deep.push(0x00);
        assert!(matches!(Envelope::from_cbor(&deep), Err(ProtocolError::BadMessage(_))));

        // Crafted max-length CBOR text headers (u64::MAX / u32::MAX, both definite and
        // indefinite chunks, in keys, `t`, and `b`) must error cleanly without usize overflow.
        let crafted_cases: &[&[u8]] = &[
            // Map with key having u64::MAX text length.
            &[0xa1, 0x7b, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff],
            // Map with key having u32::MAX text length.
            &[0xa1, 0x7a, 0xff, 0xff, 0xff, 0xff],
            // Indefinite key text chunk with u64::MAX length.
            &[0xa1, 0x7f, 0x7b, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff],
            // Field `t` with u64::MAX text length.
            &[0xa1, 0x61, b't', 0x7b, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff],
            // Field `b` definite text string with u64::MAX length.
            &[0xa2, 0x61, b't', 0x61, b'x', 0x61, b'b', 0x7b, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff],
            // Field `b` indefinite text chunk with u64::MAX length.
            &[0xa2, 0x61, b't', 0x61, b'x', 0x61, b'b', 0x7f, 0x7b, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff],
            // Field `b` definite byte string with u64::MAX length.
            &[0xa2, 0x61, b't', 0x61, b'x', 0x61, b'b', 0x5b, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff],
        ];
        for case in crafted_cases {
            assert!(matches!(Envelope::from_cbor(case), Err(ProtocolError::BadMessage(_))));
        }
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
