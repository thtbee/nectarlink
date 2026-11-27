// SPDX-License-Identifier: GPL-3.0-or-later
//! The contacts of this computer, to use next to the phone's: for the people a new
//! message suggests, and for the name and picture of a caller or a conversation the phone
//! knows no name for.
//!
//! Two sources, both off until asked for in Settings:
//! - the system address book (the Mac's Contacts, which macOS asks about once);
//! - a vCard file (`.vcf`), or a folder of them, which any address book can export and
//!   which works the same on every system.
//!
//! Numbers are matched by their last digits ([`crate::messages::digits`]), so `+33 6 12 34
//! 56 78`, `06 12 34 56 78` and `06-12-34-56-78` are one number. A contact the phone also
//! has is one person (the phone's name wins); the others are added.

use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::Mutex,
    time::{Duration, Instant},
};

use nectarlink_core::{Contact, ContactNumber};

use crate::{messages::digits, state::Changes};

/// Pictures bigger than this are left out: a thumbnail is a few KiB.
const MAX_PHOTO_BYTES: usize = 256 * 1024;
/// How many contacts are kept from all the sources.
const MAX_CONTACTS: usize = 50_000;
/// How many `.vcf` files, at most, a folder is read for, and how deep.
const MAX_FILES: usize = 20_000;
const MAX_DEPTH: usize = 3;
/// A file bigger than this isn't read (a vCard with pictures is a few MiB at most).
const MAX_FILE_BYTES: u64 = 128 * 1024 * 1024;
/// How old the list may be before opening the Calls or Messages page reads it again.
const STALE_AFTER: Duration = Duration::from_secs(10 * 60);

/// A contact of this computer, with its picture saved as a file.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub contact: Contact,
    pub photo: Option<PathBuf>,
}

/// Who a number belongs to.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    pub name: String,
    pub photo: Option<PathBuf>,
}

/// A contact as shown: the phone's, this computer's, or one both have.
#[derive(Debug, Clone, PartialEq)]
pub struct Merged {
    pub contact: Contact,
    pub photo: Option<PathBuf>,
    /// `"phone"`, `"computer"` or `"both"`.
    pub source: &'static str,
}

#[derive(Default)]
struct State {
    system: bool,
    file: String,
    entries: Vec<Entry>,
    by_number: HashMap<String, usize>,
    loaded_at: Option<Instant>,
    /// Bumped by each reading, so a slow one that was replaced drops its result.
    generation: u64,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn state<T>(f: impl FnOnce(&mut State) -> T) -> T {
    f(STATE.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default())
}

/// Sets which sources are used, and reads them when that changed.
pub fn configure(system: bool, file: &str) {
    let file = file.trim().to_owned();
    let changed = state(|s| {
        let changed = s.system != system || s.file != file || s.loaded_at.is_none();
        s.system = system;
        s.file = file;
        changed
    });
    if changed {
        reload();
    }
}

/// Reads the sources again if it's been a while.
pub fn refresh_if_stale() {
    if state(|s| s.loaded_at.is_some_and(|at| at.elapsed() >= STALE_AFTER)) {
        reload();
    }
}

/// Reads the sources in the background, then tells the pages.
pub fn reload() {
    let (system, file, generation) = state(|s| {
        s.generation = s.generation.wrapping_add(1);
        (s.system, s.file.clone(), s.generation)
    });
    if !system && file.is_empty() {
        apply(generation, Vec::new());
        return;
    }
    let spawned = std::thread::Builder::new().name("local-contacts".into()).spawn(move || {
        let mut read = Vec::new();
        if system {
            read.extend(read_system());
        }
        if !file.is_empty() {
            read.extend(read_vcards(Path::new(&file)));
        }
        apply(generation, save_photos(read));
    });
    if let Err(e) = spawned {
        tracing::warn!(error = %e, "can't read this computer's contacts");
    }
}

fn apply(generation: u64, entries: Vec<Entry>) {
    let changed = state(|s| {
        if s.generation != generation {
            return false;
        }
        let mut by_number = HashMap::new();
        for (i, e) in entries.iter().enumerate() {
            for n in &e.contact.numbers {
                let d = digits(&n.number);
                if !d.is_empty() {
                    by_number.entry(d).or_insert(i);
                }
            }
        }
        let changed = s.entries != entries;
        s.entries = entries;
        s.by_number = by_number;
        s.loaded_at = Some(Instant::now());
        changed
    });
    if changed {
        crate::core_host::host().hub.changed(Changes::CALLS | Changes::MESSAGES);
    }
}

/// The contacts read, for the pages that list them.
pub fn entries() -> Vec<Entry> {
    state(|s| s.entries.clone())
}

/// The contact with this number, if this computer has one.
pub fn find(number: &str) -> Option<Found> {
    let d = digits(number);
    if d.is_empty() {
        return None;
    }
    state(|s| {
        let e = &s.entries[*s.by_number.get(&d)?];
        Some(Found { name: e.contact.name.clone(), photo: e.photo.clone() })
    })
}

/// The phone's contacts and this computer's as one list: favorites first, then by name.
/// A contact of this computer that has a number the phone's list has is that same person:
/// the phone's name stays, and its picture is this computer's when the phone has none.
pub fn merge(phone: &[Contact], phone_photos: &HashMap<String, PathBuf>, local: &[Entry]) -> Vec<Merged> {
    let mut merged: Vec<Merged> = phone
        .iter()
        .map(|c| Merged { contact: c.clone(), photo: phone_photos.get(&c.id).cloned(), source: "phone" })
        .collect();
    let mut owner: HashMap<String, usize> = HashMap::new();
    for (i, m) in merged.iter().enumerate() {
        for n in &m.contact.numbers {
            let d = digits(&n.number);
            if !d.is_empty() {
                owner.entry(d).or_insert(i);
            }
        }
    }
    let phone_count = merged.len();
    for e in local {
        let shared = e.contact.numbers.iter().map(|n| digits(&n.number)).find_map(|d| owner.get(&d).copied());
        match shared {
            Some(i) if i < phone_count => {
                let m = &mut merged[i];
                if m.photo.is_none() {
                    m.photo = e.photo.clone();
                }
                m.source = "both";
            }
            // Two contacts of this computer with one number are one.
            Some(_) => {}
            None => {
                let at = merged.len();
                for n in &e.contact.numbers {
                    let d = digits(&n.number);
                    if !d.is_empty() {
                        owner.entry(d).or_insert(at);
                    }
                }
                merged.push(Merged {
                    contact: e.contact.clone(),
                    photo: e.photo.clone(),
                    source: "computer",
                });
            }
        }
    }
    merged.sort_by_cached_key(|m| (!m.contact.starred, m.contact.name.to_lowercase()));
    merged
}

// ---- Saving the pictures ----

/// Writes each contact's picture as a file, and keeps the contact without the bytes.
fn save_photos(read: Vec<(Contact, Option<Vec<u8>>)>) -> Vec<Entry> {
    let dir = crate::notifications::images_dir();
    let can_write = std::fs::create_dir_all(&dir).is_ok();
    let mut seen = HashSet::new();
    read.into_iter()
        .filter(|(c, _)| !c.numbers.is_empty() && !c.name.trim().is_empty() && seen.insert(c.id.clone()))
        .take(MAX_CONTACTS)
        .map(|(mut contact, photo)| {
            let path = photo.filter(|p| can_write && p.len() <= MAX_PHOTO_BYTES).and_then(|bytes| {
                // Not `contact-…`: those are the phone's, and go when the phone is unpaired.
                let path =
                    dir.join(format!("pccontact-{:016x}.jpg", crate::photos::fingerprint_bytes(&bytes)));
                (path.exists() || std::fs::write(&path, &bytes).is_ok()).then_some(path)
            });
            contact.photo = None;
            Entry { contact, photo: path }
        })
        .collect()
}

// ---- vCard files ----

/// The contacts in a `.vcf` file, or in the `.vcf` files of a folder.
fn read_vcards(path: &Path) -> Vec<(Contact, Option<Vec<u8>>)> {
    let mut files = Vec::new();
    collect_vcf(path, 0, &mut files);
    let mut out = Vec::new();
    for file in files {
        let Ok(bytes) = std::fs::read(&file) else {
            tracing::debug!("can't read a contacts file");
            continue;
        };
        out.extend(parse_vcards(&String::from_utf8_lossy(&bytes)));
        if out.len() >= MAX_CONTACTS {
            break;
        }
    }
    out
}

fn collect_vcf(path: &Path, depth: usize, files: &mut Vec<PathBuf>) {
    if files.len() >= MAX_FILES {
        return;
    }
    let Ok(meta) = std::fs::metadata(path) else { return };
    if meta.is_file() {
        // A file named directly is read whatever it's called; in a folder, `.vcf` ones.
        if meta.len() <= MAX_FILE_BYTES && (depth == 0 || is_vcf(path)) {
            files.push(path.to_owned());
        }
    } else if meta.is_dir() && depth < MAX_DEPTH {
        let Ok(entries) = std::fs::read_dir(path) else { return };
        let mut children: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
        children.sort();
        for child in children {
            collect_vcf(&child, depth + 1, files);
        }
    }
}

fn is_vcf(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("vcf") || e.eq_ignore_ascii_case("vcard"))
}

/// The contacts in vCard text (2.1, 3.0 or 4.0): name, phone numbers and picture.
/// Cards with no name or no number are left out by the caller.
fn parse_vcards(text: &str) -> Vec<(Contact, Option<Vec<u8>>)> {
    #[derive(Default)]
    struct Card {
        uid: Option<String>,
        full_name: Option<String>,
        structured: Option<String>,
        org: Option<String>,
        numbers: Vec<ContactNumber>,
        photo: Option<Vec<u8>>,
        starred: bool,
    }

    // Folded lines go on after a line break and a space or tab.
    let mut lines: Vec<String> = Vec::new();
    for raw in text.lines() {
        if raw.starts_with([' ', '\t']) && !lines.is_empty() {
            lines.last_mut().expect("not empty").push_str(&raw[1..]);
        } else {
            lines.push(raw.to_owned());
        }
    }

    let mut out = Vec::new();
    let mut card: Option<Card> = None;
    for line in lines {
        let Some((head, value)) = split_property(&line) else { continue };
        let mut parts = head.split(';');
        // `item1.TEL` is `TEL` in a group.
        let name = parts.next().unwrap_or("").rsplit('.').next().unwrap_or("").to_ascii_uppercase();
        let params: Vec<&str> = parts.collect();
        if name == "BEGIN" {
            if value.eq_ignore_ascii_case("VCARD") {
                card = Some(Card::default());
            }
            continue;
        }
        if name == "END" {
            if let Some(c) = card.take().filter(|_| value.eq_ignore_ascii_case("VCARD")) {
                let name = c
                    .full_name
                    .filter(|n| !n.trim().is_empty())
                    .or(c.structured)
                    .or(c.org)
                    .unwrap_or_default()
                    .trim()
                    .to_owned();
                let id = c.uid.unwrap_or_else(|| {
                    let first = c.numbers.first().map(|n| n.number.as_str()).unwrap_or("");
                    format!("{:016x}", crate::photos::fingerprint(&format!("{name} {first}")))
                });
                out.push((
                    Contact {
                        id: format!("pc:{id}"),
                        name,
                        numbers: c.numbers,
                        starred: c.starred,
                        photo: None,
                    },
                    c.photo,
                ));
            }
            continue;
        }
        let Some(c) = card.as_mut() else { continue };
        match name.as_str() {
            "UID" => c.uid = Some(unescape(value)),
            "FN" => c.full_name = Some(unescape(value)),
            "N" => {
                // Family;Given;Additional;Prefix;Suffix
                let f: Vec<String> = split_unescaped(value).into_iter().map(unescape).collect();
                let get = |i: usize| f.get(i).map(|s| s.trim()).filter(|s| !s.is_empty());
                let joined = [get(1), get(2), get(0)].into_iter().flatten().collect::<Vec<_>>().join(" ");
                if !joined.is_empty() {
                    c.structured = Some(joined);
                }
            }
            "ORG" => {
                c.org = split_unescaped(value).into_iter().map(unescape).find(|s| !s.trim().is_empty());
            }
            "TEL" => {
                let number = unescape(value);
                let number = number.strip_prefix("tel:").unwrap_or(&number).trim().to_owned();
                if !number.is_empty() && c.numbers.len() < 16 {
                    c.numbers.push(ContactNumber { number, label: phone_label(&params) });
                }
            }
            "PHOTO" => {
                if c.photo.is_none() {
                    c.photo = photo_bytes(&params, value);
                }
            }
            // The `X-FAVORITE` some exports use.
            "X-FAVORITE" => c.starred = value.trim() == "1" || value.eq_ignore_ascii_case("true"),
            _ => {}
        }
    }
    out
}

/// A line's `NAME;PARAMS` and its value, split at the first colon outside quotes.
fn split_property(line: &str) -> Option<(&str, &str)> {
    let mut quoted = false;
    for (i, ch) in line.char_indices() {
        match ch {
            '"' => quoted = !quoted,
            ':' if !quoted => return Some((&line[..i], &line[i + 1..])),
            _ => {}
        }
    }
    None
}

/// A value's parts split at `;`, except at an escaped `\;`.
fn split_unescaped(value: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let (mut start, mut escaped) = (0, false);
    for (i, ch) in value.char_indices() {
        match ch {
            '\\' if !escaped => escaped = true,
            ';' if !escaped => {
                parts.push(&value[start..i]);
                start = i + 1;
            }
            _ => escaped = false,
        }
    }
    parts.push(&value[start..]);
    parts
}

/// Undoes vCard's `\,` `\;` `\\` and `\n`.
fn unescape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n' | 'N') => out.push(' '),
            Some(other) => out.push(other),
            None => {}
        }
    }
    out
}

/// A phone number's kind from its `TYPE` (3.0, 4.0) or bare (2.1) parameters.
fn phone_label(params: &[&str]) -> Option<String> {
    let mut kinds = Vec::new();
    for p in params {
        let (key, list) = p.split_once('=').unwrap_or(("TYPE", p));
        if key.eq_ignore_ascii_case("TYPE") {
            kinds.extend(list.trim_matches('"').split(',').map(|k| k.trim().to_ascii_lowercase()));
        }
    }
    let kind = kinds.into_iter().find(|k| !matches!(k.as_str(), "" | "voice" | "pref" | "msg" | "text"))?;
    Some(if kind == "cell" { "mobile".to_owned() } else { kind })
}

/// A picture inline in the card (a `data:` URI, or base64), as bytes.
fn photo_bytes(params: &[&str], value: &str) -> Option<Vec<u8>> {
    let inline = value.strip_prefix("data:").and_then(|d| d.split_once(',')).map(|(_, data)| data);
    let encoded = params.iter().any(|p| {
        let p = p.to_ascii_lowercase();
        p == "encoding=b" || p == "encoding=base64" || p == "base64" || p == "b"
    });
    let data = inline.or(encoded.then_some(value))?;
    decode_base64(data).filter(|b| !b.is_empty())
}

fn decode_base64(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0u32);
    for b in text.bytes() {
        let v = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' => break,
            b' ' | b'\t' | b'\r' | b'\n' => continue,
            _ => return None,
        };
        acc = (acc << 6) | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Some(out)
}

// ---- The system address book ----

#[cfg(target_os = "macos")]
#[allow(unsafe_code)] // The shim in `cpp/mac_contacts.mm`.
fn read_system() -> Vec<(Contact, Option<Vec<u8>>)> {
    use std::ffi::{CStr, CString, c_char};

    unsafe extern "C" {
        fn nl_mac_contacts_access() -> i32;
        fn nl_mac_contacts_fetch(photo_dir: *const c_char) -> *mut c_char;
        fn nl_mac_contacts_free(json: *mut c_char);
    }

    match unsafe { nl_mac_contacts_access() } {
        1 => {}
        0 => {
            tracing::info!(
                "the Mac's contacts aren't allowed: turn them on in System Settings › Privacy & Security › Contacts"
            );
            return Vec::new();
        }
        _ => {
            tracing::info!("can't ask for the Mac's contacts from this build (no usage description)");
            return Vec::new();
        }
    }
    let photos = crate::notifications::images_dir().join("pccontact-tmp");
    let _ = std::fs::remove_dir_all(&photos);
    if std::fs::create_dir_all(&photos).is_err() {
        return Vec::new();
    }
    let Ok(dir) = CString::new(photos.to_string_lossy().into_owned()) else { return Vec::new() };
    let json = unsafe { nl_mac_contacts_fetch(dir.as_ptr()) };
    if json.is_null() {
        tracing::warn!("can't read the Mac's contacts");
        let _ = std::fs::remove_dir_all(&photos);
        return Vec::new();
    }
    let text = unsafe { CStr::from_ptr(json) }.to_string_lossy().into_owned();
    unsafe { nl_mac_contacts_free(json) };
    let out = parse_system_json(&text, &photos);
    let _ = std::fs::remove_dir_all(&photos);
    out
}

/// What the Mac's address book gave, with each picture read from where it was written.
#[cfg(target_os = "macos")]
fn parse_system_json(text: &str, photos: &Path) -> Vec<(Contact, Option<Vec<u8>>)> {
    let Ok(serde_json::Value::Array(items)) = serde_json::from_str(text) else { return Vec::new() };
    items
        .iter()
        .filter_map(|item| {
            let name = item["name"].as_str()?.trim().to_owned();
            let numbers: Vec<ContactNumber> = item["numbers"]
                .as_array()?
                .iter()
                .filter_map(|n| {
                    let number = n["number"].as_str()?.trim().to_owned();
                    let label = n["label"].as_str().map(str::trim).filter(|l| !l.is_empty());
                    (!number.is_empty())
                        .then(|| ContactNumber { number, label: label.map(|l| l.to_lowercase()) })
                })
                .take(16)
                .collect();
            let photo = item["photo"]
                .as_str()
                .filter(|f| f.chars().all(|c| c.is_ascii_alphanumeric()))
                .and_then(|f| std::fs::read(photos.join(f)).ok());
            Some((
                Contact {
                    id: format!("pc:{}", item["id"].as_str()?),
                    name,
                    numbers,
                    starred: false,
                    photo: None,
                },
                photo,
            ))
        })
        .collect()
}

/// Windows and Linux have no system address book to read: a vCard file stands for it.
#[cfg(not(target_os = "macos"))]
fn read_system() -> Vec<(Contact, Option<Vec<u8>>)> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contact(id: &str, name: &str, numbers: &[&str]) -> Contact {
        Contact {
            id: id.into(),
            name: name.into(),
            numbers: numbers.iter().map(|n| ContactNumber { number: (*n).into(), label: None }).collect(),
            starred: false,
            photo: None,
        }
    }

    fn entry(id: &str, name: &str, numbers: &[&str], photo: Option<&str>) -> Entry {
        Entry { contact: contact(id, name, numbers), photo: photo.map(PathBuf::from) }
    }

    #[test]
    fn numbers_written_differently_are_one() {
        for pair in [
            ("+33 6 12 34 56 78", "06 12 34 56 78"),
            ("+33612345678", "06-12-34-56-78"),
            ("0033 6 12 34 56 78", "(06) 12.34.56.78"),
            ("+1 (555) 010-0100", "555 010 0100"),
        ] {
            assert_eq!(digits(pair.0), digits(pair.1), "{pair:?}");
        }
        assert_ne!(digits("06 12 34 56 78"), digits("06 12 34 56 79"));
    }

    #[test]
    fn the_phones_contact_and_this_computers_are_one_person() {
        let phone = vec![contact("1", "Alice Rivera", &["+33 6 12 34 56 78"])];
        let local = vec![
            entry("pc:a", "Alice R.", &["06-12-34-56-78", "01 23 45 67 89"], Some("/p/alice.jpg")),
            entry("pc:b", "Bob", &["+1 555 010 0100"], None),
        ];
        let merged = merge(&phone, &HashMap::new(), &local);
        assert_eq!(merged.len(), 2);
        let alice = merged.iter().find(|m| m.contact.id == "1").unwrap();
        assert_eq!(alice.contact.name, "Alice Rivera", "the phone's name wins");
        assert_eq!(alice.source, "both");
        assert_eq!(alice.photo, Some(PathBuf::from("/p/alice.jpg")), "the phone has no picture");
        let bob = merged.iter().find(|m| m.contact.id == "pc:b").unwrap();
        assert_eq!(bob.source, "computer");
    }

    #[test]
    fn the_phones_picture_stays_over_this_computers() {
        let phone = vec![contact("1", "Alice", &["0612345678"])];
        let photos = HashMap::from([("1".to_owned(), PathBuf::from("/p/phone.jpg"))]);
        let local = vec![entry("pc:a", "Alice", &["+33612345678"], Some("/p/local.jpg"))];
        let merged = merge(&phone, &photos, &local);
        assert_eq!(merged[0].photo, Some(PathBuf::from("/p/phone.jpg")));
    }

    #[test]
    fn two_contacts_here_with_one_number_are_listed_once() {
        let local = vec![
            entry("pc:a", "Carol", &["07 11 22 33 44"], None),
            entry("pc:b", "Carol Home", &["+44 7 11 22 33 44"], None),
        ];
        assert_eq!(merge(&[], &HashMap::new(), &local).len(), 1);
    }

    #[test]
    fn favorites_come_first_then_by_name() {
        let mut star = contact("2", "Zed", &["111111111"]);
        star.starred = true;
        let phone = vec![contact("1", "bob", &["222222222"]), star];
        let local = vec![entry("pc:a", "Alice", &["333333333"], None)];
        let names: Vec<_> =
            merge(&phone, &HashMap::new(), &local).into_iter().map(|m| m.contact.name).collect();
        assert_eq!(names, ["Zed", "Alice", "bob"]);
    }

    const CARD: &str = "BEGIN:VCARD\r\nVERSION:3.0\r\nUID:abc-1\r\nN:Rivera;Alice;;;\r\nFN:Alice Rivera\r\n\
TEL;TYPE=CELL,VOICE:+33 6 12 34 56 78\r\nitem1.TEL;type=WORK;type=pref:01 23 45 67 89\r\n\
PHOTO;ENCODING=b;TYPE=JPEG:/9j/\r\n 4AAQ\r\nEND:VCARD\r\n\
BEGIN:VCARD\r\nVERSION:2.1\r\nN:Doe;Jo;;;\r\nTEL;CELL;VOICE:0611223344\r\nEND:VCARD\r\n\
BEGIN:VCARD\r\nVERSION:4.0\r\nFN:Dr\\, Who\r\nTEL;VALUE=uri;TYPE=\"home,voice\":tel:+44-20-7946-0000\r\n\
PHOTO:data:image/jpeg;base64,/9j/4AAQ\r\nEND:VCARD\r\n\
BEGIN:VCARD\r\nVERSION:4.0\r\nORG:Acme\\; Inc;Sales\r\nTEL:555\r\nEND:VCARD\r\n";

    #[test]
    fn reads_vcards_of_every_version() {
        let cards = parse_vcards(CARD);
        assert_eq!(cards.len(), 4);

        let (alice, photo) = &cards[0];
        assert_eq!(alice.id, "pc:abc-1");
        assert_eq!(alice.name, "Alice Rivera");
        assert_eq!(alice.numbers.len(), 2);
        assert_eq!(alice.numbers[0].label.as_deref(), Some("mobile"));
        assert_eq!(alice.numbers[1].label.as_deref(), Some("work"));
        assert_eq!(photo.as_deref(), Some(&[0xff, 0xd8, 0xff, 0xe0, 0x00, 0x10][..]), "folded base64");

        let (jo, photo) = &cards[1];
        assert_eq!(jo.name, "Jo Doe", "from N when there's no FN");
        assert_eq!(jo.numbers[0].label.as_deref(), Some("mobile"));
        assert!(photo.is_none());
        assert!(jo.id.starts_with("pc:"), "an id made when there's no UID");

        let (who, photo) = &cards[2];
        assert_eq!(who.name, "Dr, Who");
        assert_eq!(who.numbers[0].number, "+44-20-7946-0000", "tel: removed");
        assert_eq!(who.numbers[0].label.as_deref(), Some("home"));
        assert!(photo.is_some(), "a data: URI");

        assert_eq!(cards[3].0.name, "Acme; Inc", "the company when there's no name");
    }

    #[test]
    fn a_picture_that_is_a_link_is_not_fetched() {
        let cards =
            parse_vcards("BEGIN:VCARD\nFN:A\nTEL:1\nPHOTO;VALUE=uri:https://example.com/a.jpg\nEND:VCARD\n");
        assert!(cards[0].1.is_none());
    }

    #[test]
    fn broken_text_gives_no_contacts() {
        assert!(parse_vcards("").is_empty());
        assert!(parse_vcards("not a card\nTEL:1\n").is_empty());
        // An unfinished card isn't kept.
        assert!(parse_vcards("BEGIN:VCARD\nFN:A\nTEL:1\n").is_empty());
    }

    #[test]
    fn decodes_base64_with_and_without_padding() {
        assert_eq!(decode_base64("aGk=").as_deref(), Some(&b"hi"[..]));
        assert_eq!(decode_base64("aGk").as_deref(), Some(&b"hi"[..]));
        assert_eq!(decode_base64("a G\nk=").as_deref(), Some(&b"hi"[..]));
        assert!(decode_base64("a*b").is_none());
    }

    #[test]
    fn a_folder_of_cards_is_read_but_not_other_files() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.vcf"), "BEGIN:VCARD\nFN:A\nTEL:111\nEND:VCARD\n").unwrap();
        std::fs::create_dir(dir.path().join("sub")).unwrap();
        std::fs::write(dir.path().join("sub/b.VCF"), "BEGIN:VCARD\nFN:B\nTEL:222\nEND:VCARD\n").unwrap();
        std::fs::write(dir.path().join("notes.txt"), "BEGIN:VCARD\nFN:C\nTEL:333\nEND:VCARD\n").unwrap();
        let names: Vec<_> = read_vcards(dir.path()).into_iter().map(|(c, _)| c.name).collect();
        assert_eq!(names, ["A", "B"]);
        // A file named directly is read whatever it's called.
        let named = read_vcards(&dir.path().join("notes.txt"));
        assert_eq!(named.len(), 1);
    }
}
