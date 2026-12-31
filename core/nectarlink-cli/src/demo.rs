// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

/// The apps `screen --apps` offers.
pub(crate) const SAMPLE_APPS: &[(&str, &str)] = &[
    ("com.example.calendar", "Calendar"),
    ("com.example.camera", "Camera"),
    ("com.example.chat", "Chat"),
    ("com.example.maps", "Maps"),
    ("com.example.music", "Music"),
    ("com.example.notes", "Notes"),
    ("com.example.photos", "Photos"),
    ("com.example.settings", "Settings"),
];

/// A small, plain PNG icon in a color of its own (a rounded square would
/// need drawing; a solid one is enough to tell them apart).
pub(crate) fn sample_icon(i: usize) -> Vec<u8> {
    const SIZE: u32 = 48;
    let hues = [(234, 67, 53), (66, 133, 244), (52, 168, 83), (251, 188, 5), (171, 71, 188), (0, 172, 193)];
    let (r, g, b) = hues[i % hues.len()];
    // Each scanline: no filter, then its pixels.
    let line: Vec<u8> =
        std::iter::once(0).chain(std::iter::repeat_n([r, g, b], SIZE as usize).flatten()).collect();
    let raw = line.repeat(SIZE as usize);
    png(SIZE, SIZE, &raw)
}

/// An RGB PNG from filtered scanlines (stored, uncompressed).
fn png(width: u32, height: u32, raw: &[u8]) -> Vec<u8> {
    fn crc(data: &[u8]) -> u32 {
        let mut c = 0xffff_ffffu32;
        for &b in data {
            c ^= u32::from(b);
            for _ in 0..8 {
                c = if c & 1 != 0 { 0xedb8_8320 ^ (c >> 1) } else { c >> 1 };
            }
        }
        !c
    }
    fn chunk(out: &mut Vec<u8>, kind: &[u8], data: &[u8]) {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let start = out.len();
        out.extend_from_slice(kind);
        out.extend_from_slice(data);
        let sum = crc(&out[start..]);
        out.extend_from_slice(&sum.to_be_bytes());
    }
    // zlib with stored blocks, and its Adler-32.
    let mut zlib = vec![0x78, 0x01];
    for (i, block) in raw.chunks(65_535).enumerate() {
        let last = (i + 1) * 65_535 >= raw.len();
        zlib.push(u8::from(last));
        let len = block.len() as u16;
        zlib.extend_from_slice(&len.to_le_bytes());
        zlib.extend_from_slice(&(!len).to_le_bytes());
        zlib.extend_from_slice(block);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for &byte in raw {
        a = (a + u32::from(byte)) % 65_521;
        b = (b + a) % 65_521;
    }
    zlib.extend_from_slice(&((b << 16) | a).to_be_bytes());
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut header = Vec::new();
    header.extend_from_slice(&width.to_be_bytes());
    header.extend_from_slice(&height.to_be_bytes());
    header.extend_from_slice(&[8, 2, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &header);
    chunk(&mut out, b"IDAT", &zlib);
    chunk(&mut out, b"IEND", &[]);
    out
}

/// A sample text for `texts`: (thread, number, name, incoming, body, Unix ms).
type SampleText = (u32, String, String, bool, String, i64);
pub(crate) static TEXTS: std::sync::Mutex<Vec<SampleText>> = std::sync::Mutex::new(Vec::new());
/// Set by `texts`, to tell PCs when the samples changed.
pub(crate) static TEXTS_NODE: std::sync::OnceLock<Node> = std::sync::OnceLock::new();

pub(crate) fn sample_texts(main_thread_count: usize) {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64);
    let min = 60_000;
    let mut rows: Vec<SampleText> = Vec::with_capacity(main_thread_count + 8);
    if main_thread_count > 3 {
        let extra = main_thread_count - 3;
        let phrases = [
            "Here are the notes from the design sync earlier today.",
            "Looks good! Did you check the layout at 760x540 too?",
            "Yes, everything fits cleanly without clipping.",
            "Nice, how about dark mode and Bloom theme?",
            "Tested both, and contrast on the cards and headers is solid.",
            "Can we also test scrolling through a long thread?",
            "On it right now, generating 500 messages to check frame pacing.",
            "Awesome, let me know when you're ready for dinner.",
        ];
        for i in 0..extra {
            let incoming = i % 2 == 0;
            let body = format!("{} (#{})", phrases[i % phrases.len()], i + 1);
            let date = now - (55 + ((extra - i) as i64) * 12) * min;
            rows.push((1, "+15550100".into(), "Sam Rivera".into(), incoming, body, date));
        }
    }
    let samples = [
        (1, "+15550100", "Sam Rivera", true, "Are we still on for dinner tonight?", now - 50 * min),
        (1, "+15550100", "Sam Rivera", false, "Yes! 7:30 at the usual place", now - 48 * min),
        (1, "+15550100", "Sam Rivera", true, "Perfect. I'll book a table 🍜", now - 47 * min),
        (
            2,
            "+15550123",
            "",
            true,
            "Your parcel will arrive tomorrow between 9:00 and 13:00.",
            now - 26 * 60 * min,
        ),
        (2, "+15550123", "", true, "Track it at https://example.com/track?id=42.", now - 26 * 60 * min + min),
        (4, "JD-BANK", "", true, "243928 is your one time password (OTP). Do not share it.", now - 5 * min),
        (3, "+15550188", "Alex", false, "Can you send me the photos from Saturday?", now - 3 * 24 * 60 * min),
        (3, "+15550188", "Alex", true, "Sure, uploading them now", now - 3 * 24 * 60 * min + 5 * min),
    ];
    rows.extend(
        samples.into_iter().map(|(t, n, name, incoming, body, date)| {
            (t, n.into(), name.into(), incoming, body.into(), date)
        }),
    );
    *TEXTS.lock().unwrap() = rows;
}

pub(crate) static CHAT_NOTES: std::sync::Mutex<Vec<Notification>> = std::sync::Mutex::new(Vec::new());

pub(crate) fn sample_chat_notifications() -> Vec<Notification> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64);
    let min = 60_000i64;
    let reply_actions = || {
        vec![
            NotificationAction { id: "reply".into(), title: "Reply".into(), reply: true },
            NotificationAction { id: "read".into(), title: "Mark as read".into(), reply: false },
        ]
    };
    let notes = vec![
        Notification {
            key: "chat|whatsapp|maya".into(),
            app: "com.whatsapp".into(),
            app_name: "WhatsApp".into(),
            title: Some("Maya Lin".into()),
            text: Some("Sent over the deck too".into()),
            sub: None,
            when: now - 12 * min,
            actions: reply_actions(),
            silent: true,
            ongoing: false,
            sounded: false,
            lock_screen: Default::default(),
            icon: Some(sample_icon(2)),
            image: None,
            live: None,
            conversation: Some(NotificationConversation {
                v: 1,
                id: None,
                unnamed: false,
                title: "Maya Lin".into(),
                group: false,
                avatar: None,
                messages: vec![
                    NotificationChatMessage {
                        sender: Some("Maya Lin".into()),
                        text: "Hey! Are you free for a quick call after lunch?".into(),
                        time: now - 14 * min,
                        self_sent: false,
                        avatar: None,
                    },
                    NotificationChatMessage {
                        sender: Some("Maya Lin".into()),
                        text: "Sent over the deck too".into(),
                        time: now - 12 * min,
                        self_sent: false,
                        avatar: None,
                    },
                ],
            }),
        },
        Notification {
            key: "chat|signal|weekend".into(),
            app: "org.thoughtcrime.securesms".into(),
            app_name: "Signal".into(),
            title: Some("Weekend Hike 🥾".into()),
            text: Some("Priya: Meet at the trailhead by 8:30?".into()),
            sub: None,
            when: now - 22 * min,
            actions: reply_actions(),
            silent: true,
            ongoing: false,
            sounded: false,
            lock_screen: Default::default(),
            icon: Some(sample_icon(1)),
            image: None,
            live: None,
            conversation: Some(NotificationConversation {
                v: 1,
                id: None,
                unnamed: false,
                title: "Weekend Hike 🥾".into(),
                group: true,
                avatar: None,
                messages: vec![
                    NotificationChatMessage {
                        sender: Some("Liam".into()),
                        text: "Weather looks clear all Saturday morning!".into(),
                        time: now - 28 * min,
                        self_sent: false,
                        avatar: None,
                    },
                    NotificationChatMessage {
                        sender: None,
                        text: "I'll bring trail mix and the thermos".into(),
                        time: now - 25 * min,
                        self_sent: true,
                        avatar: None,
                    },
                    NotificationChatMessage {
                        sender: Some("Priya".into()),
                        text: "Meet at the trailhead by 8:30?".into(),
                        time: now - 22 * min,
                        self_sent: false,
                        avatar: None,
                    },
                ],
            }),
        },
    ];
    *CHAT_NOTES.lock().unwrap() = notes.clone();
    notes
}

pub(crate) static CONTACTS: std::sync::Mutex<Vec<nectarlink_core::Contact>> =
    std::sync::Mutex::new(Vec::new());
pub(crate) static CALL_LOG: std::sync::Mutex<Vec<nectarlink_core::CallLogEntry>> =
    std::sync::Mutex::new(Vec::new());

pub(crate) fn sample_contacts() {
    use nectarlink_core::{Contact, ContactNumber};
    let num = |number: &str, label: &str| ContactNumber {
        number: number.into(),
        label: (!label.is_empty()).then(|| label.into()),
    };
    *CONTACTS.lock().unwrap() = vec![
        Contact {
            id: "1".into(),
            name: "Sam Rivera".into(),
            numbers: vec![num("+15550100", "Mobile"), num("+15550144", "Work")],
            starred: true,
            photo: None,
        },
        Contact {
            id: "2".into(),
            name: "Alex Chen".into(),
            numbers: vec![num("+15550188", "Mobile")],
            starred: true,
            photo: None,
        },
        Contact {
            id: "3".into(),
            name: "Mom".into(),
            numbers: vec![num("+15550199", "Mobile")],
            starred: true,
            photo: None,
        },
        Contact {
            id: "4".into(),
            name: "City Bakery".into(),
            numbers: vec![num("+15550130", "Work")],
            starred: false,
            photo: None,
        },
        Contact {
            id: "5".into(),
            name: "Jordan Patel".into(),
            numbers: vec![num("+15550155", "Mobile"), num("+15550156", "Home")],
            starred: false,
            photo: None,
        },
        Contact {
            id: "6".into(),
            name: "Priya Nair".into(),
            numbers: vec![num("+15550172", "Mobile")],
            starred: false,
            photo: None,
        },
    ];
}

pub(crate) fn sample_call_log() {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64);
    let min = 60_000;
    let entry = |id: &str, number: &str, name: Option<&str>, direction: &str, date: i64, duration: u32| {
        nectarlink_core::CallLogEntry {
            id: id.into(),
            number: number.into(),
            name: name.map(Into::into),
            direction: direction.into(),
            date,
            duration,
            photo: None,
        }
    };
    *CALL_LOG.lock().unwrap() = vec![
        entry("call:1", "+15550100", Some("Sam Rivera"), "missed", now - 18 * min, 0),
        entry("call:2", "+15550188", Some("Alex Chen"), "incoming", now - 2 * 60 * min, 254),
        entry("call:3", "+15550199", Some("Mom"), "outgoing", now - 4 * 60 * min, 612),
        entry("call:4", "+15550123", None, "missed", now - 25 * 60 * min, 0),
        entry("call:5", "+15550155", Some("Jordan Patel"), "outgoing", now - 28 * 60 * min, 95),
        entry("call:6", "+15550190", None, "rejected", now - 30 * 60 * min, 0),
        entry("call:7", "+15550172", Some("Priya Nair"), "incoming", now - 3 * 24 * 60 * min, 180),
    ];
}

pub(crate) fn contact_name_for(number: &str) -> Option<String> {
    let digits: String = number.chars().filter(char::is_ascii_digit).collect();
    CONTACTS.lock().unwrap().iter().find_map(|c| {
        c.numbers
            .iter()
            .any(|n| {
                n.number == number || {
                    let nd: String = n.number.chars().filter(char::is_ascii_digit).collect();
                    !digits.is_empty() && nd == digits
                }
            })
            .then(|| c.name.clone())
    })
}

/// The call `incoming-call` pretends to have, and how to tell PCs it changed.
pub(crate) static CALL: std::sync::Mutex<Option<nectarlink_core::CallState>> = std::sync::Mutex::new(None);
pub(crate) static CALL_NODE: std::sync::OnceLock<Node> = std::sync::OnceLock::new();
/// Whether `incoming-call` offers in-call controls (without --basic).
pub(crate) static CALL_CONTROLS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Sample quick settings for a test phone (`demo` or `--as-phone`).
pub(crate) static TOGGLES: std::sync::Mutex<Option<nectarlink_core::PhoneToggles>> =
    std::sync::Mutex::new(None);
pub(crate) static TOGGLES_NODE: std::sync::OnceLock<Node> = std::sync::OnceLock::new();

pub(crate) fn sample_toggles() -> nectarlink_core::PhoneToggles {
    let mut lock = TOGGLES.lock().unwrap();
    lock.get_or_insert_with(|| nectarlink_core::PhoneToggles {
        dnd: false,
        ringer: "ring".into(),
        flashlight: Some(false),
        volume: 60,
        brightness: 70,
        wifi: true,
        bluetooth: true,
        location: Some(true),
        ring_volume: Some(70),
        notification_volume: Some(50),
        alarm_volume: Some(90),
        auto_brightness: Some(true),
    })
    .clone()
}

/// The picture `photo` announced, for PCs that ask for it.
pub(crate) static PHOTO: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
pub(crate) const PHOTO_ID: &str = "cli-photo";

pub(crate) struct SampleGalleryItem {
    pub(crate) item: nectarlink_core::PhotoItem,
    pub(crate) thumb_jpeg: Vec<u8>,
    pub(crate) full_path: PathBuf,
}

pub(crate) static GALLERY_ALBUMS: std::sync::Mutex<Vec<nectarlink_core::PhotoAlbum>> =
    std::sync::Mutex::new(Vec::new());
pub(crate) static GALLERY_ITEMS: std::sync::Mutex<Vec<SampleGalleryItem>> = std::sync::Mutex::new(Vec::new());

/// Encodes a baseline JFIF JPEG (width and height rounded to multiples of 8)
/// with a smooth vertical gradient between `top` and `bottom` RGB and a bright
/// accent circle.
pub(crate) fn sample_jpeg(
    width: u16,
    height: u16,
    top: (u8, u8, u8),
    bottom: (u8, u8, u8),
    sun: (u8, u8, u8),
) -> Vec<u8> {
    let bw = (width.max(8) / 8) as usize;
    let bh = (height.max(8) / 8) as usize;
    let (w, h) = ((bw * 8) as u16, (bh * 8) as u16);

    let mut out = Vec::with_capacity(4096);
    // SOI + APP0 (JFIF 1.01)
    out.extend_from_slice(&[
        0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, b'J', b'F', b'I', b'F', 0x00, 0x01, 0x01, 0x00, 0x00, 0x01, 0x00,
        0x01, 0x00, 0x00,
    ]);
    // DQT: table 0, 8-bit precision, all 64 entries = 8 so quantized DC == (level - 128).
    out.extend_from_slice(&[0xFF, 0xDB, 0x00, 0x43, 0x00]);
    out.extend_from_slice(&[8u8; 64]);
    // SOF0: baseline DCT, 8-bit, 3 components (Y=1, Cb=2, Cr=3) at 1x1 sampling.
    out.extend_from_slice(&[
        0xFF,
        0xC0,
        0x00,
        0x11,
        0x08,
        (h >> 8) as u8,
        (h & 0xFF) as u8,
        (w >> 8) as u8,
        (w & 0xFF) as u8,
        0x03,
        0x01,
        0x11,
        0x00,
        0x02,
        0x11,
        0x00,
        0x03,
        0x11,
        0x00,
    ]);
    // DHT DC table 0: 12 symbols (0..=11), each 4 bits long (codes 0000..=1011).
    out.extend_from_slice(&[0xFF, 0xC4, 0x00, 0x1F, 0x00]);
    out.extend_from_slice(&[0, 0, 0, 12, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    out.extend_from_slice(&[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11]);
    // DHT AC table 0: 1 symbol (0x00 = EOB), 1 bit long (code 0).
    out.extend_from_slice(&[0xFF, 0xC4, 0x00, 0x14, 0x10]);
    out.extend_from_slice(&[1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    out.push(0x00);
    // SOS: 3 components, all using DC table 0 / AC table 0.
    out.extend_from_slice(&[
        0xFF, 0xDA, 0x00, 0x0C, 0x03, 0x01, 0x00, 0x02, 0x00, 0x03, 0x00, 0x00, 0x3F, 0x00,
    ]);

    let mut bit_buf = 0u32;
    let mut bit_count = 0u32;
    fn push_bits(bit_buf: &mut u32, bit_count: &mut u32, bits: u16, len: u32, out: &mut Vec<u8>) {
        *bit_buf = (*bit_buf << len) | u32::from(bits & ((1 << len) - 1));
        *bit_count += len;
        while *bit_count >= 8 {
            *bit_count -= 8;
            let byte = ((*bit_buf >> *bit_count) & 0xFF) as u8;
            out.push(byte);
            if byte == 0xFF {
                out.push(0x00);
            }
        }
    }

    let mut prev_dc = [0i32; 3];
    let sun_x = (bw as f32) * 0.68;
    let sun_y = (bh as f32) * 0.30;
    let sun_r2 = ((bh.min(bw) as f32) * 0.18).powi(2).max(1.0);

    for by in 0..bh {
        let t = (by as f32) / ((bh.max(2) - 1) as f32);
        let horizon = t > 0.62;
        for bx in 0..bw {
            let dx = (bx as f32) - sun_x;
            let dy = (by as f32) - sun_y;
            let in_sun = dx * dx + dy * dy <= sun_r2;
            let (r, g, b) = if in_sun {
                sun
            } else if horizon {
                let ht = (t - 0.62) / 0.38;
                (
                    (f32::from(bottom.0) * (1.0 - 0.25 * ht)) as u8,
                    (f32::from(bottom.1) * (1.0 - 0.25 * ht)) as u8,
                    (f32::from(bottom.2) * (1.0 - 0.25 * ht)) as u8,
                )
            } else {
                let st = t / 0.62;
                (
                    (f32::from(top.0) * (1.0 - st) + f32::from(bottom.0) * st) as u8,
                    (f32::from(top.1) * (1.0 - st) + f32::from(bottom.1) * st) as u8,
                    (f32::from(top.2) * (1.0 - st) + f32::from(bottom.2) * st) as u8,
                )
            };
            let (rf, gf, bf) = (f32::from(r), f32::from(g), f32::from(b));
            let y = (0.299 * rf + 0.587 * gf + 0.114 * bf).round().clamp(0.0, 255.0) as i32 - 128;
            let cb =
                (128.0 - 0.168736 * rf - 0.331264 * gf + 0.5 * bf).round().clamp(0.0, 255.0) as i32 - 128;
            let cr =
                (128.0 + 0.5 * rf - 0.418688 * gf - 0.081312 * bf).round().clamp(0.0, 255.0) as i32 - 128;

            for (comp, dc) in [y, cb, cr].into_iter().enumerate() {
                let diff = dc - prev_dc[comp];
                prev_dc[comp] = dc;
                if diff == 0 {
                    // DC category 0 (4 bits: 0000) + AC EOB (1 bit: 0)
                    push_bits(&mut bit_buf, &mut bit_count, 0, 5, &mut out);
                } else {
                    let abs = diff.unsigned_abs();
                    let cat = 32 - abs.leading_zeros();
                    let mag = if diff > 0 { diff as u16 } else { ((1u32 << cat) - 1 - abs) as u16 };
                    push_bits(&mut bit_buf, &mut bit_count, cat as u16, 4, &mut out);
                    push_bits(&mut bit_buf, &mut bit_count, mag, cat, &mut out);
                    // AC EOB (1 bit: 0)
                    push_bits(&mut bit_buf, &mut bit_count, 0, 1, &mut out);
                }
            }
        }
    }
    if bit_count > 0 {
        let pad = 8 - bit_count;
        push_bits(&mut bit_buf, &mut bit_count, (1u16 << pad) - 1, pad, &mut out);
    }
    // EOI
    out.extend_from_slice(&[0xFF, 0xD9]);
    out
}

pub(crate) fn sample_photos(total_count: usize) {
    use nectarlink_core::{PhotoAlbum, PhotoItem};
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64);
    let min = 60_000i64;
    let hour = 60 * min;

    let specs = [
        (
            "media:demo-1",
            "IMG_20260406_184210.jpg",
            now - 25 * min,
            1920,
            1440,
            None,
            "bucket:camera",
            (255, 140, 82),
            (180, 62, 92),
            (255, 232, 160),
        ),
        (
            "media:demo-2",
            "IMG_20260406_161504.jpg",
            now - 2 * hour,
            1920,
            1440,
            None,
            "bucket:camera",
            (72, 158, 235),
            (26, 94, 150),
            (255, 246, 210),
        ),
        (
            "media:demo-5",
            "Screenshot_20260406_142011.jpg",
            now - 3 * hour,
            1080,
            2400,
            None,
            "bucket:screenshots",
            (46, 64, 87),
            (28, 40, 56),
            (110, 212, 196),
        ),
        (
            "video:demo-1",
            "VID_20260406_123000.mp4",
            now - 4 * hour,
            1920,
            1080,
            Some(18_000),
            "bucket:camera",
            (88, 178, 128),
            (38, 102, 68),
            (242, 248, 185),
        ),
        (
            "media:demo-3",
            "IMG_20260405_191200.jpg",
            now - 26 * hour,
            1920,
            1440,
            None,
            "bucket:camera",
            (118, 92, 196),
            (218, 112, 118),
            (255, 224, 152),
        ),
        (
            "media:demo-4",
            "IMG_20260405_154022.jpg",
            now - 29 * hour,
            1920,
            1440,
            None,
            "bucket:camera",
            (64, 188, 206),
            (28, 106, 128),
            (240, 250, 255),
        ),
        (
            "media:demo-6",
            "Screenshot_20260405_110509.jpg",
            now - 32 * hour,
            1080,
            2400,
            None,
            "bucket:screenshots",
            (238, 228, 212),
            (196, 180, 158),
            (226, 118, 76),
        ),
        (
            "media:demo-7",
            "IMG_20260405_093015.jpg",
            now - 35 * hour,
            1920,
            1440,
            None,
            "bucket:trips",
            (142, 182, 214),
            (76, 118, 104),
            (255, 240, 198),
        ),
        (
            "media:demo-8",
            "IMG_20260403_174500.jpg",
            now - 74 * hour,
            1920,
            1440,
            None,
            "bucket:trips",
            (232, 146, 102),
            (164, 74, 48),
            (255, 228, 168),
        ),
        (
            "media:demo-9",
            "IMG_20260403_141130.jpg",
            now - 77 * hour,
            1920,
            1440,
            None,
            "bucket:trips",
            (94, 186, 148),
            (36, 114, 82),
            (232, 250, 200),
        ),
        (
            "media:demo-10",
            "IMG_20260403_112045.jpg",
            now - 80 * hour,
            1920,
            1440,
            None,
            "bucket:trips",
            (102, 152, 224),
            (54, 88, 156),
            (255, 236, 184),
        ),
        (
            "media:demo-11",
            "IMG_20260403_085012.jpg",
            now - 82 * hour,
            1920,
            1440,
            None,
            "bucket:camera",
            (198, 148, 108),
            (116, 74, 48),
            (250, 222, 182),
        ),
    ];

    let temp_dir = new_temp_dir("nectarlink-demo-photos").expect("a folder for the demo photos");
    let mut base_items = Vec::with_capacity(specs.len());
    for (id, name, date, w, h, duration, album, top, bottom, sun) in specs {
        let thumb_jpeg = sample_jpeg(240, 180, top, bottom, sun);
        let full_bytes = sample_jpeg(640, 480, top, bottom, sun);
        let size = full_bytes.len() as u64;
        let full_path = temp_dir.join(name);
        let _ = std::fs::write(&full_path, &full_bytes);
        base_items.push(SampleGalleryItem {
            item: PhotoItem {
                id: id.into(),
                name: name.into(),
                date,
                size,
                width: w,
                height: h,
                duration,
                album: Some(album.into()),
                edited: None,
                live: false,
            },
            thumb_jpeg,
            full_path,
        });
    }

    let mut items = Vec::with_capacity(total_count);
    for idx in 0..total_count {
        if idx < base_items.len() {
            let b = &base_items[idx];
            items.push(SampleGalleryItem {
                item: b.item.clone(),
                thumb_jpeg: b.thumb_jpeg.clone(),
                full_path: b.full_path.clone(),
            });
        } else {
            let b = &base_items[idx % base_items.len()];
            let id = format!("media:demo-{}", idx + 1);
            let name = format!("IMG_202603{:02}_{:06}.jpg", 31 - ((idx / 70) % 28), idx + 1);
            let date = now - (84 + (idx as i64) * 2) * hour;
            items.push(SampleGalleryItem {
                item: PhotoItem {
                    id,
                    name,
                    date,
                    size: b.item.size,
                    width: b.item.width,
                    height: b.item.height,
                    duration: b.item.duration,
                    album: b.item.album.clone(),
                    edited: None,
                    live: false,
                },
                thumb_jpeg: b.thumb_jpeg.clone(),
                full_path: b.full_path.clone(),
            });
        }
    }

    let count_album =
        |alb: &str| items.iter().filter(|e| e.item.album.as_deref() == Some(alb)).count() as u32;
    let cam_cnt = count_album("bucket:camera");
    let scr_cnt = count_album("bucket:screenshots");
    let trp_cnt = count_album("bucket:trips");

    *GALLERY_ITEMS.lock().unwrap() = items;
    *GALLERY_ALBUMS.lock().unwrap() = vec![
        PhotoAlbum {
            id: "bucket:camera".into(),
            name: "Camera".into(),
            count: cam_cnt,
            cover: Some("media:demo-1".into()),
        },
        PhotoAlbum {
            id: "bucket:screenshots".into(),
            name: "Screenshots".into(),
            count: scr_cnt,
            cover: Some("media:demo-5".into()),
        },
        PhotoAlbum {
            id: "bucket:trips".into(),
            name: "Weekend Trip".into(),
            count: trp_cnt,
            cover: Some("media:demo-7".into()),
        },
    ];
}

pub(crate) static PHONE_STORAGE: std::sync::OnceLock<nectarlink_core::FolderStorage> =
    std::sync::OnceLock::new();

pub(crate) fn sample_storage_tree(root: &std::path::Path) {
    let is_empty = std::fs::read_dir(root).map(|mut d| d.next().is_none()).unwrap_or(true);
    if !is_empty {
        return;
    }
    let files: &[(&str, &[u8])] = &[
        ("Documents/notes.txt", b"Shopping list:\n- Coffee beans\n- Oats\n- Sparkling water\n"),
        (
            "Documents/project-plan.md",
            b"# NectarLink Storage\n\nBrowse phone files directly in File Explorer.\n",
        ),
        (
            "Download/guide.txt",
            b"Welcome to NectarLink Phone Storage.\nOpen any file to stream it on demand.\n",
        ),
        (
            "DCIM/Camera/IMG_20260406_184210.jpg",
            &sample_jpeg(640, 480, (58, 124, 165), (22, 48, 72), (242, 193, 78)),
        ),
        ("Music/README.txt", b"Drop audio tracks here to copy them to the phone.\n"),
    ];
    for (rel, data) in files {
        let path = root.join(rel);
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(path, data);
    }
}
