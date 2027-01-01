// SPDX-License-Identifier: MPL-2.0
//! How much memory a message takes once it's read ([`check`]).
//!
//! The frame limit counts bytes on the wire. Read into a [`Value`] tree, an item of one byte
//! can take 128: a list with one entry has room for four. So a large frame is read through
//! once without keeping anything, and refused when its tree would be over [`MAX_TREE`].
//!
//! Real messages stay well below it. Their lists hold maps with named fields, which come to
//! about 22 times their bytes at the very most, so even a frame filled to its limit with
//! those is taken. The tests build the largest ones.

use std::mem::size_of;

use ciborium::Value;
use serde::{
    Deserialize, Deserializer,
    de::{EnumAccess, Error, MapAccess, SeqAccess, VariantAccess, Visitor},
};

use crate::ProtocolError;

/// The most memory one message's tree may take.
const MAX_TREE: usize = 32 << 20;
/// No tree takes more than this for each byte of its frame.
const MOST_PER_BYTE: usize = 4 * size_of::<Value>();
/// What an allocation takes beside its content, roughly.
const ALLOCATION: usize = 16;

/// Refuses CBOR whose tree would take more than [`MAX_TREE`]. What isn't valid CBOR passes:
/// the decoder refuses it at the same place, with its own words.
pub(crate) fn check(bytes: &[u8]) -> Result<(), ProtocolError> {
    // Too small to get there: nearly every message.
    if bytes.len() <= MAX_TREE / MOST_PER_BYTE {
        return Ok(());
    }
    match weigh(bytes) {
        Some(weight) if weight > MAX_TREE => {
            Err(ProtocolError::BadMessage("it would take too much memory".into()))
        }
        _ => Ok(()),
    }
}

/// What the first item in `bytes` takes as a [`Value`], without the value itself. `None` for
/// invalid CBOR. Read with the decoder that builds the tree, so both see the same items.
fn weigh(bytes: &[u8]) -> Option<usize> {
    ciborium::from_reader::<Weight, _>(bytes).ok().map(|weight| weight.0)
}

/// What `value` holds outside itself, in bytes, as it is in memory now.
pub(crate) fn held(value: &Value) -> usize {
    let own = |room: usize, size: usize| if room == 0 { 0 } else { room.saturating_mul(size) + ALLOCATION };
    match value {
        Value::Bytes(bytes) => own(bytes.capacity(), 1),
        Value::Text(text) => own(text.capacity(), 1),
        Value::Tag(_, item) => own(1, size_of::<Value>()) + held(item),
        Value::Array(items) => {
            items.iter().map(held).fold(own(items.capacity(), size_of::<Value>()), usize::saturating_add)
        }
        Value::Map(entries) => entries
            .iter()
            .map(|(key, value)| held(key).saturating_add(held(value)))
            .fold(own(entries.capacity(), size_of::<(Value, Value)>()), usize::saturating_add),
        _ => 0,
    }
}

/// What a [`Value`] holds outside itself, in bytes.
struct Weight(usize);

impl Weight {
    fn of_bytes(len: usize) -> Self {
        Weight(if len == 0 { 0 } else { len + ALLOCATION })
    }

    /// A list that grew one by one to `len` entries of `size` bytes, holding `inside`.
    fn of_list(len: usize, size: usize, inside: usize) -> Self {
        let room = if len == 0 { 0 } else { len.next_power_of_two().max(4) };
        Weight(room.saturating_mul(size).saturating_add(inside))
    }
}

impl<'de> Deserialize<'de> for Weight {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(Weigh)
    }
}

/// Takes all that `Value`'s own visitor does, and keeps only the sizes.
struct Weigh;

impl<'de> Visitor<'de> for Weigh {
    type Value = Weight;

    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("a valid CBOR item")
    }

    fn visit_bool<E: Error>(self, _: bool) -> Result<Weight, E> {
        Ok(Weight(0))
    }

    fn visit_i64<E: Error>(self, _: i64) -> Result<Weight, E> {
        Ok(Weight(0))
    }

    fn visit_u64<E: Error>(self, _: u64) -> Result<Weight, E> {
        Ok(Weight(0))
    }

    fn visit_i128<E: Error>(self, _: i128) -> Result<Weight, E> {
        Ok(Weight(0))
    }

    fn visit_u128<E: Error>(self, _: u128) -> Result<Weight, E> {
        Ok(Weight(0))
    }

    fn visit_f64<E: Error>(self, _: f64) -> Result<Weight, E> {
        Ok(Weight(0))
    }

    fn visit_none<E: Error>(self) -> Result<Weight, E> {
        Ok(Weight(0))
    }

    fn visit_unit<E: Error>(self) -> Result<Weight, E> {
        Ok(Weight(0))
    }

    fn visit_str<E: Error>(self, text: &str) -> Result<Weight, E> {
        Ok(Weight::of_bytes(text.len()))
    }

    fn visit_bytes<E: Error>(self, bytes: &[u8]) -> Result<Weight, E> {
        Ok(Weight::of_bytes(bytes.len()))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut items: A) -> Result<Weight, A::Error> {
        let (mut len, mut inside) = (0usize, 0usize);
        while let Some(Weight(item)) = items.next_element()? {
            len += 1;
            inside = inside.saturating_add(item);
        }
        Ok(Weight::of_list(len, size_of::<Value>(), inside))
    }

    fn visit_map<A: MapAccess<'de>>(self, mut entries: A) -> Result<Weight, A::Error> {
        let (mut len, mut inside) = (0usize, 0usize);
        while let Some((Weight(key), Weight(value))) = entries.next_entry()? {
            len += 1;
            inside = inside.saturating_add(key).saturating_add(value);
        }
        Ok(Weight::of_list(len, size_of::<(Value, Value)>(), inside))
    }

    /// A tag, as ciborium hands one over: its number, then the item in a box.
    fn visit_enum<A: EnumAccess<'de>>(self, tagged: A) -> Result<Weight, A::Error> {
        struct Tagged;

        impl<'de> Visitor<'de> for Tagged {
            type Value = Weight;

            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a valid CBOR item")
            }

            fn visit_seq<A: SeqAccess<'de>>(self, mut parts: A) -> Result<Weight, A::Error> {
                let _tag: u64 = parts.next_element()?.ok_or_else(|| A::Error::custom("expected tag"))?;
                let Weight(item) = parts.next_element()?.ok_or_else(|| A::Error::custom("expected val"))?;
                Ok(Weight(item.saturating_add(size_of::<Value>() + ALLOCATION)))
            }
        }

        let (_name, item): (String, _) = tagged.variant()?;
        item.tuple_variant(2, Tagged)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Envelope, MAX_FRAME_LEN, messages::*};

    /// An envelope with `extra` in a field this version doesn't know, filled up to the frame limit.
    fn stuffed(unit: &[u8], units: usize) -> Vec<u8> {
        // { t: "ping", b: { x: [ unit, unit, .. ] } }
        let mut out =
            vec![0xa2, 0x61, b't', 0x64, b'p', b'i', b'n', b'g', 0x61, b'b', 0xa1, 0x61, b'x', 0x9a];
        out.extend_from_slice(&u32::try_from(units).unwrap().to_be_bytes());
        for _ in 0..units {
            out.extend_from_slice(unit);
        }
        assert!(out.len() <= MAX_FRAME_LEN);
        out
    }

    fn refused(frame: &[u8]) -> bool {
        // Valid CBOR, so nothing else is wrong with it.
        assert!(weigh(frame).is_some());
        Envelope::from_cbor(frame).is_err()
    }

    /// Lists in lists, each a byte on the wire: what every depth and shape comes down to.
    #[test]
    fn a_frame_that_would_take_far_more_than_its_bytes_is_refused() {
        let room = MAX_FRAME_LEN - 32;
        let mut chain = vec![0x81; 200];
        chain.push(0x80);
        let mut open_chain = vec![0x9f; 200];
        open_chain.extend_from_slice(&[0xff; 200]);
        let mut tags = vec![0xc6; 200];
        tags.push(0x00);
        // Maps in the place of a key and of a value.
        let maps = [0xa1, 0xa1, 0x00, 0x00, 0xa1, 0x00, 0x00];
        for unit in [&chain[..], &open_chain[..], &tags[..], &maps[..], &[0x81, 0x00], &[0xa1, 0x00, 0x00]] {
            let frame = stuffed(unit, room / unit.len());
            assert!(refused(&frame), "{:02x?}", &unit[..2]);
            // The same in a small frame is only odd.
            assert!(!refused(&stuffed(unit, 1000 / unit.len())), "{:02x?}", &unit[..2]);
        }
        // Outside the body too.
        let mut beside = vec![0xa2, 0x61, b't', 0x61, b'x', 0x61, b'y', 0x9a];
        beside.extend_from_slice(&u32::try_from(room / 2).unwrap().to_be_bytes());
        beside.extend_from_slice(&[0x81, 0x00].repeat(room / 2));
        assert!(refused(&beside));
    }

    #[test]
    fn a_frame_under_the_size_thats_looked_at_never_goes_over() {
        let frame = stuffed(&[0x81], 1);
        assert!(weigh(&frame).is_none(), "cut off, so the decoder says what's wrong");
        for unit in [&[0x81, 0x80][..], &[0xa1, 0x80, 0x80], &[0xc6, 0x00], &[0x80], &[0x61, b'a']] {
            let units = (MAX_TREE / MOST_PER_BYTE - 32) / unit.len();
            let frame = stuffed(unit, units);
            assert!(weigh(&frame).unwrap() <= MAX_TREE, "{unit:02x?}");
        }
    }

    #[test]
    fn a_message_knows_what_it_holds() {
        assert_eq!(held(&Value::Null), 0);
        // About what was weighed before it was built, for every shape.
        for unit in
            [&[0x81, 0x00][..], &[0xa1, 0x00, 0x00], &[0xc6, 0x00], &[0x63, b'a', b'b', b'c'], &[0x00]]
        {
            let frame = stuffed(unit, 10_000);
            let (weighed, holds) = (weigh(&frame).unwrap(), Envelope::from_cbor(&frame).unwrap().memory());
            assert!(holds >= 10_000 * size_of::<Value>(), "{unit:02x?}: {holds}");
            assert!(holds <= weighed * 2 && weighed <= holds * 2, "{unit:02x?}: {weighed}, {holds}");
        }
        assert_eq!(Envelope::empty("ping").memory(), 0);
        assert!(Envelope::new("ok", &"text").unwrap().memory() > 0);
    }

    /// `body` is read, with at least half the room to spare.
    fn taken<T: serde::Serialize + serde::de::DeserializeOwned + PartialEq>(what: &str, t: &str, body: &T) {
        let frame = Envelope::new(t, body).unwrap().with_id(7).to_cbor();
        assert!(frame.len() <= MAX_FRAME_LEN, "{what} fits in a frame: {}", frame.len());
        let weight = weigh(&frame).unwrap();
        assert!(weight <= MAX_TREE / 2, "{what}: {weight} bytes from {}", frame.len());
        assert!(Envelope::from_cbor(&frame).unwrap().body::<T>().unwrap() == *body, "{what}");
    }

    #[test]
    fn the_largest_real_messages_are_taken() {
        // Every row and column a page may have, in the shortest text they take.
        let columns = |n: usize, value: &str| -> BackupColumns {
            (0..n).map(|i| (format!("c{i}"), value.to_owned())).collect()
        };
        let row = |id, cols, addrs, parts| BackupRow { id, cols, addrs, parts };
        let rows = (1..=i64::from(backup::MAX_PAGE))
            .map(|id| row(id, columns(backup::MAX_COLUMNS, "1"), Vec::new(), Vec::new()))
            .collect();
        taken("backup rows", "ok", &BackupList { rows });
        let part = |id| BackupPartRow { id, cols: columns(9, "text") };
        let rows = (1..=i64::from(backup::MAX_PAGE))
            .map(|id| row(id, columns(33, "7"), vec![columns(5, "137"); 6], (1..=5).map(part).collect()))
            .collect();
        taken("picture messages", "ok", &BackupList { rows });

        let message = |n: usize| NotificationChatMessage {
            sender: Some("Ana".into()),
            text: format!("Message {n}"),
            time: 1_760_000_000_000,
            self_sent: n.is_multiple_of(2),
            avatar: None,
        };
        let items = (0..notify_limits::SNAPSHOT_ITEMS)
            .map(|n| Notification {
                key: format!("0|com.chat|{n}|null|10123"),
                app: "com.chat".into(),
                app_name: "Chat".into(),
                title: Some("Ana".into()),
                text: Some("Are you coming?".into()),
                sub: None,
                when: 1_760_000_000_000,
                actions: vec![NotificationAction { id: "0".into(), title: "Reply".into(), reply: true }; 3],
                silent: false,
                sounded: true,
                lock_screen: Default::default(),
                ongoing: false,
                icon: None,
                image: None,
                live: None,
                conversation: Some(NotificationConversation {
                    v: 1,
                    id: Some(format!("0|{n}")),
                    unnamed: false,
                    title: "Ana".into(),
                    group: true,
                    avatar: None,
                    messages: (0..notify_limits::CONVERSATION_MESSAGES).map(message).collect(),
                }),
            })
            .collect();
        taken("notifications", types::NOTIFY_SNAPSHOT, &NotifySnapshot { items });

        let files = (0..files::MAX_FILES)
            .map(|n| FileEntry {
                name: format!("IMG_{n}.jpg"),
                size: 4_000_000,
                folder: Some("Trip/Day 1".into()),
                blake3: Some("ab".repeat(32)),
            })
            .collect();
        let offer = FilesOffer {
            id: "t1".into(),
            files,
            recording: false,
            markers: Vec::new(),
            open_on_arrival: false,
            share_on_arrival: false,
        };
        taken("files", files::OFFER, &offer);
        taken("files' progress", "ok", &FilesAccept { have: vec![u64::MAX; files::MAX_FILES] });

        let apps = (0..mirror::MAX_ALL_APPS)
            .map(|n| PhoneApp {
                pkg: format!("com.example.app{n}"),
                label: format!("App {n}"),
                icon: None,
                icon_rev: Some("0a1b2c3d4e5f6789".into()),
                user_id: Some(10),
                profile_kind: Some("work".into()),
                off: true,
                system: true,
                removed: true,
                no_launcher: true,
            })
            .collect();
        taken("apps", types::MIRROR_APPS, &PhoneApps { apps });
        let icons = (0..mirror::MAX_ICON_BATCH)
            .map(|n| PhoneAppIcon {
                pkg: format!("com.example.app{n}"),
                user_id: Some(10),
                rev: Some("f".repeat(32)),
                png: Some(vec![0xff; mirror::MAX_HD_ICON_BYTES]),
            })
            .collect();
        taken("app icons", types::MIRROR_APP_ICONS_LIST, &AppIconsList { icons });
    }

    /// Lists without a count of their own end with the frame, so a full one is taken too.
    #[test]
    fn a_full_frame_of_short_entries_is_taken() {
        #[derive(PartialEq, serde::Serialize, serde::Deserialize)]
        struct Entry {
            name: String,
            size: u64,
            time: u64,
            kind: u8,
            read: bool,
        }
        let entry = |n: u64| Entry { name: format!("{n}"), size: 1, time: 1, kind: 1, read: true };
        let mut entries: Vec<Entry> = (0..28_000).map(entry).collect();
        while Envelope::new("ok", &entries).unwrap().to_cbor().len() > MAX_FRAME_LEN {
            entries.truncate(entries.len() - 100);
        }
        let frame = Envelope::new("ok", &entries).unwrap().to_cbor();
        assert!(frame.len() > MAX_FRAME_LEN * 9 / 10, "{}", frame.len());
        assert!(Envelope::from_cbor(&frame).unwrap().body::<Vec<Entry>>().unwrap() == entries);
        // Bytes take what they are.
        let picture = Envelope::new("ok", &serde_bytes::Bytes::new(&vec![7; MAX_FRAME_LEN - 64])).unwrap();
        assert!(Envelope::from_cbor(&picture.to_cbor()).is_ok());
    }
}
